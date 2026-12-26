//! Changing one work day: the month file is read fresh, the change is applied to what it holds,
//! and only then does the view change. So a day another machine saved (OneDrive) stays, and the
//! view never shows a change that is not saved.

use super::pensum::Changer;
use super::{EasyHarvest, FolderProblem, Topic};
use easy_harvest_core::time::{Date, Timestamp};
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::persistence::WorkDayStore;
use easy_harvest_store::{MISSING_WAIT, StoreError};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// What the user did to a work day. A change that was not saved stays told until the same one of
/// that day is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DayChange {
    Start,
    StartBreak,
    EndBreak,
    End,
    Resume,
    Edit,
}

/// The banner line for a work-day save that failed with `e`.
pub(super) fn save_failed(e: &StoreError) -> String {
    format!("Failed to save work day: {e}")
}

/// The banner line for a month whose file could not be read, so nothing of
/// it is saved.
pub(super) fn not_loaded(store: &WorkDayStore) -> String {
    let (year, month) = (store.year, store.month);
    let refusal = store.refusal();
    save_failed(&refusal.unwrap_or(StoreError::NotLoaded { year, month }))
}

/// The month files that this session has read or written. One of them that is missing later was taken
/// away: a sync tool does that for a moment.
#[derive(Debug, Clone, Default)]
pub(super) struct MonthFiles {
    seen: BTreeSet<(i32, u32)>,
    /// Since when the user knows that one of them is missing.
    missing_since: BTreeMap<(i32, u32), Timestamp>,
}

impl MonthFiles {
    /// Notes the file of `month`, just loaded, if there is one.
    pub(super) fn note_read(&mut self, month: &WorkDayStore) {
        if month.was_read() {
            self.note_saved(month);
        }
    }

    pub(super) fn note_saved(&mut self, month: &WorkDayStore) {
        self.seen.insert((month.year, month.month));
        self.missing_since.remove(&(month.year, month.month));
    }

    /// Whether `month`, just loaded, has no file although this session has seen it.
    pub(super) fn is_missing(&self, month: &WorkDayStore) -> bool {
        month.is_loaded() && !month.was_read() && self.seen.contains(&(month.year, month.month))
    }

    /// Notes at `now` that `month` is missing. Returns whether it has been for so long that its file
    /// is not on its way any more.
    fn is_gone(&mut self, month: &WorkDayStore, now: Timestamp) -> bool {
        let since = self
            .missing_since
            .entry((month.year, month.month))
            .or_insert(now);
        // After the clock was set back the time noted before says nothing.
        *since = now.min(*since);
        now.seconds_since(*since).unsigned_abs() >= MISSING_WAIT.as_secs()
    }
}

/// The banner line when the user opens a month whose file [`MonthFiles::is_missing`].
fn missing_when_opened(month: &WorkDayStore) -> String {
    let (year, month) = (month.year, month.month);
    format!(
        "The file with the work days of {year}-{month:02} is missing, it may still be syncing. What you save from in a minute on starts it anew."
    )
}

/// The banner line for a change of a month that is not shown and whose file is missing.
fn missing_on_save(month: &WorkDayStore) -> String {
    let (year, month) = (month.year, month.month);
    format!(
        "Failed to save work day: the file of {year}-{month:02} is missing, it may still be syncing. Try again later, or open a day of that month and save there."
    )
}

/// The banner line for a change of the shown month, whose file is missing.
fn missing_while_shown(month: &WorkDayStore) -> String {
    let (year, month) = (month.year, month.month);
    format!(
        "Failed to save work day: the file of {year}-{month:02} is missing, it may still be syncing. Try again in a minute. If it is still missing then, it is written anew with the days you see here."
    )
}

/// Whether `store` is the month of `date`.
pub(super) fn holds(store: &WorkDayStore, date: Date) -> bool {
    store.year == date.year() && store.month == date.month()
}

impl EasyHarvest {
    /// The month of `date` as its file holds it now. Every read of a month goes through here, but for
    /// those of the split at midnight, so that a file that is missing later is known.
    pub(super) fn read_work_month(&mut self, date: Date) -> (WorkDayStore, Option<LoadProblem>) {
        let (month, problem) =
            WorkDayStore::load(&self.settings.data_dir, date.year(), date.month());
        self.note_month(&month);
        (month, problem)
    }

    /// Notes the file of `month`, just loaded: what was said about a missing one is over.
    fn note_month(&mut self, month: &WorkDayStore) {
        if month.was_read() {
            self.midnight.month_files.note_read(month);
            self.notices
                .remove(Topic::MonthMissing(month.year, month.month));
        }
    }

    /// Shows the month of `date`, read from its file.
    pub(super) fn open_shown_month(&mut self, date: Date) {
        let (month, problem) = self.read_work_month(date);
        self.show_opened_month(month, problem.is_some());
        self.notices.add_problems(problem);
    }

    /// Shows `month`, just loaded, and says so when its file is missing; one that `has_problem` is
    /// told by that.
    pub(super) fn show_opened_month(&mut self, month: WorkDayStore, has_problem: bool) {
        self.note_month(&month);
        if !has_problem && self.midnight.month_files.is_missing(&month) {
            self.midnight.month_files.is_gone(&month, self.now_stamp);
            let topic = Topic::MonthMissing(month.year, month.month);
            self.notices.tell(topic, missing_when_opened(&month));
        }
        self.work_day_store = month;
    }

    /// The month of `date` as its file holds it now, to change and save. A month file that is
    /// missing or corrupt (and backed up) gives the shown month when that is the one, so the file
    /// is written whole again. `None` when the file cannot be read, or is missing although this
    /// session has seen it: the banner says so, and nothing may be saved. Only the shown month is
    /// started anew, and only after [`MISSING_WAIT`]: until then the file may come back with
    /// days of another computer.
    pub(super) fn open_work_month(
        &mut self,
        date: Date,
        change: DayChange,
    ) -> Option<WorkDayStore> {
        let (fresh, problem) = self.read_work_month(date);
        // The banner line below reports a file that could not be read.
        let corrupt = problem.and_then(LoadProblem::into_corrupt);
        let is_corrupt = corrupt.is_some();
        self.notices.add_problems(corrupt.map(LoadProblem::Corrupt));
        let topic = Topic::WorkDaySave(date, change);
        if !fresh.is_loaded() {
            let text = not_loaded(&fresh);
            // A newer version can have changed what the file holds: then a page says so.
            let problem = FolderProblem::in_folder(&self.settings.data_dir);
            if let Some(problem) = problem.filter(FolderProblem::needs_page) {
                self.notices
                    .note_problem(problem, text.clone(), Changer::User);
            }
            self.tell_day_not_saved(topic, text);
            return None;
        }
        let shown = &self.work_day_store;
        let is_shown = holds(shown, date) && shown.is_loaded();
        let files = &mut self.midnight.month_files;
        if !is_corrupt && files.is_missing(&fresh) {
            let is_gone = files.is_gone(&fresh, self.now_stamp);
            if !is_shown {
                self.tell_day_not_saved(topic, missing_on_save(&fresh));
                return None;
            }
            if !is_gone {
                self.tell_day_not_saved(topic, missing_while_shown(&fresh));
                return None;
            }
        }
        Some(if !fresh.was_read() && is_shown {
            shown.clone()
        } else {
            fresh
        })
    }

    /// Saves the changed `month` and shows it when it is the shown one. After a failure the
    /// view stays as it was and the banner says why; returns whether it was saved. `changed` is
    /// the day the user changed and how, and `None` for what the split at midnight takes back:
    /// that is not tried again, so its failure stays told.
    pub(super) fn save_work_month(
        &mut self,
        month: WorkDayStore,
        changed: Option<(Date, DayChange)>,
    ) -> bool {
        if let Err(e) = month.save(&self.settings.data_dir) {
            let whose = changed.map_or(Changer::App, |_| Changer::User);
            self.notices.note_refusal(&e, whose);
            match changed {
                Some((day, change)) => {
                    let topic = Topic::WorkDaySave(day, change);
                    self.tell_day_not_saved(topic, save_failed(&e));
                }
                None => self.notices.add(Topic::Midnight, save_failed(&e)),
            }
            return false;
        }
        self.midnight.month_files.note_saved(&month);
        self.notices
            .remove(Topic::MonthMissing(month.year, month.month));
        if let Some((day, change)) = changed {
            self.notices.remove(Topic::WorkDaySave(day, change));
            self.notices.remove(Topic::QuitHeld);
            // An open form of this day is not saved by a change from elsewhere.
            let opened = self.work_day_edit.opened.as_ref();
            if change == DayChange::Edit || opened.is_none_or(|open| open.date != day) {
                self.notices.remove(Topic::WorkDayChanged(day));
            }
        }
        self.show_work_month(month);
        true
    }

    /// The banner says that a change of the user was not saved, `text` about `topic`. It can come
    /// from the menu of the tray icon, so somebody has to see it, unless the page about the folder
    /// tells it.
    pub(super) fn tell_day_not_saved(&mut self, topic: Topic, text: String) {
        if !self.notices.has_refusal() {
            self.leaving.note_failure(topic, text.clone());
        }
        self.notices.tell(topic, text);
    }

    /// Shows `month`, just read or saved, when it is the shown one.
    pub(super) fn show_work_month(&mut self, month: WorkDayStore) {
        if (month.year, month.month) == (self.work_day_store.year, self.work_day_store.month) {
            self.work_day_store = month;
        }
    }
}
