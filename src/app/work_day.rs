use super::work_day_edit::{BreakFields, apply_edit};
use super::work_day_save::save_failed;
use super::{EasyHarvest, Message, Task, UnsubmittedMsg, WorkDayEditState};
use easy_harvest_core::state::work_day::{Break, DayEnd, Stamp, WorkDay};
use easy_harvest_core::time::{Time, UtcOffset};
use easy_harvest_store::persistence::WorkDayStore;

// ── Work Day messages ───────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum WorkDayMsg {
    Start,
    StartBreak,
    EndBreak,
    End,
    Resume,
    Tick,
    EditStart,
    EditCancel,
    StartInputChanged(String),
    EndInputChanged(String),
    BreakStartChanged(usize, String),
    BreakEndChanged(usize, String),
    BreakDelete(usize),
    BreakAdd,
    EditSave,
}

impl EasyHarvest {
    pub(super) fn update_work_day(&mut self, msg: WorkDayMsg) -> Task<Message> {
        match msg {
            WorkDayMsg::Start => {
                self.change_today(WorkDay::start);
                Task::none()
            }

            WorkDayMsg::StartBreak => {
                self.change_today(WorkDay::start_break);
                Task::none()
            }

            WorkDayMsg::EndBreak => {
                self.change_today(WorkDay::end_break);
                Task::none()
            }

            WorkDayMsg::End => {
                self.change_today(WorkDay::end);
                Task::none()
            }

            WorkDayMsg::Resume => self.on_resume(),

            WorkDayMsg::Tick => {
                #[cfg(not(target_os = "macos"))]
                self.sync_tray_phase();
                if !self.window.visible {
                    return Task::none();
                }
                // Throttled, so this re-checks every few minutes while visible.
                self.update_unsubmitted(UnsubmittedMsg::Check { force: false })
            }

            WorkDayMsg::EditStart => {
                let day = self.work_day_store.get_or_default(self.current_date);
                self.work_day_edit = WorkDayEditState::open(&day);
                Task::none()
            }

            WorkDayMsg::EditCancel => {
                self.work_day_edit = WorkDayEditState::default();
                Task::none()
            }

            WorkDayMsg::StartInputChanged(v) => {
                self.work_day_edit.start.input = v;
                Task::none()
            }

            WorkDayMsg::EndInputChanged(v) => {
                self.work_day_edit.end.input = v;
                Task::none()
            }

            WorkDayMsg::BreakStartChanged(idx, v) => {
                if let Some(b) = self.work_day_edit.breaks.get_mut(idx) {
                    b.start.input = v;
                }
                Task::none()
            }

            WorkDayMsg::BreakEndChanged(idx, v) => {
                if let Some(b) = self.work_day_edit.breaks.get_mut(idx) {
                    b.end.input = v;
                }
                Task::none()
            }

            WorkDayMsg::BreakDelete(idx) => {
                if idx < self.work_day_edit.breaks.len() {
                    self.work_day_edit.breaks.remove(idx);
                }
                Task::none()
            }

            WorkDayMsg::BreakAdd => {
                self.work_day_edit.breaks.push(BreakFields::default());
                Task::none()
            }

            WorkDayMsg::EditSave => self.on_edit_save(),
        }
    }

    /// Clears the end time, records the gap as a break, saves the day and syncs the tray. A day
    /// that was not started is started: the tray menu can still offer yesterday's "Resume Day".
    fn on_resume(&mut self) -> Task<Message> {
        let (zone, now_stamp) = (self.zone.clone(), self.now_stamp);
        self.change_today(|day, now, offset| {
            if day.start_time.is_none() {
                day.start(now, offset);
                return;
            }
            // Record the gap as a break only when the stored end is genuinely
            // in the past, compared as instants — a manually entered future
            // end time would produce an inverted break (start > end).
            if let Some(
                ended @ Stamp {
                    value: DayEnd::At(ended_at),
                    offset: ended_offset,
                },
            ) = day.end_stamp()
                && ended
                    .instant(day.date, &zone)
                    .is_some_and(|at| at < now_stamp)
            {
                let resumed_at = Stamp::new(DayEnd::At(now), Some(offset));
                day.breaks.push(Break::new(
                    Stamp::new(ended_at, ended_offset),
                    Some(resumed_at),
                ));
            }
            day.set_end(None);
        });
        Task::none()
    }

    /// Runs a pending midnight split, then applies a work-day transition to
    /// today's record, whatever month the day view shows: the record is read
    /// from `work_day_store` when it holds today's month and saved with
    /// [`Self::save_work_days`], otherwise read from today's month file and
    /// that month saved. `work_day_store` changes only when it holds today's
    /// month. A save error is added to the error banner; the tray phase is
    /// synced afterwards.
    ///
    /// Synchronous in `update`: named exception to RSUI-08 (midnight-split spec),
    /// precedent `sync_tray_phase`.
    fn change_today(&mut self, change: impl FnOnce(&mut WorkDay, Time, UtcOffset)) {
        self.split_before_transition();
        let now = self.now;
        let today = now.date();
        let offset = self.zone.offset_at(self.now_stamp);
        let shown =
            self.work_day_store.year == today.year() && self.work_day_store.month == today.month();
        if shown {
            let mut day = self.work_day_store.get_or_default(today);
            change(&mut day, now.time(), offset);
            self.work_day_store.set(day);
            self.save_work_days(&[today]);
        } else {
            // Read fresh just now: saved whole.
            let (mut store, corrupt) =
                WorkDayStore::load(&self.settings.data_dir, today.year(), today.month());
            super::append_corrupt_banner(&mut self.error_banner, corrupt);
            let mut day = store.get_or_default(today);
            change(&mut day, now.time(), offset);
            store.set(day);
            if let Err(e) = store.save(&self.settings.data_dir) {
                super::append_banner(&mut self.error_banner, save_failed(&e));
            }
        }
        #[cfg(not(target_os = "macos"))]
        self.sync_tray_phase();
    }

    /// Validates the edited times and breaks, saves the day with
    /// [`Self::save_work_days`], leaves edit mode and syncs the tray.
    fn on_edit_save(&mut self) -> Task<Message> {
        let day = self.work_day_store.get_or_default(self.current_date);
        match apply_edit(&self.work_day_edit, &day, &self.zone) {
            Err(e) => self.error_banner = Some(e.to_string()),
            Ok(day) => {
                let date = day.date;
                self.work_day_store.set(day);
                self.save_work_days(&[date]);
                self.work_day_edit = WorkDayEditState::default();
                #[cfg(not(target_os = "macos"))]
                self.sync_tray_phase();
            }
        }
        Task::none()
    }
}
