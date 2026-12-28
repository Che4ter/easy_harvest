use super::account::{AccountRequest, RETRY_SECS};
use super::entry_save::{CreatedEntry, QuickChange, SaveError, SaveRequest};
use super::{
    AssignmentsLoad, Date, EasyHarvest, ListEntry, Message, Page, Person, ProjectAssignment,
    RunningSince, Task, TimeEntry,
};
use crate::app::Topic;
use easy_harvest_core::show::{h_mm, minutes};
use easy_harvest_core::typed;

// ── Entry form ──────────────────────────────────────────────────────────────

/// What the form for an existing entry needs to know about it before the changes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct OriginalEntry {
    /// Its (`project_id`, `task_id`).
    pub project_key: (i64, i64),
    /// The budgets count them already.
    pub hours: f64,
}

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
    /// The entry being edited, as it was when the form opened.
    pub original: Option<OriginalEntry>,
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
        let project_key = (entry.project.id, entry.task.id);
        let shown = h_mm(hours);
        Self {
            editing_id: Some(entry.id),
            project_query: found.map_or(display, |(_, o)| o.search_text.clone()),
            selected_project_idx: idx,
            selected_project_key: Some(project_key),
            hours_input: shown.clone(),
            hours_shown: Some(shown),
            original: Some(OriginalEntry { project_key, hours }),
            notes_input: entry.notes.clone().unwrap_or_default(),
            error: None,
            submitting: false,
            request: 0,
            check_day: false,
        }
    }

    /// The entry being edited stays on its project and task.
    pub(super) fn keeps_project(&self) -> bool {
        let original = self.original.map(|entry| entry.project_key);
        original.is_some() && original == self.selected_project_key
    }

    /// The hours still read as they were first shown for the entry being edited.
    pub(crate) fn hours_unchanged(&self) -> bool {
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
    match typed::hours(input) {
        Some(h) => Ok(Some(h)),
        None if start_timer && input.trim().is_empty() => Ok(None),
        None if start_timer => Err("Enter a valid number of hours, or leave it empty"),
        None => Err("Enter a valid number of hours"),
    }
}

// ── Entries / Timer ──────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum EntryMsg {
    Loaded(Result<Vec<TimeEntry>, String>),
    /// The running-timer lookup for today's view.
    RunningLoaded(Result<Option<RunningSince>, String>),
    AssignmentsLoaded(Result<Vec<ProjectAssignment>, String>),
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
    Delete(i64),
    /// The entry with this id was deleted, or why it was not.
    Deleted(i64, Result<(), SaveError>),
    TimerStart(i64),
    TimerStop(i64),
    TimerStarted(i64, Result<TimeEntry, SaveError>),
    TimerStopped(i64, Result<TimeEntry, SaveError>),
    TemplateApply(usize),
    /// Fill the hours field with the remaining unbooked worked time, i.e.
    /// the gap between the work-day timer and what's already booked today.
    FillRemaining,
}

fn focus_field(id: &'static str) -> Task<Message> {
    iced::widget::operation::focus(iced::widget::Id::new(id))
}

impl EasyHarvest {
    /// The refresh by hand: asks Harvest for the assignments, not the cache.
    fn on_sync_assignments(&mut self) -> Task<Message> {
        if self.assignments.is_empty() {
            self.assignments_load = AssignmentsLoad::Waiting;
        }
        // Without a connection there is nothing to wait for.
        self.account_requests.is_refresh_awaited |= self.client.is_some();
        self.load_assignments_task()
    }

    pub(super) fn update_entries(&mut self, msg: EntryMsg) -> Task<Message> {
        match msg {
            EntryMsg::Loaded(result) => self.on_entries_loaded(result),

            EntryMsg::RunningLoaded(result) => self.on_running_loaded(result),
            EntryMsg::AssignmentsLoaded(result) => self.on_assignments_loaded(result),

            EntryMsg::SyncAssignments => self.on_sync_assignments(),

            EntryMsg::ShowForm => {
                self.entry_form = Some(EntryForm::new());
                self.load_budgets_for_form()
            }

            EntryMsg::Edit(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    self.entry_form = Some(EntryForm::for_entry(
                        entry,
                        self.live_hours(entry),
                        &self.cached_project_options,
                    ));
                }
                self.load_budgets_for_form()
            }

            EntryMsg::CancelForm => {
                // A running request creates or changes the entry all the same.
                if self.entry_form.as_ref().is_some_and(|f| f.submitting) {
                    return Task::none();
                }
                self.entry_form = None;
                Task::none()
            }

            EntryMsg::ProjectQueryChanged(q) => {
                if let Some(form) = &mut self.entry_form {
                    form.project_query = q;
                    form.selected_project_idx = None;
                    form.selected_project_key = None;
                }
                Task::none()
            }

            EntryMsg::ProjectSelected(idx) => self.on_project_selected(idx),

            EntryMsg::HoursChanged(h) => {
                if let Some(form) = &mut self.entry_form {
                    form.hours_input = h;
                }
                Task::none()
            }

            EntryMsg::NotesChanged(n) => {
                if let Some(form) = &mut self.entry_form {
                    form.notes_input = n;
                }
                Task::none()
            }

            EntryMsg::FocusHours => focus_field("form_hours"),

            EntryMsg::FocusNotes => focus_field("form_notes"),

            EntryMsg::Submit => self.submit_entry(false),

            EntryMsg::StartTimer => self.submit_entry(true),

            EntryMsg::Created(request, result) => self.on_created(request, result),

            EntryMsg::Updated(request, result) => self.on_updated(request, result),

            EntryMsg::Delete(id) => self.on_delete(id),

            EntryMsg::Deleted(id, result) => self.on_deleted(id, result),

            EntryMsg::TimerStart(id) => self.on_timer_start(id),

            EntryMsg::TimerStop(id) => self.on_timer_stop(id),

            EntryMsg::TimerStarted(id, result) => self.on_timer_started(id, result),

            EntryMsg::TimerStopped(id, result) => self.on_timer_stopped(id, result),

            EntryMsg::FillRemaining => self.on_fill_remaining(),

            EntryMsg::TemplateApply(idx) => self.on_template_apply(idx),
        }
    }

    /// What the day page says in the place of its entries while Harvest has not told them.
    pub(crate) fn day_note(&self) -> Option<&'static str> {
        if self.is_loading(&Page::Day) {
            Some("Loading\u{2026}")
        } else {
            (self.entries.is_empty() && !self.is_day_known()).then_some("Not loaded.")
        }
    }

    /// Whether `entries` are those of the shown day. Without them nobody knows what is left to
    /// book. An app without a connection has no other entries to wait for.
    pub(crate) fn is_day_known(&self) -> bool {
        self.client.is_none() || self.day_loaded == Some(self.current_date)
    }

    /// What stands in the place of the entries that show whether a booking was saved: those from
    /// before the save do not count.
    pub(crate) fn check_note(&self) -> Option<&'static str> {
        if self.is_running(AccountRequest::Day) {
            Some("Loading\u{2026}")
        } else {
            (!self.is_day_known()).then_some("Not loaded.")
        }
    }

    /// On the clock tick: asks again for the shown day after a failure, as
    /// [`Self::retry_profile`] does for the user, who has to be known first. "Loading…" does not
    /// flash meanwhile, and an open question about an entry is not closed.
    pub(super) fn retry_day(&mut self) -> Task<Message> {
        let is_due = !self.is_running(AccountRequest::Day)
            && self
                .account_requests
                .day_asked_at
                .is_some_and(|asked| self.now_stamp.is_due(asked, RETRY_SECS));
        let is_shown = self.page == Page::Day && !self.is_asking_about_day_entry();
        let is_known = self.client.is_some() && self.effective_user_id().is_some();
        if is_due && is_shown && is_known && !self.is_setup_open() {
            self.reload_day()
        } else {
            Task::none()
        }
    }

    fn on_entries_loaded(&mut self, result: Result<Vec<TimeEntry>, String>) -> Task<Message> {
        if result.is_ok() {
            self.account_requests.day_asked_at = None;
        }
        self.day_loaded = result.is_ok().then_some(self.current_date);
        self.note_repeated(Topic::Day, "Could not load the day", &result);
        let Ok(entries) = result else {
            self.close_day_question();
            return Task::none();
        };
        if !self.is_asked_entry_in(&entries) {
            self.close_day_question();
        }
        self.entries = entries;
        self.booking.hours_read_at = self.now_stamp;
        if self.current_date == self.now.date() {
            return self.load_running_entry_task();
        }
        self.running_since = None;
        Task::none()
    }

    /// Whether the booking that the open question is about is one of `entries` and still the same,
    /// apart from the hours a timer adds.
    fn is_asked_entry_in(&self, entries: &[TimeEntry]) -> bool {
        let Some((_, ListEntry::DayEntry(id))) = self.pensum.question else {
            return false;
        };
        let find = |entries: &[TimeEntry]| {
            let entry = entries.iter().find(|entry| entry.id == id)?;
            let date = entry.spent_date.clone();
            Some((date, entry.project.id, entry.task.id, entry.notes.clone()))
        };
        let now = find(entries);
        now.is_some() && now == find(&self.entries)
    }

    /// Rebuilds the project options and task list.
    fn on_assignments_loaded(
        &mut self,
        result: Result<Vec<ProjectAssignment>, String>,
    ) -> Task<Message> {
        // Nothing was cached for an unknown user, so the next load may not use the cache either.
        self.account_requests.is_refresh_awaited &= self.harvest_user_id.is_none();
        if result.is_ok() || !self.tells_missing_tasks() {
            let what = "Could not load your projects and tasks";
            self.note_outcome(Topic::Assignments, what, &result);
        }
        match result {
            Ok(assignments) => {
                // They were written in the folder too, off this thread: a refusal shows here.
                self.look_at_schema();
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
        self.close_delete_question(Person::Own, ListEntry::DayEntry(id));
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
        let look = self.look_at_unconfirmed(&result);
        let what = QuickChange::Deletion;
        let mut budgets = Task::none();
        if self
            .take_own_answer(Topic::BookingDeletion(id), what, result)
            .is_some()
        {
            let at = self.entries.iter().position(|e| e.id == id);
            budgets = if let Some(old) = at.map(|at| self.entries.remove(at)) {
                self.apply_booking_to_budgets(Some(&old), None);
                Task::none()
            } else {
                self.reload_budgets()
            };
        }
        if let Some(date) = date {
            self.follow_own_booking(date);
        }
        Task::batch([look, budgets])
    }

    /// Asks Harvest to restart the entry's timer, once until it has answered.
    fn on_timer_start(&mut self, id: i64) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        if !self.booking.timers_under_way.insert(id) {
            return Task::none();
        }
        self.answer_for_account(Task::perform(
            async move { client.restart_timer(id).await.map_err(Into::into) },
            move |result| Message::Entry(Box::new(EntryMsg::TimerStarted(id, result))),
        ))
    }

    /// Asks Harvest to stop the entry's timer, once until it has answered.
    fn on_timer_stop(&mut self, id: i64) -> Task<Message> {
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        if !self.booking.timers_under_way.insert(id) {
            return Task::none();
        }
        self.answer_for_account(Task::perform(
            async move { client.stop_timer(id).await.map_err(Into::into) },
            move |result| Message::Entry(Box::new(EntryMsg::TimerStopped(id, result))),
        ))
    }

    /// Stores the started entry as the only running one. The user may have moved to another day.
    fn on_timer_started(&mut self, id: i64, result: Result<TimeEntry, SaveError>) -> Task<Message> {
        self.booking.timers_under_way.remove(&id);
        let look = self.look_at_unconfirmed(&result);
        let what = QuickChange::TimerStart;
        let Some(updated) = self.take_own_answer(Topic::TimerStart(id), what, result) else {
            return look;
        };
        let stopped = self.stop_other_timers();
        Task::batch([look, stopped, self.take_over_entry(&updated)])
    }

    /// Stores the stopped entry. The user may have moved to another day.
    fn on_timer_stopped(&mut self, id: i64, result: Result<TimeEntry, SaveError>) -> Task<Message> {
        self.booking.timers_under_way.remove(&id);
        let date = result.as_ref().map(|e| Date::parse_iso(&e.spent_date));
        let date = date.ok().flatten();
        let look = self.look_at_unconfirmed(&result);
        let what = QuickChange::TimerStop;
        let budgets = match self.take_own_answer(Topic::TimerStop(id), what, result) {
            Some(updated) => self.take_over_entry(&updated),
            None => Task::none(),
        };
        if let Some(date) = date {
            self.follow_own_booking(date);
        }
        Task::batch([look, budgets])
    }

    /// Fills the hours input with the gap between the work-day timer and the booked hours.
    fn on_fill_remaining(&mut self) -> Task<Message> {
        if self.entry_form.is_none() || !self.is_day_known() {
            return Task::none();
        }
        let remaining = self.hours_to_fill();
        let total = easy_harvest_core::state::work_day::hours_to_minutes(remaining);
        if let Some(form) = &mut self.entry_form {
            form.hours_input = minutes(total);
        }
        Task::none()
    }

    /// Prefills the entry form, opening it if needed, from the template.
    fn on_template_apply(&mut self, idx: usize) -> Task<Message> {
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
        self.load_budgets_for_form()
    }

    /// New entries on today's sheet can start a timer instead of fixed hours.
    pub(crate) fn can_start_timer(&self) -> bool {
        self.entry_form
            .as_ref()
            .is_some_and(|f| f.editing_id.is_none())
            && self.current_date == self.now.date()
    }

    /// Whether the timer of `entry` can go on: today only, as for a new one. Harvest would add the
    /// hours of today to the day of the entry.
    pub(crate) fn can_restart_timer(&self, entry: &TimeEntry) -> bool {
        entry.can_be_changed() && entry.spent_date == self.now.date().iso()
    }
}

/// Message for picking a template from the "More" list: the same path as
/// pressing its chip.
pub(crate) fn template_choice_message(
    choice: easy_harvest_core::state::templates::TemplateChoice,
) -> Message {
    Message::Entry(Box::new(EntryMsg::TemplateApply(usize::from(choice))))
}
