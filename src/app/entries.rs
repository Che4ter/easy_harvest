use super::{
    CreateTimeEntry, EasyHarvest, Message, ProjectAssignment, RunningSince, Task, TimeEntry,
    UpdateTimeEntry,
};

// ── Entry form ──────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct EntryForm {
    /// None = create new; Some(id) = editing existing
    pub editing_id: Option<i64>,
    pub project_query: String,
    pub selected_project_idx: Option<usize>,
    /// stable (`project_id`, `task_id`) key that survives an assignments
    /// refresh — preferred over the index in Submit to avoid stale-index bugs.
    pub selected_project_key: Option<(i64, i64)>,
    pub hours_input: String,
    /// `(project_id, hours)` of the entry being edited, so the budget preview
    /// only counts the change in hours.
    pub original: Option<(i64, f64)>,
    pub notes_input: String,
    pub error: Option<String>,
    /// True while an API create/update request is in flight — disables the
    /// submit button to prevent double-submit.
    pub submitting: bool,
}

impl EntryForm {
    pub fn new() -> Self {
        Self {
            editing_id: None,
            project_query: String::new(),
            selected_project_idx: None,
            selected_project_key: None,
            hours_input: String::new(),
            original: None,
            notes_input: String::new(),
            error: None,
            submitting: false,
        }
    }

    pub fn for_entry(
        entry: &TimeEntry,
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
        Self {
            editing_id: Some(entry.id),
            project_query: found.map_or(display, |(_, o)| o.search_text.clone()),
            selected_project_idx: idx,
            selected_project_key: key,
            hours_input: crate::ui::format_hhmm(entry.hours),
            original: Some((entry.project.id, entry.hours)),
            notes_input: entry.notes.clone().unwrap_or_default(),
            error: None,
            submitting: false,
        }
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
pub enum EntryMsg {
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
    Created(Result<TimeEntry, String>),
    Updated(Result<TimeEntry, String>),
    DeleteRequest(i64),
    DeleteCancel,
    Delete(i64),
    Deleted(Result<i64, String>),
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
    pub(super) fn update_entries(&mut self, msg: EntryMsg) -> Task<Message> {
        match msg {
            EntryMsg::Loaded(r#gen, result) => self.on_entries_loaded(r#gen, result),

            EntryMsg::RunningLoaded(r#gen, result) => self.on_running_loaded(r#gen, result),
            EntryMsg::AssignmentsLoaded(r#gen, result) => self.on_assignments_loaded(r#gen, result),

            EntryMsg::SyncAssignments => {
                self.assignments_gen += 1;
                self.force_load_assignments_task()
            }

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
                    self.entry_form =
                        Some(EntryForm::for_entry(entry, &self.cached_project_options));
                }
                Task::none()
            }

            EntryMsg::CancelForm => {
                if self.impersonating.is_some() {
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

            EntryMsg::Created(result) => self.on_created(result),

            EntryMsg::Updated(result) => self.on_updated(result),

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

            EntryMsg::Deleted(result) => self.on_deleted(result),

            EntryMsg::TimerStart(id) => self.on_timer_start(id),

            EntryMsg::TimerStop(id) => self.on_timer_stop(id),

            EntryMsg::TimerStarted(result) => self.on_timer_started(result),

            EntryMsg::TimerStopped(result) => self.on_timer_stopped(result),

            EntryMsg::FillRemaining => self.on_fill_remaining(),

            EntryMsg::TemplateApply(idx) => self.on_template_apply(idx),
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
        self.loading = false;
        self.pending_delete = None;
        match result {
            Ok(entries) => self.entries = entries,
            Err(e) => {
                self.error_banner = Some(e);
                return Task::none();
            }
        }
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
        match result {
            Ok(assignments) => {
                self.assignments = assignments;
                self.recompute_project_options();
                self.recompute_task_list();
            }
            Err(e) => self.error_banner = Some(e),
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
            }
        }
        Task::none()
    }

    /// Applies the created entry to the budget bookings, and adds it to the day's list unless the user left that date.
    fn on_created(&mut self, result: Result<TimeEntry, String>) -> Task<Message> {
        // A create submitted as the lead can still be in flight when
        // impersonation starts; without this guard the response would
        // push the lead's own entry into the member's displayed list.
        if self.impersonating.is_some() {
            return Task::none();
        }
        match result {
            Ok(entry) => {
                self.apply_booking_to_budgets(None, Some(&entry));
                // Harvest stops any other timer when a new one starts.
                if entry.is_running {
                    for e in &mut self.entries {
                        e.is_running = false;
                    }
                }
                // the user may have navigated to another day
                // while the request was in flight.
                if entry.spent_date == self.current_date.iso() {
                    self.entries.push(entry);
                }
                self.entry_form = None;
            }
            Err(e) => {
                // clear submitting flag so the user can retry.
                if let Some(f) = &mut self.entry_form {
                    f.submitting = false;
                    f.error = Some(e);
                }
            }
        }
        Task::none()
    }

    /// Replaces the entry in the day's list and updates the budget bookings.
    fn on_updated(&mut self, result: Result<TimeEntry, String>) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        match result {
            Ok(updated) => {
                let old = self.entries.iter().find(|e| e.id == updated.id).cloned();
                self.apply_booking_to_budgets(old.as_ref(), Some(&updated));
                if let Some(slot) = self.entries.iter_mut().find(|e| e.id == updated.id) {
                    *slot = updated;
                }
                self.entry_form = None;
            }
            Err(e) => {
                // clear submitting flag so the user can retry.
                if let Some(f) = &mut self.entry_form {
                    f.submitting = false;
                    f.error = Some(e);
                }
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
        Task::perform(
            async move {
                client
                    .delete_time_entry(id)
                    .await
                    .map(|()| id)
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Entry(Box::new(EntryMsg::Deleted(result))),
        )
    }

    /// Removes the entry from the list and its hours from the budget bookings.
    fn on_deleted(&mut self, result: Result<i64, String>) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        match result {
            Ok(id) => {
                let old = self.entries.iter().find(|e| e.id == id).cloned();
                self.apply_booking_to_budgets(old.as_ref(), None);
                self.entries.retain(|e| e.id != id);
            }
            Err(e) => self.error_banner = Some(e),
        }
        Task::none()
    }

    /// Asks Harvest to restart the entry's timer.
    fn on_timer_start(&mut self, id: i64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        Task::perform(
            async move {
                client
                    .restart_timer(id)
                    .await
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Entry(Box::new(EntryMsg::TimerStarted(result))),
        )
    }

    /// Asks Harvest to stop the entry's timer.
    fn on_timer_stop(&mut self, id: i64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        Task::perform(
            async move { client.stop_timer(id).await.map_err(|e| super::report(&e)) },
            |result| Message::Entry(Box::new(EntryMsg::TimerStopped(result))),
        )
    }

    /// Stores the started entry as the only running one; ignores responses for another date.
    fn on_timer_started(&mut self, result: Result<TimeEntry, String>) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        match result {
            Ok(updated) => {
                // discard responses for entries that belong to a
                // different date — the user navigated away while the request
                // was in flight, so these entries are no longer displayed.
                let current = self.current_date.iso();
                if updated.spent_date != current {
                    return Task::none();
                }
                // Harvest allows only one running timer at a time;
                // clear is_running on all other entries so the UI stays
                // consistent with the server state.
                for e in &mut self.entries {
                    if e.id == updated.id {
                        *e = updated.clone();
                    } else {
                        e.is_running = false;
                    }
                }
            }
            Err(e) => self.error_banner = Some(e),
        }
        Task::none()
    }

    /// Stores the stopped entry; ignores responses for another date.
    fn on_timer_stopped(&mut self, result: Result<TimeEntry, String>) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        match result {
            Ok(updated) => {
                // discard stale responses for a different date.
                let current = self.current_date.iso();
                if updated.spent_date != current {
                    return Task::none();
                }
                if let Some(e) = self.entries.iter_mut().find(|e| e.id == updated.id) {
                    *e = updated;
                }
            }
            Err(e) => self.error_banner = Some(e),
        }
        Task::none()
    }

    /// Fills the hours input with the gap between the work-day timer and the booked hours.
    fn on_fill_remaining(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if self.entry_form.is_none() {
            return Task::none();
        }
        let booked: f64 = self.entries.iter().map(|e| e.hours).sum();
        // If editing an existing entry, exclude its hours from booked so
        // the fill amount is the true gap, not double-counting.
        let editing_hours = self
            .entry_form
            .as_ref()
            .and_then(|f| f.editing_id)
            .and_then(|id| self.entries.iter().find(|e| e.id == id))
            .map_or(0.0, |e| e.hours);
        // Target the work-day timer's clocked hours, not the expected
        // daily-hours setting — bookings should end up matching what
        // the timer actually recorded, whether that's under or over
        // the configured daily target.
        let remaining = self
            .work_day_store
            .get_or_default(self.current_date)
            .unbooked_hours(booked - editing_hours, self.now_stamp, &self.zone);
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

    /// Create or update the entry in the form. With `start_timer` the new
    /// entry is created without hours, so Harvest starts its timer.
    fn submit_entry(&mut self, start_timer: bool) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(form) = &self.entry_form else {
            return Task::none();
        };
        // The view disables the buttons while a request is in flight; this
        // also covers Enter in the notes field.
        if form.submitting {
            return Task::none();
        }
        if start_timer && !self.can_start_timer() {
            if let Some(f) = &mut self.entry_form {
                f.error = Some("A timer can only be started today".into());
            }
            return Task::none();
        }
        let hours = match entry_hours(&form.hours_input, start_timer) {
            Ok(h) => h,
            Err(msg) => {
                if let Some(f) = &mut self.entry_form {
                    f.error = Some(msg.into());
                }
                return Task::none();
            }
        };

        let options = self.cached_project_options.clone();
        // prefer the stable (project_id, task_id) key — it survives
        // an assignments refresh that would invalidate the stored index.
        let opt = match form.selected_project_key {
            Some((project_id, task_id)) => options
                .iter()
                .find(|o| o.project_id == project_id && o.task_id == task_id)
                .cloned(),
            None => form
                .selected_project_idx
                .and_then(|idx| options.get(idx).cloned())
                .or_else(|| {
                    options
                        .iter()
                        .find(|o| o.search_text.to_lowercase() == form.project_query.to_lowercase())
                        .cloned()
                }),
        };

        let Some(opt) = opt else {
            if let Some(f) = &mut self.entry_form {
                f.error = Some("Select a project and task".into());
            }
            return Task::none();
        };

        let notes = form.notes_input.trim().to_string();
        let notes_opt = if notes.is_empty() { None } else { Some(notes) };
        let editing_id = form.editing_id;
        let date = self.current_date.iso();
        let Some(client) = self.client.clone() else {
            return Task::none();
        };

        // mark the form as submitting before the async call so the
        // view can disable the submit button and prevent double-submit.
        if let Some(f) = &mut self.entry_form {
            f.submitting = true;
        }

        // Record usage in favorites
        self.favorites.record_use(opt.project_id, opt.task_id);
        if let Err(e) = super::stores::save_store(
            &mut self.favorites,
            &self.settings.data_dir,
            &mut self.error_banner,
        ) {
            self.error_banner = Some(format!("Failed to save favorites: {e}"));
        }
        self.recompute_project_options();

        if let Some(edit_id) = editing_id {
            let update = UpdateTimeEntry {
                project_id: Some(opt.project_id),
                task_id: Some(opt.task_id),
                spent_date: Some(date),
                hours,
                notes: notes_opt,
            };
            Self::update_entry_task(client, edit_id, update)
        } else {
            let create = CreateTimeEntry {
                project_id: opt.project_id,
                task_id: opt.task_id,
                spent_date: date,
                hours,
                notes: notes_opt,
            };
            Self::create_entry_task(client, create, start_timer)
        }
    }

    fn update_entry_task(
        client: easy_harvest_harvest::client::HarvestClient,
        edit_id: i64,
        update: UpdateTimeEntry,
    ) -> Task<Message> {
        Task::perform(
            async move {
                client
                    .update_time_entry(edit_id, &update)
                    .await
                    .map_err(|e| super::report(&e))
            },
            |result| Message::Entry(Box::new(EntryMsg::Updated(result))),
        )
    }

    fn create_entry_task(
        client: easy_harvest_harvest::client::HarvestClient,
        create: CreateTimeEntry,
        start_timer: bool,
    ) -> Task<Message> {
        Task::perform(
            async move {
                let created = client
                    .create_time_entry(&create)
                    .await
                    .map_err(|e| super::report(&e))?;
                // Typed hours: Harvest only starts a timer on a blank entry, so
                // continue from the typed time like its web timesheet does.
                if start_timer && !created.is_running {
                    client
                        .restart_timer(created.id)
                        .await
                        .map_err(|e| super::report(&e))
                } else {
                    Ok(created)
                }
            },
            |result| Message::Entry(Box::new(EntryMsg::Created(result))),
        )
    }
}

/// Message for picking a template from the "More" list: the same path as
/// pressing its chip.
pub(crate) fn template_choice_message(
    choice: easy_harvest_core::state::templates::TemplateChoice,
) -> Message {
    Message::Entry(Box::new(EntryMsg::TemplateApply(usize::from(choice))))
}
