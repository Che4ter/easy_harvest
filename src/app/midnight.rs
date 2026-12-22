//! The midnight split in the app (midnight-split spec, "When the split
//! runs"): on every clock read that moves the local date forward, at
//! startup, and first on a work-day transition while a split is pending.

use std::collections::BTreeSet;

use super::work_day_save::{not_loaded, save_failed};
use super::{EasyHarvest, Message, NavMsg, WorkDayEditState, append_banner};
use easy_harvest_core::state::midnight_split::{SplitOutcome, latest_open_before, split_open_day};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::work_day::WorkDay;
use easy_harvest_core::time::{Date, Timestamp, Zone};
use easy_harvest_store::io::CorruptFile;
use easy_harvest_store::persistence::WorkDayStore;
use iced::Task;

#[cfg(test)]
mod tests;

/// When the app last read the clock, and whether a split is waiting for an
/// edit to close.
#[derive(Debug, Clone, Copy)]
pub struct MidnightState {
    /// The local date of the last clock read.
    last_seen: Date,
    /// The date moved forward but the split has not run yet.
    pending: bool,
}

impl MidnightState {
    /// The state at `today`, with nothing pending.
    #[must_use]
    pub fn new(today: Date) -> Self {
        Self {
            last_seen: today,
            pending: false,
        }
    }
}

/// What a split attempt did.
pub(super) enum SplitRun {
    /// An edit is open on a date the split would write; nothing was written.
    Blocked,
    /// The split ran (or found nothing to do); the banner text, if any.
    Ran(Option<String>),
}

/// [`split`] after a clock read or before a transition; a corrupt month file
/// it reads comes first in the banner.
///
/// Synchronous in `update`: named exception to RSUI-08 (midnight-split spec),
/// precedent `sync_tray_phase`.
pub(super) fn split_open_days(
    settings: &Settings,
    in_memory: &mut WorkDayStore,
    now: Timestamp,
    zone: &Zone,
    edit_date: Option<Date>,
) -> SplitRun {
    let mut corrupt = Vec::new();
    let SplitRun::Ran(banner) = split(settings, in_memory, now, zone, edit_date, &mut corrupt)
    else {
        return SplitRun::Blocked;
    };
    let mut all = easy_harvest_store::io::corrupt_banner(&corrupt);
    if let Some(banner) = banner {
        append_banner(&mut all, banner);
    }
    SplitRun::Ran(all)
}

/// The split at startup, before the first frame: [`split`] with no edit
/// open, so the startup banner lists a corrupt month file once; returns the
/// rest of its banner.
///
/// Synchronous at startup, in `EasyHarvest::new`: named exception to RSUI-08
/// (midnight-split spec), precedent `sync_tray_phase`.
pub(super) fn split_at_startup(
    settings: &Settings,
    work_day_store: &mut WorkDayStore,
    now: Timestamp,
    zone: &Zone,
    corrupt: &mut Vec<CorruptFile>,
) -> Option<String> {
    match split(settings, work_day_store, now, zone, None, corrupt) {
        SplitRun::Ran(banner) => banner,
        SplitRun::Blocked => None,
    }
}

/// Split the latest open record dated before today at every midnight up to
/// `now`, reading today's and the previous month's file fresh from disk.
///
/// Never writes `settings`: the first day of splitting is recorded at
/// startup. An open record dated before that day gets a banner asking the
/// user to correct it; older month files are not read. When `edit_date` lies
/// between the open record's date and today, nothing is written and the
/// result is [`SplitRun::Blocked`]. When a month file that could hold the
/// open record or would receive a day is unreadable, nothing is written and
/// the save error is the banner. Whenever it runs, the fresh store of
/// `in_memory`'s month replaces `in_memory` if this run saved that month or
/// its file was found and parsed, so a later save cannot write a stale copy
/// back; a missing, corrupt or unreadable file this run did not write never
/// replaces it. A corrupt month file it reads is added to `corrupt` unless
/// that names it already.
///
/// Synchronous in `update`: named exception to RSUI-08 (midnight-split spec),
/// precedent `sync_tray_phase`.
fn split(
    settings: &Settings,
    in_memory: &mut WorkDayStore,
    now: Timestamp,
    zone: &Zone,
    edit_date: Option<Date>,
    corrupt: &mut Vec<CorruptFile>,
) -> SplitRun {
    let today = zone.local(now).date();
    let mut stores = load_fresh(&settings.data_dir, today, corrupt);
    let mut saved = Vec::new();
    let run = split_stores(
        settings,
        &mut stores,
        now,
        today,
        zone,
        edit_date,
        &mut saved,
    );
    let month = (in_memory.year, in_memory.month);
    if let SplitRun::Ran(_) = run
        && let Some(fresh) = stores
            .into_iter()
            .find(|s| (s.year, s.month) == month && (s.was_read() || saved.contains(&month)))
    {
        *in_memory = fresh;
    }
    run
}

/// [`split`] on the fresh `stores`; afterwards `stores` holds only stores
/// whose contents are on disk (a store whose save failed is dropped), and
/// `saved` names the (year, month) of each store it saved.
fn split_stores(
    settings: &Settings,
    stores: &mut Vec<WorkDayStore>,
    now: Timestamp,
    today: Date,
    zone: &Zone,
    edit_date: Option<Date>,
    saved: &mut Vec<(i32, u32)>,
) -> SplitRun {
    let mut banner = None;
    let Some(open) = latest_open_before(stores.iter().flat_map(WorkDayStore::all_days), today)
    else {
        // An unreadable month may hide an open record.
        if let Some(unread) = stores.iter().find(|s| !s.is_loaded()) {
            append_banner(&mut banner, not_loaded(unread));
        }
        return SplitRun::Ran(banner);
    };
    let open = open.clone();
    if edit_date.is_some_and(|date| (open.date..=today).contains(&date)) {
        return SplitRun::Blocked;
    }
    let Some(split_since) = settings.midnight_split_since else {
        return SplitRun::Ran(banner);
    };
    let occupied: BTreeSet<Date> = stores
        .iter()
        .flat_map(WorkDayStore::all_days)
        .filter(|day| day.start_time.is_some() && day.date > open.date && day.date <= today)
        .map(|day| day.date)
        .collect();
    match split_open_day(&open, now, zone, split_since, &occupied) {
        SplitOutcome::NothingOpen => {}
        SplitOutcome::NeedsCorrection { date } => append_banner(
            &mut banner,
            format!(
                "The work day of {} was never ended. Correct it in edit mode.",
                date.swiss()
            ),
        ),
        SplitOutcome::Split {
            days,
            stopped_before,
        } => {
            let written = write_split(&days, stores, &settings.data_dir, &mut banner, saved);
            if written && stopped_before.is_some() {
                append_banner(
                    &mut banner,
                    format!(
                        "The running work day of {} was ended at midnight: a later day already has a record.",
                        open.date.swiss()
                    ),
                );
            }
        }
    }
    SplitRun::Ran(banner)
}

/// The previous month's and today's month store, read from disk; a corrupt
/// file is added to `corrupt` unless it is there already.
fn load_fresh(
    data_dir: &std::path::Path,
    today: Date,
    corrupt: &mut Vec<CorruptFile>,
) -> Vec<WorkDayStore> {
    [today.shift_month(-1), Some(today)]
        .into_iter()
        .flatten()
        .map(|month| {
            let (store, found) = WorkDayStore::load(data_dir, month.year(), month.month());
            if let Some(file) = found
                && !corrupt.iter().any(|known| known.file == file.file)
            {
                corrupt.push(file);
            }
            store
        })
        .collect()
}

fn holds(store: &WorkDayStore, date: Date) -> bool {
    store.year == date.year() && store.month == date.month()
}

/// Write each day into the store of its month and save every changed store;
/// a store whose save failed is dropped from `stores`. Writes nothing when a
/// receiving month could not be read. Each saved month is added to `saved`.
/// Returns whether every changed month was saved.
fn write_split(
    days: &[WorkDay],
    stores: &mut Vec<WorkDayStore>,
    data_dir: &std::path::Path,
    banner: &mut Option<String>,
    saved: &mut Vec<(i32, u32)>,
) -> bool {
    let receives = |store: &WorkDayStore| days.iter().any(|day| holds(store, day.date));
    if let Some(unread) = stores.iter().find(|s| receives(s) && !s.is_loaded()) {
        append_banner(banner, not_loaded(unread));
        return false;
    }
    let mut written = true;
    stores.retain_mut(|store| {
        if !receives(store) {
            return true;
        }
        let (year, month) = (store.year, store.month);
        for day in days
            .iter()
            .filter(|day| day.date.year() == year && day.date.month() == month)
        {
            store.set(day.clone());
        }
        match store.save(data_dir) {
            Ok(()) => {
                saved.push((year, month));
                true
            }
            Err(e) => {
                append_banner(banner, save_failed(&e));
                written = false;
                false
            }
        }
    });
    written
}

impl EasyHarvest {
    /// After each clock read: a forward date change makes the split pending,
    /// and a pending split runs unless an edit is open on a date it would
    /// write. A backward change only updates the last-seen date. Returns the
    /// date before a forward change; the view follows it after the message
    /// (`follow_midnight`), so the message acts on the day the user saw.
    ///
    /// Synchronous in `update`: named exception to RSUI-08 (midnight-split
    /// spec), precedent `sync_tray_phase`.
    pub(super) fn on_clock_read(&mut self) -> Option<Date> {
        let today = self.now.date();
        let previous = std::mem::replace(&mut self.midnight.last_seen, today);
        let moved_forward = today > previous;
        if moved_forward {
            self.midnight.pending = true;
        }
        if !self.midnight.pending {
            return None;
        }
        let edit_date = self.work_day_edit.edit_mode.then_some(self.current_date);
        let run = split_open_days(
            &self.settings,
            &mut self.work_day_store,
            self.now_stamp,
            &self.zone,
            edit_date,
        );
        if let SplitRun::Ran(banner) = run {
            self.midnight.pending = false;
            if let Some(banner) = banner {
                append_banner(&mut self.error_banner, banner);
            }
            #[cfg(not(target_os = "macos"))]
            self.sync_tray_phase();
        }
        moved_forward.then_some(previous)
    }

    /// The view shows `date` and nothing on it is open that the user is still
    /// working on: a work-day edit, an entry form or a delete question.
    pub(super) fn shows_idle_day(&self, date: Date) -> bool {
        self.current_date == date
            && !self.work_day_edit.edit_mode
            && self.entry_form.is_none()
            && self.pending_delete.is_none()
    }

    /// The day view moves to today when it still idly shows `previous`, the
    /// date before the change. A view on another date stays, and a later
    /// change does not catch up. `update` calls it after the first message
    /// after midnight, unless the view was not idle before or the message
    /// chose a date itself.
    ///
    /// Synchronous in `update`: named exception to RSUI-08 (midnight-split
    /// spec), precedent `sync_tray_phase`.
    pub(super) fn follow_midnight(&mut self, previous: Date) -> Task<Message> {
        if self.shows_idle_day(previous) {
            self.update_navigation(NavMsg::DateToday)
        } else {
            Task::none()
        }
    }

    /// Before a work-day transition: a pending split closes the open edit
    /// without saving it, then runs, so the transition acts on its result.
    ///
    /// Synchronous in `update`: named exception to RSUI-08 (midnight-split
    /// spec), precedent `sync_tray_phase`.
    pub(super) fn split_before_transition(&mut self) {
        if !self.midnight.pending {
            return;
        }
        if self.work_day_edit.edit_mode {
            self.work_day_edit = WorkDayEditState::default();
            append_banner(
                &mut self.error_banner,
                "Your unsaved work-day edit was discarded: the day was split at midnight.".into(),
            );
        }
        let run = split_open_days(
            &self.settings,
            &mut self.work_day_store,
            self.now_stamp,
            &self.zone,
            None,
        );
        self.midnight.pending = false;
        if let SplitRun::Ran(Some(banner)) = run {
            append_banner(&mut self.error_banner, banner);
        }
    }
}
