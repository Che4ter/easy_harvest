use super::{EasyHarvest, Message, Task, UnsubmittedMsg};
use easy_harvest_core::state::work_day::{Break, DayEnd, Stamp, WorkDay};
use easy_harvest_core::time::{Time, UtcOffset};
use easy_harvest_store::persistence::WorkDayStore;

// ── Work Day edit state ─────────────────────────────────────────────────────

#[derive(Debug, Clone, Default)]
pub struct WorkDayEditState {
    pub edit_mode: bool,
    pub start_input: String,
    pub end_input: String,
    /// (`break_start_str`, `break_end_str`) per break in edit mode
    pub break_inputs: Vec<(String, String)>,
}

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
    /// Save the work day store and surface any error via the error banner.
    fn save_work_day(&mut self) {
        if let Err(e) = self.work_day_store.save(&self.settings.data_dir) {
            self.error_banner = Some(format!("Failed to save work day: {e}"));
        }
    }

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
                // Throttled, so this re-checks every few minutes while visible.
                self.update_unsubmitted(UnsubmittedMsg::Check { force: false })
            }

            WorkDayMsg::EditStart => {
                let day = self.work_day_store.get_or_default(self.current_date);
                self.work_day_edit.start_input = day.start_time.map_or_default(Time::hh_mm);
                self.work_day_edit.end_input = day.end_time.map_or_default(Time::hh_mm);
                self.work_day_edit.break_inputs = day
                    .breaks
                    .iter()
                    .map(|b| (b.start.hh_mm(), b.end.map_or_default(Time::hh_mm)))
                    .collect();
                self.work_day_edit.edit_mode = true;
                Task::none()
            }

            WorkDayMsg::EditCancel => {
                self.work_day_edit.edit_mode = false;
                self.work_day_edit.break_inputs.clear();
                Task::none()
            }

            WorkDayMsg::StartInputChanged(v) => {
                self.work_day_edit.start_input = v;
                Task::none()
            }

            WorkDayMsg::EndInputChanged(v) => {
                self.work_day_edit.end_input = v;
                Task::none()
            }

            WorkDayMsg::BreakStartChanged(idx, v) => {
                if let Some(b) = self.work_day_edit.break_inputs.get_mut(idx) {
                    b.0 = v;
                }
                Task::none()
            }

            WorkDayMsg::BreakEndChanged(idx, v) => {
                if let Some(b) = self.work_day_edit.break_inputs.get_mut(idx) {
                    b.1 = v;
                }
                Task::none()
            }

            WorkDayMsg::BreakDelete(idx) => {
                if idx < self.work_day_edit.break_inputs.len() {
                    self.work_day_edit.break_inputs.remove(idx);
                }
                Task::none()
            }

            WorkDayMsg::BreakAdd => {
                self.work_day_edit
                    .break_inputs
                    .push((String::new(), String::new()));
                Task::none()
            }

            WorkDayMsg::EditSave => self.on_edit_save(),
        }
    }

    /// Clears the end time, records the gap as a break, saves the day and syncs the tray.
    fn on_resume(&mut self) -> Task<Message> {
        let (zone, now_stamp) = (self.zone.clone(), self.now_stamp);
        self.change_today(|day, now, offset| {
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
    /// from `work_day_store` when it holds today's month, otherwise from
    /// today's month file, and that month is saved. `work_day_store` changes
    /// only when it holds today's month. A save error is added to the error
    /// banner; the tray phase is synced afterwards.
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
        let mut other = if shown {
            None
        } else {
            let (store, corrupt) =
                WorkDayStore::load(&self.settings.data_dir, today.year(), today.month());
            super::append_corrupt_banner(&mut self.error_banner, corrupt);
            Some(store)
        };
        let store = other.as_mut().unwrap_or(&mut self.work_day_store);
        let mut day = store.get_or_default(today);
        change(&mut day, now.time(), offset);
        store.set(day);
        if let Err(e) = store.save(&self.settings.data_dir) {
            super::append_banner(
                &mut self.error_banner,
                format!("Failed to save work day: {e}"),
            );
        }
        #[cfg(not(target_os = "macos"))]
        self.sync_tray_phase();
    }

    /// Validates the edited times and breaks, saves the day, leaves edit mode and syncs the tray.
    fn on_edit_save(&mut self) -> Task<Message> {
        let mut day = self.work_day_store.get_or_default(self.current_date);
        let mut errors: Vec<&str> = Vec::new();

        // Edited times are written without an offset (and an end without the
        // 24:00 flag), so no stale offset or flag survives an edit.
        if self.work_day_edit.start_input.is_empty() {
            day.set_start(None);
        } else {
            match Time::parse_hh_mm(&self.work_day_edit.start_input) {
                Some(t) => day.set_start(Some(Stamp::new(t, None))),
                None => errors.push("Invalid start time"),
            }
        }

        if self.work_day_edit.end_input.is_empty() {
            day.set_end(None);
        } else {
            match Time::parse_hh_mm(&self.work_day_edit.end_input) {
                Some(t) => day.set_end(Some(Stamp::new(DayEnd::At(t), None))),
                None => errors.push("Invalid end time"),
            }
        }

        if !errors.is_empty() {
            self.error_banner = Some(errors.join(", ") + " (use HH:MM)");
            return Task::none();
        }

        // Validate envelope: end must be after start when both are set.
        if let (Some(s), Some(e)) = (day.start_time, day.end_time)
            && e <= s
        {
            self.error_banner = Some("End time must be after start time".into());
            return Task::none();
        }

        let mut break_errors = false;
        let breaks: Vec<_> = self
            .work_day_edit
            .break_inputs
            .iter()
            .filter_map(|(s, e)| {
                let Some(start) = Time::parse_hh_mm(s) else {
                    break_errors = true;
                    return None;
                };
                let end = if e.is_empty() {
                    None
                } else if let Some(t) = Time::parse_hh_mm(e) {
                    Some(t)
                } else {
                    break_errors = true;
                    return None;
                };
                if let Some(nd) = end {
                    // Zero-duration break (start == end): silently drop rather than error.
                    if start == nd {
                        return None;
                    }
                    if start > nd {
                        break_errors = true;
                        return None;
                    }
                }
                Some(Break::new(
                    Stamp::new(start, None),
                    end.map(|t| Stamp::new(DayEnd::At(t), None)),
                ))
            })
            .collect();

        if break_errors {
            self.error_banner = Some("Invalid break times (use HH:MM, start < end)".into());
            return Task::none();
        }

        // validate that every break falls within the work-day
        // envelope [start_time, end_time].  Breaks outside the envelope
        // would produce negative or nonsensical worked-hours values.
        if let (Some(ws), Some(we)) = (day.start_time, day.end_time) {
            for b in &breaks {
                if b.start < ws || b.start >= we {
                    self.error_banner =
                        Some("Each break must start within the work day (start..end)".into());
                    return Task::none();
                }
                if let Some(be) = b.end
                    && be > we
                {
                    self.error_banner =
                        Some("Break end time must not exceed the work day end time".into());
                    return Task::none();
                }
            }
        }

        day.breaks = breaks;

        self.work_day_store.set(day);
        self.save_work_day();
        self.work_day_edit.edit_mode = false;
        self.work_day_edit.break_inputs.clear();
        #[cfg(not(target_os = "macos"))]
        self.sync_tray_phase();
        Task::none()
    }
}
