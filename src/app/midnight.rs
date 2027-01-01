//! The midnight split in the app (midnight-split spec, "When the split
//! runs"): on every clock read that moves the local date forward, at
//! startup, and first on a work-day transition while a split is pending.

use std::collections::BTreeSet;

use super::pensum::Changer;
use super::work_day_save::{MonthFiles, holds, not_loaded, save_failed};
use super::{EasyHarvest, Message, NavMsg, Notices, Page, Person, Topic, WorkDayEditState};
use easy_harvest_core::state::midnight_split::{SplitOutcome, latest_open_before, split_open_day};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::work_day::{DayEnd, WorkDay};
use easy_harvest_core::time::{Date, Timestamp, Zone};
use easy_harvest_store::io::{CorruptFile, LoadProblem};
use easy_harvest_store::persistence::WorkDayStore;
use iced::Task;

#[cfg(test)]
mod tests;

/// When the app last read the clock, and whether a split is waiting for an
/// edit to close.
#[derive(Debug, Clone)]
pub(crate) struct MidnightState {
    /// The local date of the last clock read.
    last_seen: Date,
    pending: Pending,
    /// The days the last split wrote, the ended one first. The split may have
    /// worked on a month file that was not synced yet, see `recheck_split`.
    split_days: Vec<WorkDay>,
    /// What the split has said during this message: nobody has seen it yet, so it stays when the
    /// message empties the banner.
    pub(super) unseen: Box<Notices>,
    pub(super) month_files: MonthFiles,
}

/// Whether the date moved forward but the split has not run yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pending {
    Nothing,
    Split,
    /// The split waits for a file, and the banner has said what there is to say about it.
    ToldSplit,
    /// As `ToldSplit`, since the start of the app: the day may have been ended on another computer.
    SplitOfStart,
}

/// What the user hears about the first of the `days` that a split at the start of the app wrote.
fn ended_since(days: &[WorkDay]) -> Option<String> {
    let ended = days.first()?;
    Some(format!(
        "The work day of {} was still open, so it was ended at midnight. If you ended it on another computer, wait for the sync; otherwise correct it in edit mode.",
        ended.date.swiss()
    ))
}

impl MidnightState {
    /// The state at `today`, with nothing pending.
    #[must_use]
    pub(crate) fn new(today: Date) -> Self {
        Self {
            last_seen: today,
            pending: Pending::Nothing,
            split_days: Vec::new(),
            unseen: Box::default(),
            month_files: MonthFiles::default(),
        }
    }

    /// Whether a split is still to run.
    pub(super) fn is_split_pending(&self) -> bool {
        self.pending != Pending::Nothing
    }

    /// Forgets what was read and written: the folder is another one, with data of its own.
    pub(super) fn forget_files(&mut self) {
        self.split_days.clear();
        self.month_files = MonthFiles::default();
    }
}

/// What a split read and wrote.
#[derive(Debug, Default)]
struct Touched {
    /// The month files this session has seen, those of this split too.
    files: MonthFiles,
    /// The files that are damaged.
    corrupt: Vec<CorruptFile>,
    /// The (year, month) of each month whose file is there.
    read: Vec<(i32, u32)>,
    /// The (year, month) of each month whose file cannot be read, or is missing although this
    /// session has seen it. It can be back soon.
    away: Vec<(i32, u32)>,
    /// The (year, month) of each saved month.
    months: Vec<(i32, u32)>,
    /// The days, the ended one first; empty when not all of them were saved.
    days: Vec<WorkDay>,
}

/// What a split attempt did.
pub(super) enum SplitRun {
    /// An edit is open on a date the split would write; nothing was written.
    Blocked,
    /// A month file is away that can hold an open day or would get one; nothing was written. The split
    /// is to be tried again. What it has to say.
    Waiting(Notices),
    /// The split ran (or found nothing to do); what it has to say.
    Ran(Notices, Vec<WorkDay>),
}

/// The split at startup, before the first frame: [`split`] with no edit
/// open, so the startup banner lists a corrupt month file once; returns the
/// rest of its notices and the state with the days it wrote. At startup the month file may
/// still wait for the sync with the computer that ended the day, so the
/// banner names the day.
///
/// Synchronous at startup, in `EasyHarvest::new`: named exception to RSUI-08
/// (midnight-split spec), precedent `sync_tray_phase`.
pub(super) fn split_at_startup(
    settings: &Settings,
    work_day_store: &mut WorkDayStore,
    now: Timestamp,
    zone: &Zone,
    corrupt: &mut Vec<CorruptFile>,
) -> (Notices, MidnightState) {
    let mut touched = Touched {
        corrupt: std::mem::take(corrupt),
        ..Touched::default()
    };
    let run = split(settings, work_day_store, now, zone, None, &mut touched);
    *corrupt = touched.corrupt;
    let mut state = MidnightState::new(zone.local(now).date());
    state.month_files = touched.files;
    let (mut notices, days) = match run {
        SplitRun::Blocked => return (Notices::default(), state),
        SplitRun::Waiting(notices) => {
            state.pending = Pending::SplitOfStart;
            return (notices, state);
        }
        SplitRun::Ran(notices, days) => (notices, days),
    };
    if let Some(text) = ended_since(&days) {
        notices.add(Topic::Midnight, text);
    }
    state.split_days = days;
    (notices, state)
}

/// Split the latest open record dated before today at every midnight up to
/// `now`, reading today's and the previous month's file fresh from disk.
///
/// Never writes `settings`: the first day of splitting is recorded at
/// startup. An open record dated before that day gets a banner asking the
/// user to correct it; older month files are not read. When `edit_date` lies
/// between the open record's date and today, nothing is written and the
/// result is [`SplitRun::Blocked`]. When a month file that could hold the
/// open record or would receive a day is unreadable, or missing although this
/// session has seen it, nothing is written and the result is
/// [`SplitRun::Waiting`], for an unreadable one with the save error. Whenever it runs, the fresh store of
/// `in_memory`'s month replaces `in_memory` if this run saved that month or
/// its file was found and parsed, so a later save cannot write a stale copy
/// back; a missing, corrupt or unreadable file this run did not write never
/// replaces it. A corrupt month file it reads is added to `touched` unless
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
    touched: &mut Touched,
) -> SplitRun {
    let today = zone.local(now).date();
    let mut stores = load_fresh(&settings.data_dir, today, touched);
    let run = split_stores(settings, &mut stores, now, today, zone, edit_date, touched);
    let month = (in_memory.year, in_memory.month);
    if let SplitRun::Ran(..) = run
        && let Some(fresh) = stores.into_iter().find(|s| {
            (s.year, s.month) == month && (s.was_read() || touched.months.contains(&month))
        })
    {
        *in_memory = fresh;
    }
    run
}

/// [`split`] on the fresh `stores`; afterwards `stores` holds only stores
/// whose contents are on disk (a store whose save failed is dropped), and
/// `touched` names what it saved.
fn split_stores(
    settings: &Settings,
    stores: &mut Vec<WorkDayStore>,
    now: Timestamp,
    today: Date,
    zone: &Zone,
    edit_date: Option<Date>,
    touched: &mut Touched,
) -> SplitRun {
    let mut notices = Notices::default();
    let open = latest_open_before(stores.iter().flat_map(WorkDayStore::all_days), today).cloned();
    // A month that is away may hide an open day, a later one than `open` too, and would get a day.
    let since = open.as_ref().map(|day| (day.date.year(), day.date.month()));
    if touched.away.iter().any(|month| Some(*month) > since) {
        if let Some(unread) = stores.iter().find(|s| !s.is_loaded()) {
            notices.add(Topic::MidnightWait, not_loaded(unread));
        }
        return SplitRun::Waiting(notices);
    }
    let Some(open) = open else {
        return SplitRun::Ran(notices, Vec::new());
    };
    if edit_date.is_some_and(|date| (open.date..=today).contains(&date)) {
        return SplitRun::Blocked;
    }
    let Some(split_since) = settings.midnight_split_since else {
        return SplitRun::Ran(notices, Vec::new());
    };
    let occupied: BTreeSet<Date> = stores
        .iter()
        .flat_map(WorkDayStore::all_days)
        .filter(|day| day.start_time.is_some() && day.date > open.date && day.date <= today)
        .map(|day| day.date)
        .collect();
    match split_open_day(&open, now, zone, split_since, &occupied) {
        SplitOutcome::NothingOpen => {}
        SplitOutcome::NeedsCorrection { date } => notices.add(
            Topic::Midnight,
            format!(
                "The work day of {} was never ended. Correct it in edit mode.",
                date.swiss()
            ),
        ),
        SplitOutcome::Split {
            days,
            stopped_before,
        } => {
            let all_saved = write_split(&days, stores, &settings.data_dir, &mut notices, touched);
            if all_saved {
                touched.days = days;
            }
            if all_saved && stopped_before.is_some() {
                notices.add(
                    Topic::Midnight,
                    format!(
                        "The running work day of {} was ended at midnight: a later day already has a record.",
                        open.date.swiss()
                    ),
                );
            }
        }
    }
    SplitRun::Ran(notices, std::mem::take(&mut touched.days))
}

/// The previous month's and today's month store, read from disk; a corrupt
/// file is added to `touched` unless it is there already.
fn load_fresh(data_dir: &std::path::Path, today: Date, touched: &mut Touched) -> Vec<WorkDayStore> {
    [today.shift_month(-1), Some(today)]
        .into_iter()
        .flatten()
        .map(|month| {
            let (store, found) = WorkDayStore::load(data_dir, month.year(), month.month());
            let key = (store.year, store.month);
            if store.was_read() {
                touched.read.push(key);
            }
            if let Some(LoadProblem::Corrupt(file)) = found {
                // It was backed up, and nothing better is on its way.
                if !touched.corrupt.iter().any(|known| known.file == file.file) {
                    touched.corrupt.push(file);
                }
            } else if !store.is_loaded() || touched.files.is_missing(&store) {
                touched.away.push(key);
            }
            touched.files.note_read(&store);
            store
        })
        .collect()
}

/// Write each day into the store of its month and save every changed store;
/// a store whose save failed is dropped from `stores`. Writes nothing when a
/// receiving month could not be read. Each saved month is added to `touched`.
/// Returns whether every changed month was saved.
fn write_split(
    days: &[WorkDay],
    stores: &mut Vec<WorkDayStore>,
    data_dir: &std::path::Path,
    notices: &mut Notices,
    touched: &mut Touched,
) -> bool {
    let receives = |store: &WorkDayStore| days.iter().any(|day| holds(store, day.date));
    if let Some(unread) = stores.iter().find(|s| receives(s) && !s.is_loaded()) {
        notices.add(Topic::Midnight, not_loaded(unread));
        return false;
    }
    let mut all_saved = true;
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
                touched.months.push((year, month));
                touched.files.note_saved(store);
                true
            }
            Err(e) => {
                notices.note_refusal(&e, Changer::App);
                notices.add(Topic::Midnight, save_failed(&e));
                all_saved = false;
                false
            }
        }
    });
    all_saved
}

impl EasyHarvest {
    /// [`split`] after a clock read or before a transition; a corrupt month file
    /// it reads comes first in the banner.
    ///
    /// Synchronous in `update`: named exception to RSUI-08 (midnight-split spec),
    /// precedent `sync_tray_phase`.
    fn split_open_days(&mut self, edit_date: Option<Date>) -> SplitRun {
        let mut touched = Touched {
            files: std::mem::take(&mut self.midnight.month_files),
            ..Touched::default()
        };
        let run = split(
            &self.settings,
            &mut self.work_day_store,
            self.now_stamp,
            &self.zone,
            edit_date,
            &mut touched,
        );
        self.midnight.month_files = touched.files;
        for (year, month) in touched.read {
            self.notices.remove(Topic::MonthMissing(year, month));
        }
        let mut all = Notices::default();
        all.add_problems(touched.corrupt.into_iter().map(LoadProblem::Corrupt));
        match run {
            SplitRun::Blocked => SplitRun::Blocked,
            SplitRun::Waiting(notices) => {
                all.append(notices);
                SplitRun::Waiting(all)
            }
            SplitRun::Ran(notices, days) => {
                all.append(notices);
                SplitRun::Ran(all, days)
            }
        }
    }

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
        if self.is_setup_open() {
            // The work days are read, and split, when it is finished.
            return moved_forward.then_some(previous);
        }
        if moved_forward && self.midnight.pending != Pending::SplitOfStart {
            self.midnight.pending = Pending::Split;
        }
        if self.midnight.pending == Pending::Nothing {
            return None;
        }
        let edit_date = self.work_day_edit.edit_mode.then_some(self.current_date);
        match self.split_open_days(edit_date) {
            SplitRun::Blocked => {}
            SplitRun::Waiting(notices) => {
                // Tried again with every message, so a line that the user closed stays closed.
                if self.midnight.pending == Pending::Split {
                    self.say_of_split(notices);
                    self.midnight.pending = Pending::ToldSplit;
                }
            }
            SplitRun::Ran(notices, days) => {
                self.end_split(notices, days);
                self.sync_tray_phase();
            }
        }
        moved_forward.then_some(previous)
    }

    /// A split ran and wrote `days`: what was said while it waited is over.
    fn end_split(&mut self, notices: Notices, days: Vec<WorkDay>) {
        let waited = std::mem::replace(&mut self.midnight.pending, Pending::Nothing);
        self.notices.remove(Topic::MidnightWait);
        let mut said = Notices::default();
        if waited == Pending::SplitOfStart
            && let Some(text) = ended_since(&days)
        {
            said.add(Topic::Midnight, text);
        }
        said.append(notices);
        self.midnight.split_days = days;
        self.say_of_split(said);
    }

    fn say_of_split(&mut self, notices: Notices) {
        self.midnight.unseen.append(notices.clone());
        self.notices.append(notices);
    }

    /// The view shows `date` and nothing on it is open that the user is still
    /// working on: a work-day edit, an entry form or a delete question.
    pub(super) fn shows_idle_day(&self, date: Date) -> bool {
        self.current_date == date
            && !self.work_day_edit.edit_mode
            && self.entry_form.is_none()
            && !self.is_asking_about_day_entry()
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

    /// The pages of a year that show `year` with nothing open: a form keeps the year the user saw
    /// when they began to type, a question the row it is about.
    pub(super) fn idle_pages_of(&self, year: i32) -> Vec<Page> {
        let has_edit_on = |page| self.page == page && self.pensum.is_list_busy();
        let is_vacation_busy = self.vacation.form.is_some() || has_edit_on(Page::Vacation);
        let is_overtime_busy =
            self.adjustment_forms.contains_key(&Person::Own) || has_edit_on(Page::Stats);
        let projects = &self.project_tracking;
        [
            (Page::Vacation, self.vacation.year, is_vacation_busy),
            (Page::Stats, self.stats.year(), is_overtime_busy),
            (Page::Billable, self.billable.year, false),
            (
                Page::ProjectTracking,
                projects.year,
                projects.form.is_some() || has_edit_on(Page::ProjectTracking),
            ),
        ]
        .into_iter()
        .filter(|(_, shown, is_busy)| *shown == year && !is_busy)
        .map(|(page, ..)| page)
        .collect()
    }

    /// After a new year began: the pages of a year go on to it when they showed the year of
    /// `previous`, the date before. As [`Self::follow_midnight`]: `update` calls it after the
    /// first message, `idle` is from before it, and a page that stayed does not catch up.
    ///
    /// They are empty then, so `reload_stale_page` loads the open one; the overtime page is
    /// loaded here.
    pub(super) fn follow_new_year(&mut self, previous: Date, idle: &[Page]) -> Task<Message> {
        let year = self.now.date().year();
        if year == previous.year() {
            return Task::none();
        }
        let mut moved = self.idle_pages_of(previous.year());
        moved.retain(|page| idle.contains(page));
        for page in &moved {
            match page {
                Page::Vacation => self.show_vacation_year(year),
                Page::Billable => self.show_billable_year(year),
                Page::ProjectTracking => self.show_projects_year(year),
                _ => self.show_overtime_year(year),
            }
        }
        if self.page == Page::Stats && moved.contains(&Page::Stats) {
            self.on_stats_refresh()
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
        if self.midnight.pending == Pending::Nothing {
            self.recheck_split();
            return;
        }
        let edit_date = self.work_day_edit.edit_mode.then_some(self.current_date);
        let mut run = self.split_open_days(edit_date);
        if matches!(run, SplitRun::Blocked) {
            self.work_day_edit = WorkDayEditState::default();
            self.notices.add(
                Topic::Midnight,
                "Your unsaved work-day edit was discarded: the day was split at midnight.",
            );
            run = self.split_open_days(None);
        }
        match run {
            SplitRun::Blocked => {}
            SplitRun::Waiting(notices) => {
                self.notices.append(notices);
                self.recheck_split();
            }
            SplitRun::Ran(notices, days) => {
                self.end_split(notices, days);
            }
        }
    }

    /// Looks whether the month file came back from the sync with a real end
    /// for the day the last split ended at midnight. That end stays; the
    /// continuation the split invented for the days after it is removed where
    /// nobody changed it, and the banner says so. Does nothing while a
    /// work-day edit is open, and reads files only after a split.
    ///
    /// Synchronous in `update`: named exception to RSUI-08 (midnight-split
    /// spec), precedent `sync_tray_phase`.
    pub(super) fn recheck_split(&mut self) {
        if self.work_day_edit.edit_mode {
            return;
        }
        let split_days = self.midnight.split_days.clone();
        let Some((ended, continued)) = split_days.split_first() else {
            return;
        };
        let date = ended.date;
        let mut months = vec![self.read_work_month(date).0];
        let is_replaced = months
            .first()
            .and_then(|m| m.get(date))
            .is_some_and(|found| {
                found != ended && !matches!(found.day_end(), None | Some(DayEnd::Midnight))
            });
        if !is_replaced {
            return;
        }
        for day in continued {
            if !months.iter().any(|m| holds(m, day.date)) {
                months.push(self.read_work_month(day.date).0);
            }
        }
        self.midnight.split_days.clear();
        for mut month in months {
            let before = month.all_days().count();
            for day in continued {
                if month.get(day.date) == Some(day) {
                    month.remove(day.date);
                }
            }
            if month.all_days().count() == before {
                if month.was_read() {
                    self.show_work_month(month);
                }
            } else {
                self.save_work_month(month, None);
            }
        }
        self.notices.add(
            Topic::Midnight,
            format!(
                "The work day of {} was ended on another computer; that end is used instead of midnight. Check the days after it.",
                date.swiss()
            ),
        );
        self.sync_tray_phase();
    }
}
