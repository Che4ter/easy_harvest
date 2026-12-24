use super::account::{DayRequest, RETRY_SECS};
use super::entry_save::{CreatedEntry, SaveError, SaveRequest};
use super::{
    AssignmentsLoad, Date, EasyHarvest, Message, Page, ProjectAssignment, RunningSince, Task,
    TimeEntry,
};

// ── Entry form ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) struct EntryForm {
    /// None = create new; Some(id) = editing existing
    pub editing_id: Option<i64>,
    pub project_query: String,
    pub selected_project_idx: Option<usize>,
    /// stable (`project_id`, `task_id`) key that survives an assignments
    /// refresh — preferred over the index in Submit to avoid stale-index bugs.
    pub selected_project_key: Option<(i64, i64)>,
    pub hours_input: String,
    /// The hours first shown for the entry being edited; while the input still reads like this,
    /// the hours are left out of the update.
    pub hours_shown: Option<String>,
    /// `(project_id, hours)` of the entry being edited, so the budget preview
    /// only counts the change in hours.
    pub original: Option<(i64, f64)>,
    pub notes_input: String,
    pub error: Option<String>,
    /// True while an API create/update request is in flight — disables the
    /// submit button to prevent double-submit.
    pub submitting: bool,
    /// The number of this form's last request; the result of any other request is not for it.
    pub request: u64,
    /// The last create request got no usable answer, so the entry may exist: the day's entries
    /// are listed below the form.
    pub check_day: bool,
}

impl EntryForm {
    pub(crate) fn new() -> Self {
        Self {
            editing_id: None,
            project_query: String::new(),
            selected_project_idx: None,
            selected_project_key: None,
            hours_input: String::new(),
            hours_shown: None,
            original: None,
            notes_input: String::new(),
            error: None,
            submitting: false,
            request: 0,
            check_day: false,
        }
    }

    /// The form for `entry`, which stands at `hours` now.
    pub(crate) fn for_entry(
        entry: &TimeEntry,
        hours: f64,
        options: &[easy_harvest_core::state::favorites::ProjectOption],
    ) -> Self {
        let display = format!(
            "{} > {} — {}",
            entry.client.name, entry.project.name, entry.task.name
        );
        let found = options
            .iter()
            .enumerate()
            .find(|(_, o)| o.project_id == entry.project.id && o.task_id == entry.task.id);
        let idx = found.map(|(i, _)| i);
        let key = Some((entry.project.id, entry.task.id));
        let shown = crate::ui::format_hhmm(hours);
        Self {
            editing_id: Some(entry.id),
            project_query: found.map_or(display, |(_, o)| o.search_text.clone()),
            selected_project_idx: idx,
            selected_project_key: key,
            hours_input: shown.clone(),
            hours_shown: Some(shown),
            original: Some((entry.project.id, hours)),
            notes_input: entry.notes.clone().unwrap_or_default(),
            error: None,
            submitting: false,
            request: 0,
            check_day: false,
        }
    }

    /// The hours still read as they were first shown for the entry being edited.
    pub(super) fn hours_unchanged(&self) -> bool {
        self.hours_shown.as_deref() == Some(self.hours_input.trim())
    }
}

impl Default for EntryForm {
    fn default() -> Self {
        Self::new()
    }
}

/// Hours to send for the form's input. A timer may start from blank
/// (`None`, Harvest starts at zero) or from typed hours; a plain save needs hours.
pub(super) fn entry_hours(input: &str, start_timer: bool) -> Result<Option<f64>, &'static str> {
    match crate::ui::parse_hours(input) {
        Some(h) => Ok(Some(h)),
        None if start_timer && input.trim().is_empty() => Ok(None),
        None if start_timer => Err("Enter a valid number of hours, or leave it empty"),
        None => Err("Enter a valid number of hours"),
    }
}

// ── Entries / Timer ──────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum EntryMsg {
    Loaded(u64, Result<Vec<TimeEntry>, String>),
    /// The running-timer lookup for today's view.
    RunningLoaded(u64, Result<Option<RunningSince>, String>),
    AssignmentsLoaded(u64, Result<Vec<ProjectAssignment>, String>),
    SyncAssignments,
    ShowForm,
    Edit(i64),
    CancelForm,
    ProjectQueryChanged(String),
    ProjectSelected(usize),
    HoursChanged(String),
    NotesChanged(String),
    FocusHours,
    FocusNotes,
    Submit,
    /// Create the new entry with a running timer instead of fixed hours.
    StartTimer,
    Created(SaveRequest, Result<CreatedEntry, SaveError>),
    Updated(SaveRequest, Result<TimeEntry, SaveError>),
    DeleteRequest(i64),
    DeleteCancel,
    Delete(i64),
    /// The entry with this id was deleted, or why it was not.
    Deleted(i64, Result<(), SaveError>),
    TimerStart(i64),
    TimerStop(i64),
    TimerStarted(Result<TimeEntry, String>),
    TimerStopped(Result<TimeEntry, String>),
    TemplateApply(usize),
    /// Fill the hours field with the remaining unbooked worked time, i.e.
    /// the gap between the work-day timer and what's already booked today.
    FillRemaining,
}

impl EasyHarvest {
    /// The refresh by hand: asks Harvest for the assignments, not the cache.
    fn on_sync_assignments(&mut self) -> Task<Message> {
        self.assignments_gen += 1;
        if self.assignments.is_empty() {
            self.assignments_load = AssignmentsLoad::Waiting;
        }
        // Without a connection there is nothing to wait for.
        self.account_requests.is_refresh_awaited |= self.client.is_some();
        self.load_assignments_task()
    }

    pub(super) fn update_entries(&mut self, msg: EntryMsg) -> Task<Message> {
        match msg {
            EntryMsg::Loaded(r#gen, result) => self.on_entries_loaded(r#gen, result),

            EntryMsg::RunningLoaded(r#gen, result) => self.on_running_loaded(r#gen, result),
            EntryMsg::AssignmentsLoaded(r#gen, result) => self.on_assignments_loaded(r#gen, result),

            EntryMsg::SyncAssignments => self.on_sync_assignments(),

            EntryMsg::ShowForm => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                self.entry_form = Some(EntryForm::new());
                Task::none()
            }

            EntryMsg::Edit(id) => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    self.entry_form = Some(EntryForm::for_entry(
                        entry,
                        self.live_hours(entry),
                        &self.cached_project_options,
                    ));
                }
                Task::none()
            }

            EntryMsg::CancelForm => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                // A running request creates or changes the entry all the same.
                if self.entry_form.as_ref().is_some_and(|f| f.submitting) {
                    return Task::none();
                }
                self.entry_form = None;
                Task::none()
            }

            EntryMsg::ProjectQueryChanged(q) => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                if let Some(form) = &mut self.entry_form {
                    form.project_query = q;
                    form.selected_project_idx = None;
                    form.selected_project_key = None;
                }
                Task::none()
            }

            EntryMsg::ProjectSelected(idx) => self.on_project_selected(idx),

            EntryMsg::HoursChanged(h) => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                if let Some(form) = &mut self.entry_form {
                    form.hours_input = h;
                }
                Task::none()
            }

            EntryMsg::NotesChanged(n) => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                if let Some(form) = &mut self.entry_form {
                    form.notes_input = n;
                }
                Task::none()
            }

            EntryMsg::FocusHours => self.on_focus("form_hours"),

            EntryMsg::FocusNotes => self.on_focus("form_notes"),

            EntryMsg::Submit => self.submit_entry(false),

            EntryMsg::StartTimer => self.submit_entry(true),

            EntryMsg::Created(request, result) => self.on_created(request, result),

            EntryMsg::Updated(request, result) => self.on_updated(request, result),

            EntryMsg::DeleteRequest(id) => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                self.pending_delete = Some(id);
                Task::none()
            }

            EntryMsg::DeleteCancel => {
                if self.impersonating.is_some() {
                    return Task::none();
                }
                self.pending_delete = None;
                Task::none()
            }

            EntryMsg::Delete(id) => self.on_delete(id),

            EntryMsg::Deleted(id, result) => self.on_deleted(id, result),

            EntryMsg::TimerStart(id) => self.on_timer_start(id),

            EntryMsg::TimerStop(id) => self.on_timer_stop(id),

            EntryMsg::TimerStarted(result) => self.on_timer_started(result),

            EntryMsg::TimerStopped(result) => self.on_timer_stopped(result),

            EntryMsg::FillRemaining => self.on_fill_remaining(),

            EntryMsg::TemplateApply(idx) => self.on_template_apply(idx),
        }
    }

    /// What the day page says in the place of its entries while Harvest has not told them.
    pub(crate) fn day_note(&self) -> Option<&'static str> {
        let is_missing = self.client.is_some() && self.day_loaded != Some(self.current_date);
        if self.loading {
            Some("Loading\u{2026}")
        } else {
            (self.entries.is_empty() && is_missing).then_some("Not loaded.")
        }
    }

    /// On the clock tick: asks again for the shown day after a failure, as
    /// [`Self::retry_profile`] does for the user. "Loading…" does not flash meanwhile, and an
    /// open question about an entry is not closed.
    pub(super) fn retry_day(&mut self) -> Task<Message> {
        let DayRequest::Failed(asked) = self.account_requests.day else {
            return Task::none();
        };
        let is_due = self.now_stamp.seconds_since(asked) >= RETRY_SECS;
        let is_shown = self.page == Page::Day && self.pending_delete.is_none();
        if is_due && is_shown && self.client.is_some() && !self.is_setup_open() {
            self.reload_day()
        } else {
            Task::none()
        }
    }

    fn on_entries_loaded(
        &mut self,
        r#gen: u64,
        result: Result<Vec<TimeEntry>, String>,
    ) -> Task<Message> {
        if r#gen != self.entries_gen {
            return Task::none();
        }
        self.end_loading(&Page::Day);
        self.account_requests.day = match (&result, self.account_requests.day) {
            (Err(_), DayRequest::Running(asked)) => DayRequest::Failed(asked),
            _ => DayRequest::Over,
        };
        self.day_loaded = result.is_ok().then_some(self.current_date);
        self.pending_delete = None;
        self.note_repeated("Could not load the day", &result);
        let Ok(entries) = result else {
            return Task::none();
        };
        self.entries = entries;
        self.booking.hours_read_at = self.now_stamp;
        if self.current_date == self.now.date() {
            return self.load_running_entry_task();
        }
        self.running_since = None;
        Task::none()
    }

    /// Focuses the form field `id`; read-only while impersonating.
    fn on_focus(&self, id: &'static str) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        iced::widget::operation::focus(iced::widget::Id::new(id))
    }

    /// Discards stale responses and rebuilds the project options and task list.
    fn on_assignments_loaded(
        &mut self,
        r#gen: u64,
        result: Result<Vec<ProjectAssignment>, String>,
    ) -> Task<Message> {
        // discard stale responses that arrived after a newer load
        // was dispatched (e.g. user switched pages mid-request).
        if r#gen != self.assignments_gen {
            return Task::none();
        }
        // Nothing was cached for an unknown user, so the next load may not use the cache either.
        self.account_requests.is_refresh_awaited &= self.harvest_user_id.is_none();
        if result.is_ok() || !self.tells_missing_tasks() {
            self.note_outcome("Could not load your projects and tasks", &result);
        }
        match result {
            Ok(assignments) => {
                self.assignments = assignments;
                self.assignments_load = AssignmentsLoad::Loaded;
                self.recompute_project_options();
                self.recompute_task_list();
            }
            Err(e) => self.assignments_load = AssignmentsLoad::Failed(e),
        }
        Task::none()
    }

    fn on_project_selected(&mut self, idx: usize) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(form) = &mut self.entry_form {
            let options = self.cached_project_options.clone();
            if let Some(opt) = options.get(idx) {
                form.project_query.clone_from(&opt.search_text);
                form.selected_project_idx = Some(idx);
                // also store the stable key so Submit can re-resolve
                // after an assignments refresh invalidates the index.
                form.selected_project_key = Some((opt.project_id, opt.task_id));
                form.error = None;
            }
        }
        Task::none()
    }

    /// Sends the delete request to Harvest.
    fn on_delete(&mut self, id: i64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        self.pending_delete = None;
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        if !self.booking.start_deletion(id, self.current_date) {
            return Task::none();
        }
        self.answer_for_account(Task::perform(
            async move { client.delete_time_entry(id).await.map_err(Into::into) },
            move |result| Message::Entry(Box::new(EntryMsg::Deleted(id, result))),
        ))
    }

    /// Removes the entry from the list and its hours from the budget bookings.
    fn on_deleted(&mut self, id: i64, result: Result<(), SaveError>) -> Task<Message> {
        let date = self.booking.end_deletion(id, &result);
        let what = "A booking was not deleted";
        if self.take_own_answer(what, result).is_some() {
            let old = self.entries.iter().find(|e| e.id == id).cloned();
            self.apply_booking_to_budgets(old.as_ref(), None);
            self.entries.retain(|e| e.id != id);
        }
        date.map_or_else(Task::none, |date| self.follow_own_booking(date))
    }

    /// Asks Harvest to restart the entry's timer.
    fn on_timer_start(&mut self, id: i64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        self.answer_for_account(Task::perform(
            async move {
                client
                    .restart_timer(id)
                    .await
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Entry(Box::new(EntryMsg::TimerStarted(result))),
        ))
    }

    /// Asks Harvest to stop the entry's timer.
    fn on_timer_stop(&mut self, id: i64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        self.answer_for_account(Task::perform(
            async move { client.stop_timer(id).await.map_err(|e| super::report(&e)) },
            |result| Message::Entry(Box::new(EntryMsg::TimerStopped(result))),
        ))
    }

    /// Stores the started entry as the only running one; ignores responses for another date.
    fn on_timer_started(&mut self, result: Result<TimeEntry, String>) -> Task<Message> {
        let what = "The timer was not started";
        let Some(updated) = self.take_own_answer(what, result) else {
            return Task::none();
        };
        let stopped = self.stop_other_timers();
        // The user may have moved to another day while the request was in flight.
        if updated.spent_date == self.current_date.iso()
            && let Some(e) = self.entries.iter_mut().find(|e| e.id == updated.id)
        {
            *e = updated;
        }
        stopped
    }

    /// Stores the stopped entry; ignores responses for another date.
    fn on_timer_stopped(&mut self, result: Result<TimeEntry, String>) -> Task<Message> {
        let date = result.as_ref().map(|e| Date::parse_iso(&e.spent_date));
        let date = date.ok().flatten();
        // The user may have moved to another day while the request was in flight.
        let what = "The timer was not stopped";
        if let Some(updated) = self.take_own_answer(what, result)
            && updated.spent_date == self.current_date.iso()
            && let Some(e) = self.entries.iter_mut().find(|e| e.id == updated.id)
        {
            *e = updated;
        }
        date.map_or_else(Task::none, |date| self.follow_own_booking(date))
    }

    /// Fills the hours input with the gap between the work-day timer and the booked hours.
    fn on_fill_remaining(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if self.entry_form.is_none() {
            return Task::none();
        }
        let remaining = self.hours_to_fill();
        let total_mins = easy_harvest_core::state::work_day::hours_to_minutes(remaining);
        let h = total_mins / 60;
        let m = total_mins % 60;
        if let Some(form) = &mut self.entry_form {
            form.hours_input = format!("{h}:{m:02}");
        }
        Task::none()
    }

    /// Prefills the entry form, opening it if needed, from the template.
    fn on_template_apply(&mut self, idx: usize) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(tpl) = self.templates.entries.get(idx).cloned() else {
            return Task::none();
        };
        let opts = self.cached_project_options.clone();
        let found = opts
            .iter()
            .enumerate()
            .find(|(_, o)| o.project_id == tpl.project_id && o.task_id == tpl.task_id);
        let form = self.entry_form.get_or_insert_with(EntryForm::new);
        if let Some((p, opt)) = found {
            form.project_query = format!(
                "{} \u{203a} {} \u{2014} {}",
                opt.client_name, opt.project_name, opt.task_name
            );
            form.selected_project_idx = Some(p);
            // store stable key alongside the index.
            form.selected_project_key = Some((opt.project_id, opt.task_id));
            form.error = None;
        } else {
            // Never keep an earlier choice: the template's hours and note are not for it.
            form.project_query.clear();
            form.selected_project_idx = None;
            form.selected_project_key = None;
            form.error = Some(
                "The project of this template is not in your project list. Select a project."
                    .into(),
            );
        }
        form.hours_input.clone_from(&tpl.hours);
        form.notes_input = tpl.notes;
        Task::none()
    }

    /// New entries on today's sheet can start a timer instead of fixed hours.
    pub(crate) fn can_start_timer(&self) -> bool {
        self.entry_form
            .as_ref()
            .is_some_and(|f| f.editing_id.is_none())
            && self.current_date == self.now.date()
    }
}

/// Message for picking a template from the "More" list: the same path as
/// pressing its chip.
pub(crate) fn template_choice_message(
    choice: easy_harvest_core::state::templates::TemplateChoice,
) -> Message {
    Message::Entry(Box::new(EntryMsg::TemplateApply(usize::from(choice))))
}
