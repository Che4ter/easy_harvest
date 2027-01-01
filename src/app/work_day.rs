use super::account::Retry;
use super::work_day_edit::{BreakFields, apply_edit};
use super::work_day_save::{DayChange, holds};
use super::{EasyHarvest, Message, Task, UnsubmittedMsg, WorkDayEditState};
use crate::app::Topic;
use easy_harvest_core::state::work_day::{Break, DayEnd, Stamp, WorkDay, WorkPhase};
use easy_harvest_core::time::{Time, UtcOffset};

// ── Work Day messages ───────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum WorkDayMsg {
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

/// The banner line for a change of today that does not fit because the day before, which still
/// runs, could not be split yet.
const SPLIT_WAITS: &str = "Nothing was saved: the work day that runs since before midnight cannot be read at the moment, its file may still be syncing. Try again in a minute.";

impl EasyHarvest {
    pub(super) fn update_work_day(&mut self, msg: WorkDayMsg) -> Task<Message> {
        match msg {
            WorkDayMsg::Start => {
                let fits = |p| p == WorkPhase::NotStarted;
                self.change_today(DayChange::Start, fits, WorkDay::start);
                Task::none()
            }

            WorkDayMsg::StartBreak => {
                let fits = |p| p == WorkPhase::Working;
                self.change_today(DayChange::StartBreak, fits, WorkDay::start_break);
                Task::none()
            }

            WorkDayMsg::EndBreak => {
                let fits = |p| p == WorkPhase::OnBreak;
                self.change_today(DayChange::EndBreak, fits, WorkDay::end_break);
                Task::none()
            }

            WorkDayMsg::End => {
                let fits = |p| matches!(p, WorkPhase::Working | WorkPhase::OnBreak);
                self.change_today(DayChange::End, fits, WorkDay::end);
                Task::none()
            }

            WorkDayMsg::Resume => self.on_resume(),

            WorkDayMsg::Tick => self.by_clock(Self::on_tick),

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

    fn on_tick(&mut self) -> Task<Message> {
        self.recheck_split();
        self.sync_tray_phase();
        let update = self.check_for_update_when_due();
        let profile = self.retry_profile(Retry::WhenDue);
        let day = self.retry_day();
        if !self.window.visible {
            return Task::batch([update, profile, day]);
        }
        // Throttled, so this re-checks every few minutes while visible.
        let unsubmitted = self.update_unsubmitted(UnsubmittedMsg::Check { force: false });
        Task::batch([update, profile, day, unsubmitted])
    }

    /// Clears the end time, records the gap as a break, saves the day and syncs the tray. A day
    /// that was not started is started: the tray menu can still offer yesterday's "Resume Day".
    fn on_resume(&mut self) -> Task<Message> {
        let (zone, now_stamp) = (self.zone.clone(), self.now_stamp);
        self.change_today(
            DayChange::Resume,
            |p| matches!(p, WorkPhase::Ended | WorkPhase::NotStarted),
            |day, now, offset| {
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
            },
        );
        Task::none()
    }

    /// Runs a pending midnight split, then applies a work-day transition to
    /// today's record, whatever month the day view shows: the record is the
    /// one today's month file holds now. When another computer changed it
    /// since it was shown and the transition no longer `fits` its phase,
    /// nothing is saved: the view shows the record and the banner says so. So
    /// a start from there is never replaced. A transition that does not fit
    /// the shown record does nothing, unless the split still waits for a
    /// file: then the banner says so. A save error is added to the
    /// error banner; the tray phase is synced afterwards.
    ///
    /// Synchronous in `update`: named exception to RSUI-08 (midnight-split spec),
    /// precedent `sync_tray_phase`.
    fn change_today(
        &mut self,
        kind: DayChange,
        fits: impl FnOnce(WorkPhase) -> bool,
        change: impl FnOnce(&mut WorkDay, Time, UtcOffset),
    ) {
        self.split_before_transition();
        let now = self.now;
        let today = now.date();
        let offset = self.zone.offset_at(self.now_stamp);
        if let Some(mut month) = self.open_work_month(today, kind) {
            let mut day = month.get_or_default(today);
            let is_as_shown = holds(&self.work_day_store, today)
                && self.work_day_store.get_or_default(today) == day;
            if fits(day.phase()) {
                change(&mut day, now.time(), offset);
                month.set(day);
                self.save_work_month(month, Some((today, kind)));
            } else if day.phase() == WorkPhase::NotStarted && self.midnight.is_split_pending() {
                self.tell_day_not_saved(Topic::WorkDaySave(today, kind), SPLIT_WAITS.to_owned());
            } else if !is_as_shown {
                self.show_work_month(month);
                self.tell_day_not_saved(
                    Topic::WorkDayChanged(today),
                    "Nothing was saved: today's work day was changed on another computer. Check it and try again.".to_owned(),
                );
            }
        }
        // Also the split before it: without that the change may not even fit.
        self.notices.blame_user();
        self.sync_tray_phase();
    }

    /// Validates the edited times and breaks, saves the day, leaves edit mode
    /// and syncs the tray. A day that another computer or the tray menu changed
    /// since the edit was opened is not replaced: the edit opens again with
    /// that day. After a failed save the edit stays open.
    fn on_edit_save(&mut self) -> Task<Message> {
        let Some(opened) = self.work_day_edit.opened.clone() else {
            return Task::none();
        };
        let edited = apply_edit(&self.work_day_edit, &opened, &self.zone);
        self.note_outcome(Topic::WorkDayInput, "The work day was not saved", &edited);
        let Ok(edited) = edited else {
            return Task::none();
        };
        let kind = DayChange::Edit;
        let Some(mut month) = self.open_work_month(self.current_date, kind) else {
            return Task::none();
        };
        let found = month.get_or_default(self.current_date);
        if found == opened {
            month.set(edited);
            if self.save_work_month(month, Some((self.current_date, kind))) {
                self.work_day_edit = WorkDayEditState::default();
            }
        } else {
            self.show_work_month(month);
            self.work_day_edit = WorkDayEditState::open(&found);
            self.notices.add(
                Topic::WorkDayChanged(self.current_date),
                "Nothing was saved: this work day has changed in the meantime. Its times are shown now; correct them and save again.".to_owned(),
            );
        }
        self.sync_tray_phase();
        Task::none()
    }
}
