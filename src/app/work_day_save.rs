//! Changing one work day: the month file is read fresh, the change is applied to what it holds,
//! and only then does the view change. So a day another machine saved (OneDrive) stays, and the
//! view never shows a change that is not saved.

use super::{EasyHarvest, Topic};
use easy_harvest_core::time::Date;
use easy_harvest_store::StoreError;
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::persistence::WorkDayStore;
use std::collections::BTreeSet;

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
    save_failed(&StoreError::NotLoaded {
        year: store.year,
        month: store.month,
    })
}

/// The month files that this session has read or written. One of them that is missing later was taken
/// away: a sync tool does that for a moment.
#[derive(Debug, Clone, Default)]
pub(super) struct MonthFiles(BTreeSet<(i32, u32)>);

impl MonthFiles {
    /// Notes the file of `month`, just loaded, if there is one.
    pub(super) fn note_read(&mut self, month: &WorkDayStore) {
        if month.was_read() {
            self.note_saved(month);
        }
    }

    pub(super) fn note_saved(&mut self, month: &WorkDayStore) {
        self.0.insert((month.year, month.month));
    }

    /// Whether `month`, just loaded, has no file although this session has seen it.
    pub(super) fn is_missing(&self, month: &WorkDayStore) -> bool {
        month.is_loaded() && !month.was_read() && self.0.contains(&(month.year, month.month))
    }
}

/// The banner line when the user opens a month whose file [`MonthFiles::is_missing`].
fn missing_when_opened(month: &WorkDayStore) -> String {
    let (year, month) = (month.year, month.month);
    format!(
        "The file with the work days of {year}-{month:02} is missing, it may still be syncing. What you save now starts it anew."
    )
}

/// The banner line for a change of a month that is not shown and whose file is missing.
fn missing_on_save(month: &WorkDayStore) -> String {
    let (year, month) = (month.year, month.month);
    format!(
        "Failed to save work day: the file of {year}-{month:02} is missing, it may still be syncing. Try again later, or open a day of that month and save there."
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
            let topic = Topic::MonthMissing(month.year, month.month);
            self.notices.tell(topic, missing_when_opened(&month));
        }
        self.work_day_store = month;
    }

    /// The month of `date` as its file holds it now, to change and save. A month file that is
    /// missing or corrupt (and backed up) gives the shown month when that is the one, so the file
    /// is written whole again. `None` when the file cannot be read, or is missing although this
    /// session has seen it and another month is shown: the banner says so, and nothing may be saved.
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
            self.notices.tell(topic, not_loaded(&fresh));
            return None;
        }
        let shown = &self.work_day_store;
        if !fresh.was_read() && holds(shown, date) && shown.is_loaded() {
            return Some(shown.clone());
        }
        if !is_corrupt && self.midnight.month_files.is_missing(&fresh) {
            self.notices.tell(topic, missing_on_save(&fresh));
            return None;
        }
        Some(fresh)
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
            match changed {
                Some((day, change)) => {
                    let topic = Topic::WorkDaySave(day, change);
                    self.notices.tell(topic, save_failed(&e));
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
            // An open form of this day is not saved by a change from elsewhere.
            let opened = self.work_day_edit.opened.as_ref();
            if change == DayChange::Edit || opened.is_none_or(|open| open.date != day) {
                self.notices.remove(Topic::WorkDayChanged(day));
            }
        }
        self.show_work_month(month);
        true
    }

    /// Shows `month`, just read or saved, when it is the shown one.
    pub(super) fn show_work_month(&mut self, month: WorkDayStore) {
        if (month.year, month.month) == (self.work_day_store.year, self.work_day_store.month) {
            self.work_day_store = month;
        }
    }
}
