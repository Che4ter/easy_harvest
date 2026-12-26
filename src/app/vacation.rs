use super::account::Wait;
use super::entry_save::QuickChange;
use super::pensum::FactsSaveError;
use super::vacation_booking::{DayRule, VacationBookingError, build_vacation_entries};
use super::{
    AccountRequest, EasyHarvest, ListEntry, Load, Message, Page, Person, SaveError, Task,
    TimeEntry, VACATION_TASK_SEARCH_ID,
};
use crate::app::Topic;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::carryover::YearFacts;
use easy_harvest_core::stats::vacation_booked;
use easy_harvest_core::time::Date;
use easy_harvest_core::typed;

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
    /// The line in the banner about the last try, when it failed.
    pub(super) failure: Option<Topic>,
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
            failure: None,
        }
    }

    /// The first day of the range, if it is a date.
    pub(crate) fn first_day(&self) -> Option<Date> {
        typed::day_or_iso(&self.from_input).ok()
    }

    /// The range, if both ends are dates; an empty "To" is a single day.
    pub(super) fn range(&self) -> Option<(Date, Date)> {
        let from = self.first_day()?;
        let to = if self.to_input.trim().is_empty() {
            from
        } else {
            typed::day_or_iso(&self.to_input).ok()?
        };
        Some((from, to))
    }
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
            stale: false,
            booking: false,
        }
    }

    /// The entries of the year; `None` while they were never loaded. After a failure they are those
    /// of the last answer. New ones alone would look like the whole year.
    fn listed(&self) -> Option<&Vec<TimeEntry>> {
        (self.is_loaded || !self.entries.is_empty()).then_some(&self.entries)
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
    EntriesLoaded(Result<Vec<TimeEntry>, String>),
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

            VacationMsg::Refresh => {
                self.read_past_years_again(self.shown_person());
                self.on_vacation_refresh()
            }

            VacationMsg::EntriesLoaded(result) => self.on_vacation_entries_loaded(result),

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

    /// Forgets the entries of the Vacation page; the year stays.
    pub(super) fn empty_vacation(&mut self) {
        self.vacation.entries.clear();
        self.vacation.entries.shrink_to_fit();
        self.vacation.is_loaded = false;
    }

    /// Shows `year`, with nothing of the year before. The caller loads its entries.
    pub(super) fn show_vacation_year(&mut self, year: i32) {
        self.vacation.year = year;
        self.empty_vacation();
        self.vacation.form = None;
        self.account_requests.reads.stop(AccountRequest::Vacation);
    }

    /// Moves the page by `years` and loads the entries of that year.
    fn step_vacation_year(&mut self, years: i32) -> Task<Message> {
        self.show_vacation_year(self.vacation.year + years);
        self.pensum.close_lists();
        self.load_vacation(Wait::Shown)
    }

    /// Clears the vacation entries and reloads them.
    fn on_vacation_refresh(&mut self) -> Task<Message> {
        self.empty_vacation();
        self.load_vacation(Wait::Shown)
    }

    fn on_vacation_entries_loaded(
        &mut self,
        result: Result<Vec<TimeEntry>, String>,
    ) -> Task<Message> {
        self.vacation.is_loaded = result.is_ok();
        self.note_outcome(Topic::Vacation, "Could not load the vacation", &result);
        match result {
            Ok(entries) => self.vacation.entries = entries,
            Err(_) => self.vacation.stale = true,
        }
        Task::none()
    }

    /// Opens the form with the first vacation task preselected.
    fn on_vacation_show_form(&mut self) -> Task<Message> {
        let mut form = VacationForm::new();
        form.selected_task_id = self.settings.holiday_task_ids.first().copied();
        self.vacation.form = Some(form);
        Task::none()
    }

    fn on_vacation_hide_form(&mut self) -> Task<Message> {
        // A running booking goes on; its form stays to show the result.
        if self.vacation.form.as_ref().is_some_and(|f| f.submitting) {
            return Task::none();
        }
        self.vacation.form = None;
        Task::none()
    }

    fn on_vacation_from_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.from_input = v;
            f.error = None;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_to_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.to_input = v;
            f.error = None;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_day_type_full(&mut self) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.full_day = true;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_day_type_half(&mut self) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.full_day = false;
            f.allow_double = false;
        }
        Task::none()
    }

    fn on_vacation_task_selected(&mut self, task_id: i64) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.selected_task_id = Some(task_id);
            f.error = None;
            f.allow_double = false;
        }
        Task::none()
    }

    /// Validates the dates and vacation task, then creates the vacation entries in Harvest.
    fn on_vacation_form_submit(&mut self) -> Task<Message> {
        let work_hours = self.work_hours(Person::Own);
        let first_work_day = self.first_work_day(Person::Own);
        let facts_notice = self.facts_notice_of(Person::Own);
        let Some(form) = &mut self.vacation.form else {
            return Task::none();
        };
        if form.submitting {
            return Task::none();
        }
        if let Some(notice) = facts_notice {
            form.error = Some(notice.to_owned());
            return Task::none();
        }
        let Some(work_hours) = work_hours else {
            form.error = Some(FactsSaveError::NobodyKnown.to_string());
            return Task::none();
        };
        if let Some((from, to)) = form.range() {
            let rule = DayRule::new(first_work_day, &work_hours, form.full_day);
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
                if self.vacation.listed().is_some() && !matching.is_empty() {
                    self.vacation.entries.extend(matching);
                    self.vacation
                        .entries
                        .sort_by(|a, b| a.spent_date.cmp(&b.spent_date));
                }
            }
            Err(e) => return self.on_vacation_booking_failed(&e),
        }
        if let Some(date) = booked {
            self.follow_own_booking(date);
        }
        Task::none()
    }

    /// Sends the delete request to Harvest.
    fn on_vacation_delete_entry(&mut self, id: i64) -> Task<Message> {
        self.close_delete_question(Person::Own, ListEntry::Booking(id));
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

    /// Removes the entry.
    fn on_vacation_entry_deleted(
        &mut self,
        id: i64,
        result: Result<(), SaveError>,
    ) -> Task<Message> {
        let date = self.booking.end_deletion(id, &result);
        let look = self.look_at_unconfirmed(&result);
        let what = QuickChange::Deletion;
        if self
            .take_own_answer(Topic::BookingDeletion(id), what, result)
            .is_some()
        {
            self.close_delete_question(Person::Own, ListEntry::Booking(id));
            self.vacation.entries.retain(|e| e.id != id);
        }
        if let Some(date) = date {
            self.follow_own_booking(date);
        }
        look
    }

    /// The year's vacation of the shown person.
    pub(crate) fn vacation_summary(&self) -> Load<VacationSummary> {
        let state = &self.vacation;
        let entries = Load::of(state.listed(), self.is_loading(&Page::Vacation));
        let today = self.now.date();
        entries.and_then(|entries| {
            self.year_of(self.shown_person(), state.year)
                .map(|facts| summary_of(entries, &facts, today))
        })
    }
}

/// Counts the vacation among `entries`, which are those of the year of `facts`.
fn summary_of(entries: &[TimeEntry], facts: &YearFacts, today: Date) -> VacationSummary {
    let booked = BookedHours::of(entries);
    let between =
        |from, to| vacation_booked(&booked, from, to, &facts.vacation_tasks, &facts.hours);
    let (used, planned) = match (Date::year_bounds(facts.year), today.add_days(1)) {
        (Some((first, last)), Some(tomorrow)) => (
            between(first, last.min(today)),
            between(first.max(tomorrow), last),
        ),
        // No date lies in an impossible year.
        _ => Default::default(),
    };
    VacationSummary {
        used_days: used.days,
        used_hours: used.hours,
        booked_days: planned.days,
        booked_hours: planned.hours,
        days_remaining: facts.entitlement - used.days - planned.days,
        total_days: facts.entitlement,
        carryover_days: facts.start.vacation_days,
        extra_days: facts.extra_days,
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
