//! Changing one work day: the month file is read fresh, the change is applied to what it holds,
//! and only then does the view change. So a day another machine saved (OneDrive) stays, and the
//! view never shows a change that is not saved.

use super::{EasyHarvest, MidnightState, Topic};
use easy_harvest_core::time::Date;
use easy_harvest_store::StoreError;
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::persistence::WorkDayStore;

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

/// Whether `month`, just loaded, has no file although this session has seen it: a sync tool can take
/// one away for a moment.
pub(super) fn is_missing(month: &WorkDayStore, session: &MidnightState) -> bool {
    month.is_loaded() && !month.was_read() && session.had_month_file(month)
}

/// The banner line when a month [`is_missing`] and the user opens it.
pub(super) fn missing_when_opened(month: &WorkDayStore) -> String {
    let (year, month) = (month.year, month.month);
    format!(
        "The file with the work days of {year}-{month:02} is missing, it may still be syncing. What you save now starts it anew."
    )
}

/// The banner line for a change of a month that [`is_missing`] and is not shown.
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
    /// The month of `date` as its file holds it now, to change and save. A month file that is
    /// missing or corrupt (and backed up) gives the shown month when that is the one, so the file
    /// is written whole again. `None` when the file cannot be read, or is missing although this
    /// session has seen it and another month is shown: the banner says so, and nothing may be saved.
    pub(super) fn open_work_month(
        &mut self,
        date: Date,
        change: DayChange,
    ) -> Option<WorkDayStore> {
        let (fresh, problem) =
            WorkDayStore::load(&self.settings.data_dir, date.year(), date.month());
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
        if !is_corrupt && is_missing(&fresh, &self.midnight) {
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
        self.midnight.note_month_file(&month);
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
