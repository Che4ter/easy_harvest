use super::vacation_booking::{DayRule, VacationBookingError, build_vacation_entries};
use super::{
    EasyHarvest, ListEntry, Message, Page, Person, SaveError, Task, TimeEntry,
    VACATION_TASK_SEARCH_ID,
};
use easy_harvest_core::time::Date;

// ── Vacation form ────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) struct VacationForm {
    pub from_input: String,
    pub to_input: String,
    /// true = full day, false = half day
    pub full_day: bool,
    /// Which vacation task to book against (relevant when multiple are configured).
    pub selected_task_id: Option<i64>,
    pub error: Option<String>,
    pub submitting: bool,
    /// The user saw which days are booked already; the next submit books them again.
    pub allow_double: bool,
}

impl VacationForm {
    pub(crate) fn new() -> Self {
        Self {
            from_input: String::new(),
            to_input: String::new(),
            full_day: true,
            selected_task_id: None,
            error: None,
            submitting: false,
            allow_double: false,
        }
    }

    /// The first day of the range, if it is a date.
    pub(crate) fn first_day(&self) -> Option<Date> {
        parse_day(&self.from_input)
    }

    /// The range, if both ends are dates; an empty "To" is a single day.
    pub(super) fn range(&self) -> Option<(Date, Date)> {
        let from = self.first_day()?;
        let to = if self.to_input.trim().is_empty() {
            from
        } else {
            parse_day(&self.to_input)?
        };
        Some((from, to))
    }
}

/// A day typed as `DD.MM.YYYY` or `YYYY-MM-DD`.
fn parse_day(text: &str) -> Option<Date> {
    Date::parse_swiss(text.trim()).or_else(|| Date::parse_iso(text.trim()))
}

impl Default for VacationForm {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct VacationSummary {
    pub used_days: f64,
    /// The hours of the used days as they are booked.
    pub used_hours: f64,
    pub booked_days: f64,
    /// The hours of the planned days as they are booked.
    pub booked_hours: f64,
    pub days_remaining: f64,
    pub total_days: f64,
    pub carryover_days: f64,
    pub extra_days: f64,
}

#[derive(Debug, Clone)]
pub(crate) struct VacationPageState {
    pub entries: Vec<TimeEntry>,
    /// Whether `entries` are the last answer; without entries the page says which it is.
    pub is_loaded: bool,
    pub year: i32,
    pub form: Option<VacationForm>,
    pub summary: Option<VacationSummary>,
    /// Something was booked since the entries were loaded.
    pub stale: bool,
    /// A booking request is running, whether or not its form is still open.
    pub booking: bool,
}

impl VacationPageState {
    pub(crate) fn new(year: i32) -> Self {
        Self {
            entries: Vec::new(),
            is_loaded: false,
            year,
            form: None,
            summary: None,
            stale: false,
            booking: false,
        }
    }
}

impl Default for VacationPageState {
    fn default() -> Self {
        Self::new(0)
    }
}

// ── Vacation messages ────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum VacationMsg {
    Refresh,
    YearPrev,
    YearNext,
    EntriesLoaded(u64, Result<Vec<TimeEntry>, String>),
    /// Go to the settings, where the vacation task is chosen.
    ChooseTask,
    ShowForm,
    HideForm,
    FromChanged(String),
    ToChanged(String),
    DayTypeFull,
    DayTypeHalf,
    TaskSelected(i64),
    FormSubmit,
    EntriesCreated(Result<Vec<TimeEntry>, VacationBookingError>),
    DeleteEntry(i64),
    /// The entry with this id was deleted, or why it was not.
    EntryDeleted(i64, Result<(), SaveError>),
}

impl EasyHarvest {
    pub(super) fn update_vacation(&mut self, msg: VacationMsg) -> Task<Message> {
        match msg {
            VacationMsg::YearPrev => self.step_vacation_year(-1),

            VacationMsg::YearNext => self.step_vacation_year(1),

            VacationMsg::Refresh => self.on_vacation_refresh(),

            VacationMsg::EntriesLoaded(r#gen, result) => {
                self.on_vacation_entries_loaded(r#gen, result)
            }

            VacationMsg::ChooseTask => self.open_settings_at(VACATION_TASK_SEARCH_ID),

            VacationMsg::ShowForm => self.on_vacation_show_form(),

            VacationMsg::HideForm => self.on_vacation_hide_form(),

            VacationMsg::FromChanged(v) => self.on_vacation_from_changed(v),

            VacationMsg::ToChanged(v) => self.on_vacation_to_changed(v),

            VacationMsg::DayTypeFull => self.on_vacation_day_type_full(),

            VacationMsg::DayTypeHalf => self.on_vacation_day_type_half(),

            VacationMsg::TaskSelected(task_id) => self.on_vacation_task_selected(task_id),

            VacationMsg::FormSubmit => self.on_vacation_form_submit(),

            VacationMsg::EntriesCreated(result) => self.on_vacation_entries_created(result),

            VacationMsg::DeleteEntry(id) => self.on_vacation_delete_entry(id),

            VacationMsg::EntryDeleted(id, result) => self.on_vacation_entry_deleted(id, result),
        }
    }

    /// Shows `year`, with nothing of the year before. The caller loads its entries.
    pub(super) fn show_vacation_year(&mut self, year: i32) {
        self.vacation.year = year;
        self.vacation.entries.clear();
        self.vacation.entries.shrink_to_fit();
        self.vacation.summary = None;
        self.vacation.form = None;
        self.vacation_gen += 1;
    }

    /// Moves the page by `years` and loads the entries of that year.
    fn step_vacation_year(&mut self, years: i32) -> Task<Message> {
        self.show_vacation_year(self.vacation.year + years);
        self.pensum.close_lists();
        if self.client.is_some() {
            self.loading = true;
            self.load_vacation_task()
        } else {
            Task::none()
        }
    }

    /// Clears the vacation entries and reloads them.
    fn on_vacation_refresh(&mut self) -> Task<Message> {
        self.vacation.entries.clear();
        self.vacation.entries.shrink_to_fit();
        self.vacation.summary = None;
        if self.client.is_some() {
            self.loading = true;
            self.vacation_gen += 1;
            self.load_vacation_task()
        } else {
            Task::none()
        }
    }

    fn on_vacation_entries_loaded(
        &mut self,
        r#gen: u64,
        result: Result<Vec<TimeEntry>, String>,
    ) -> Task<Message> {
        if r#gen != self.vacation_gen {
            return Task::none();
        }
        self.end_loading(&Page::Vacation);
        self.vacation.is_loaded = result.is_ok();
        self.note_outcome("Could not load the vacation", &result);
        match result {
            Ok(entries) => {
                self.vacation.entries = entries;
                self.recompute_vacation_summary();
            }
            Err(_) => self.vacation.stale = true,
        }
        Task::none()
    }

    /// Opens the form with the first vacation task preselected.
    fn on_vacation_show_form(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let mut form = VacationForm::new();
        form.selected_task_id = self.settings.holiday_task_ids.first().copied();
        self.vacation.form = Some(form);
        Task::none()
    }

    fn on_vacation_hide_form(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        // A running booking goes on; its form stays to show the result.
        if self.vacation.form.as_ref().is_some_and(|f| f.submitting) {
            return Task::none();
        }
        self.vacation.form = None;
        Task::none()
    }

    fn on_vacation_from_changed(&mut self, v: String) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.vacation.form {
            f.from_input = v;
            f.error = None;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_to_changed(&mut self, v: String) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.vacation.form {
            f.to_input = v;
            f.error = None;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_day_type_full(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.vacation.form {
            f.full_day = true;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_day_type_half(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.vacation.form {
            f.full_day = false;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_task_selected(&mut self, task_id: i64) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        if let Some(f) = &mut self.vacation.form {
            f.selected_task_id = Some(task_id);
            f.error = None;
            f.allow_double = false;
        }
        Task::none()
    }

    /// Validates the dates and vacation task, then creates the vacation entries in Harvest.
    fn on_vacation_form_submit(&mut self) -> Task<Message> {
        if self.impersonating.is_some() {
            return Task::none();
        }
        let work_hours = self.work_hours(Person::Own);
        let history_notice = self.history_notice();
        let Some(form) = &mut self.vacation.form else {
            return Task::none();
        };
        if form.submitting {
            return Task::none();
        }
        if let Some(notice) = history_notice {
            form.error = Some(notice.to_owned());
            return Task::none();
        }
        if let Some((from, to)) = form.range() {
            let rule = DayRule::new(&self.settings, &work_hours, form.full_day);
            // find project_id + task_id from assignments
            let Some(task_id) = form.selected_task_id else {
                form.error = Some("Please select a vacation task.".into());
                return Task::none();
            };
            // when a vacation task is assigned to more than one
            // project, prefer the non-billable one via the extracted
            // helper so the selection logic is unit-testable.
            let project_id = select_holiday_project_id(&self.assignments, task_id);
            let Some(project_id) = project_id else {
                form.error = Some(
                    "Could not find project for vacation task. Try syncing assignments.".into(),
                );
                return Task::none();
            };
            let year = self.vacation.year;
            match build_vacation_entries(from, to, year, &rule, project_id, task_id) {
                Ok(entries_to_create) => self.start_vacation_booking(entries_to_create),
                Err(e) => {
                    form.error = Some(e.to_string());
                    Task::none()
                }
            }
        } else {
            if let Some(f) = &mut self.vacation.form {
                f.error = Some(
                    "Enter valid dates in DD.MM.YYYY format. From must be \u{2264} To.".into(),
                );
            }
            Task::none()
        }
    }

    /// Adds the created entries that belong to the shown year, skipping ones already listed.
    fn on_vacation_entries_created(
        &mut self,
        result: Result<Vec<TimeEntry>, VacationBookingError>,
    ) -> Task<Message> {
        self.vacation.booking = false;
        self.mark_booked_pages_stale();
        // They are all in one year.
        let booked = result.as_ref().map(|new| new.first());
        let booked = booked.ok().flatten();
        let booked = booked.and_then(|e| Date::parse_iso(&e.spent_date));
        match result {
            Ok(_) if self.impersonating.is_some() => {}
            Ok(new_entries) => {
                // Another form may be open by now.
                self.vacation.form.take_if(|f| f.submitting);
                // Only apply entries that match the currently displayed year;
                // discard stale results that arrived after a year navigation.
                // Also drop any entry whose id we already have: if a
                // year-navigation reload completed while this submission
                // was still in flight, `self.vacation.entries` may already
                // contain these same server-created entries, and applying
                // them again would duplicate them in the UI.
                let current_year = self.vacation.year;
                let year_prefix = format!("{current_year}-");
                let existing_ids: std::collections::HashSet<i64> =
                    self.vacation.entries.iter().map(|e| e.id).collect();
                let matching: Vec<_> = new_entries
                    .into_iter()
                    .filter(|e| {
                        e.spent_date.starts_with(&year_prefix) && !existing_ids.contains(&e.id)
                    })
                    .collect();
                if !matching.is_empty() {
                    self.vacation.entries.extend(matching);
                    self.vacation
                        .entries
                        .sort_by(|a, b| a.spent_date.cmp(&b.spent_date));
                    self.recompute_vacation_summary();
                }
            }
            Err(e) => return self.on_vacation_booking_failed(&e),
        }
        booked.map_or_else(Task::none, |date| self.follow_own_booking(date))
    }

    /// Sends the delete request to Harvest.
    fn on_vacation_delete_entry(&mut self, id: i64) -> Task<Message> {
        self.close_delete_question(Person::Own, ListEntry::Booking(id));
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        let entry = self.vacation.entries.iter().find(|e| e.id == id);
        let Some(date) = entry.and_then(|e| Date::parse_iso(&e.spent_date)) else {
            return Task::none();
        };
        if !self.booking.start_deletion(id, date) {
            return Task::none();
        }
        self.answer_for_account(Task::perform(
            async move { client.delete_time_entry(id).await.map_err(Into::into) },
            move |result| Message::Vacation(VacationMsg::EntryDeleted(id, result)),
        ))
    }

    /// Removes the entry and recomputes the vacation summary.
    fn on_vacation_entry_deleted(
        &mut self,
        id: i64,
        result: Result<(), SaveError>,
    ) -> Task<Message> {
        let date = self.booking.end_deletion(id, &result);
        let what = "A booking was not deleted";
        if self.take_own_answer(what, result).is_some() {
            self.close_delete_question(Person::Own, ListEntry::Booking(id));
            self.vacation.entries.retain(|e| e.id != id);
            self.recompute_vacation_summary();
        }
        date.map_or_else(Task::none, |date| self.follow_own_booking(date))
    }

    /// Counts the year's vacation of the shown person; none while their pensum is not known.
    pub(super) fn recompute_vacation_summary(&mut self) {
        let Some(inputs) = self.year_inputs(self.shown_person(), self.vacation.year) else {
            self.vacation.summary = None;
            return;
        };
        let today = self.now.date();

        // Days and hours of what is used and of what is planned.
        let mut used = (0.0_f64, 0.0_f64);
        let mut booked = (0.0_f64, 0.0_f64);
        let entries = self.vacation.entries.iter();
        for entry in entries.filter(|e| inputs.holiday_task_ids.contains(&e.task.id)) {
            let Some(date) = Date::parse_iso(&entry.spent_date) else {
                continue;
            };
            let sum = if date <= today {
                &mut used
            } else {
                &mut booked
            };
            sum.0 += inputs.hours.days(entry.hours, date);
            sum.1 += entry.hours;
        }
        let ((used_days, used_hours), (booked_days, booked_hours)) = (used, booked);

        let total_days = inputs.total_holiday_days();
        let days_remaining = total_days - used_days - booked_days;
        self.vacation.summary = Some(VacationSummary {
            used_days,
            used_hours,
            booked_days,
            booked_hours,
            days_remaining,
            total_days,
            carryover_days: inputs.carried.vacation_days,
            extra_days: inputs.extra_days,
        });
    }
}

// ── Pure helpers (extracted for unit-testability) ────────────────────────────

/// Given `assignments`, return the project id for `task_id` that
/// prefers a non-billable task assignment.  Falls back to the first matching
/// project when all are billable (preserving original first-match semantics).
///
/// NOTE: `max_by_key` was intentionally avoided because it returns the *last*
/// element among equal-scoring candidates, which would silently change the
/// project when all are billable.
pub(super) fn select_holiday_project_id(
    assignments: &[easy_harvest_core::models::ProjectAssignment],
    task_id: i64,
) -> Option<i64> {
    let candidates: Vec<_> = assignments
        .iter()
        .filter(|a| a.task_assignments.iter().any(|t| t.task.id == task_id))
        .collect();
    candidates
        .iter()
        .find(|a| {
            a.task_assignments
                .iter()
                .any(|t| t.task.id == task_id && !t.billable.unwrap_or(true))
        })
        .or_else(|| candidates.first())
        .map(|a| a.project.id)
}
