//! Changing one work day: the month file is read fresh, the change is applied to what it holds,
//! and only then does the view change. So a day another machine saved (OneDrive) stays, and the
//! view never shows a change that is not saved.

use std::path::Path;

use super::{EasyHarvest, Notices, Topic};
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

/// The month of `date` as its file holds it now, to change and save. A month file that is
/// missing or corrupt (and backed up) gives `in_memory` when that is the month, so the file is
/// written whole again. `None` when the file cannot be read: the banner says so, and nothing
/// may be saved.
fn open_month(
    data_dir: &Path,
    in_memory: &WorkDayStore,
    date: Date,
    change: DayChange,
    notices: &mut Notices,
) -> Option<WorkDayStore> {
    let (fresh, problem) = WorkDayStore::load(data_dir, date.year(), date.month());
    // The banner line below reports a file that could not be read.
    let corrupt = problem.and_then(LoadProblem::into_corrupt);
    notices.add_problems(corrupt.map(LoadProblem::Corrupt));
    if !fresh.is_loaded() {
        notices.tell(Topic::WorkDaySave(date, change), not_loaded(&fresh));
        return None;
    }
    if !fresh.was_read() && holds(in_memory, date) && in_memory.is_loaded() {
        return Some(in_memory.clone());
    }
    Some(fresh)
}

/// Whether `store` is the month of `date`.
pub(super) fn holds(store: &WorkDayStore, date: Date) -> bool {
    store.year == date.year() && store.month == date.month()
}

impl EasyHarvest {
    /// [`open_month`] for the app's data folder and shown month.
    pub(super) fn open_work_month(
        &mut self,
        date: Date,
        change: DayChange,
    ) -> Option<WorkDayStore> {
        open_month(
            &self.settings.data_dir,
            &self.work_day_store,
            date,
            change,
            &mut self.notices,
        )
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
