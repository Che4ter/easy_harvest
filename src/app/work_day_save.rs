//! Saving the work days of the shown month: the month file is read fresh and
//! only the days an action changed are put back, so a change another machine
//! made to another day of that month (OneDrive) stays.

use std::path::Path;

use super::{EasyHarvest, append_banner, append_corrupt_banner};
use easy_harvest_core::time::Date;
use easy_harvest_store::StoreError;
use easy_harvest_store::persistence::WorkDayStore;

#[cfg(test)]
mod tests;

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

/// Save the `dates` of `in_memory` as they stand there (a date it no longer
/// holds is removed): its month file is read fresh, each date is replaced in
/// it, and the saved store becomes `in_memory`. A month file that is missing
/// or corrupt (already backed up) gets `in_memory` whole. A file that cannot
/// be read gets nothing, and neither does any file while `in_memory` itself
/// could not be read when it was loaded: its days were never seen, so a
/// change to them would replace the real ones. Corrupt-file reports and save
/// errors are appended to `banner`.
///
/// A change that could not be saved stays in `in_memory` only until the next
/// successful save, which puts back its own `dates` and then shows the fresh
/// store; the failure banner told the user.
///
/// Synchronous in `update`: named exception to RSUI-08, like the work-day
/// transition's save of today's month.
pub(super) fn save_changed_days(
    data_dir: &Path,
    in_memory: &mut WorkDayStore,
    dates: &[Date],
    banner: &mut Option<String>,
) {
    if !in_memory.is_loaded() {
        append_banner(banner, not_loaded(in_memory));
        return;
    }
    let (mut fresh, corrupt) = WorkDayStore::load(data_dir, in_memory.year, in_memory.month);
    append_corrupt_banner(banner, corrupt);
    if !fresh.is_loaded() {
        append_banner(banner, not_loaded(&fresh));
        return;
    }
    let target = if fresh.was_read() {
        for &date in dates {
            match in_memory.get(date) {
                Some(day) => fresh.set(day.clone()),
                None => fresh.remove(date),
            }
        }
        &mut fresh
    } else {
        &mut *in_memory
    };
    if let Err(e) = target.save(data_dir) {
        append_banner(banner, save_failed(&e));
        return;
    }
    if fresh.was_read() {
        *in_memory = fresh;
    }
}

impl EasyHarvest {
    /// [`save_changed_days`] on the shown month, into the error banner.
    pub(super) fn save_work_days(&mut self, dates: &[Date]) {
        save_changed_days(
            &self.settings.data_dir,
            &mut self.work_day_store,
            dates,
            &mut self.error_banner,
        );
    }
}
