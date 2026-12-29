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
use easy_harvest_core::models::ProjectAssignment;
use easy_harvest_core::stats::vacation_booked;
use easy_harvest_core::time::Date;
use easy_harvest_core::typed;

#[cfg(test)]
mod tests;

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
    /// The days the user was told are booked already; the next submit books them again.
    pub told_days: Vec<Date>,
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
            told_days: Vec::new(),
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

    /// Opens the form with the first vacation task preselected that can be booked.
    fn on_vacation_show_form(&mut self) -> Task<Message> {
        let mut form = VacationForm::new();
        let tasks = &self.settings.holiday_task_ids;
        let is_open = |id: &&i64| select_holiday_project_id(&self.assignments, **id).is_some();
        // Without any the first one stays, and booking says what is missing.
        let task = tasks.iter().find(is_open).or(tasks.first());
        form.selected_task_id = task.copied();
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
            f.told_days.clear();
        }
        Task::none()
    }

    fn on_vacation_to_changed(&mut self, v: String) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.to_input = v;
            f.error = None;
            f.told_days.clear();
        }
        Task::none()
    }

    fn on_vacation_day_type_full(&mut self) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.full_day = true;
            f.error = None;
            f.told_days.clear();
        }
        Task::none()
    }

    fn on_vacation_day_type_half(&mut self) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.full_day = false;
            f.error = None;
            f.told_days.clear();
        }
        Task::none()
    }

    fn on_vacation_task_selected(&mut self, task_id: i64) -> Task<Message> {
        if let Some(f) = &mut self.vacation.form {
            f.selected_task_id = Some(task_id);
            f.error = None;
            f.told_days.clear();
        }
        Task::none()
    }

    /// The vacation task the form books on. The chosen one may be none any more: then it is the only
    /// one that can be booked, and with several of them the user has to choose again.
    fn task_to_book(&self) -> Option<i64> {
        let tasks = &self.settings.holiday_task_ids;
        let chosen = self.vacation.form.as_ref()?.selected_task_id;
        if let Some(id) = chosen.filter(|id| tasks.contains(id)) {
            return Some(id);
        }
        let is_open = |id: &i64| select_holiday_project_id(&self.assignments, *id).is_some();
        let mut open = tasks.iter().copied().filter(is_open);
        match (open.next(), open.next()) {
            (Some(only), None) => Some(only),
            (Some(_), Some(_)) => None,
            // Booking says what is missing.
            (None, _) => tasks.first().copied(),
        }
    }

    /// Validates the dates and vacation task, then creates the vacation entries in Harvest.
    fn on_vacation_form_submit(&mut self) -> Task<Message> {
        let work_hours = self.work_hours(Person::Own);
        let first_work_day = self.first_work_day(Person::Own);
        let facts_notice = self.facts_notice_of(Person::Own);
        let task_to_book = self.task_to_book();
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
            form.selected_task_id = task_to_book;
            let Some(task_id) = task_to_book else {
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
        self.reload_open_day()
    }

    /// Asks for the day on the Day page again after vacation was booked or taken back.
    pub(super) fn reload_open_day(&mut self) -> Task<Message> {
        if self.page == Page::Day && self.impersonating.is_none() {
            self.reload_day()
        } else {
            Task::none()
        }
    }

    /// Asks for the list on the Vacation page again; another page loads it when it is next opened.
    pub(super) fn reload_open_vacation(&mut self) -> Task<Message> {
        if self.page == Page::Vacation && self.impersonating.is_none() {
            self.load_vacation(Wait::Quiet)
        } else {
            Task::none()
        }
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
        let is_unconfirmed = matches!(result, Err(SaveError::Unconfirmed(_)));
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
        if is_unconfirmed {
            Task::batch([look, self.reload_open_vacation()])
        } else {
            look
        }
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

/// The project to book the vacation task `task_id` on: the first one that is not billable, else the
/// first one, among those where the task can be booked ([`ProjectAssignment::open_task`]).
pub(super) fn select_holiday_project_id(
    assignments: &[ProjectAssignment],
    task_id: i64,
) -> Option<i64> {
    let open = |a: &ProjectAssignment| Some((a.project.id, a.open_task(task_id)?.billable));
    let mut projects = assignments.iter().filter_map(open);
    let first = projects.clone().next();
    let not_billable = projects.find(|(_, billable)| *billable == Some(false));
    not_billable.or(first).map(|(id, _)| id)
}
