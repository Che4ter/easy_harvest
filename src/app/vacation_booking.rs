//! Booking a vacation range in Harvest: one entry per day, all or none. The range is read before
//! and, after an error, again, so double days and days left behind are named.

use super::account::Wait;
use super::{
    Change, CreateTimeEntry, EasyHarvest, Message, Page, Person, Task, TimeEntry, VacationForm,
    VacationMsg,
};
use crate::app::Topic;
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::pensum::{ROUNDING_HOURS, WorkHours};
use easy_harvest_core::time::Date;
use easy_harvest_harvest::client::HarvestClient;
use std::collections::{BTreeMap, BTreeSet};

use super::leaving::Steps;

#[cfg(test)]
mod tests;

/// Why a vacation booking range was rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(super) enum VacationEntriesError {
    #[error("Dates must be in the year {vacation_year}.")]
    WrongYear { vacation_year: i32 },
    #[error("From date must be before or equal to To date.")]
    FromAfterTo,
    #[error("No workdays in selected range (weekends and holidays excluded).")]
    NoWorkdays,
    #[error("The selected range lies before your first work day ({}).", .first_work_day.swiss())]
    BeforeFirstWorkDay { first_work_day: Date },
}

/// What decides which days of a range are booked, and with how many hours.
pub(super) struct DayRule<'a> {
    pub(super) hours: &'a WorkHours,
    pub(super) first_work_day: Option<Date>,
    pub(super) full_day: bool,
}

impl<'a> DayRule<'a> {
    /// The rule for the signed-in user's own booking.
    pub(super) fn new(first_work_day: Option<Date>, hours: &'a WorkHours, full_day: bool) -> Self {
        Self {
            hours,
            first_work_day,
            full_day,
        }
    }
}

/// A day of a range that is booked.
#[derive(Debug, Clone, Copy)]
struct DayToBook {
    date: Date,
    hours: f64,
    /// The hours expected on it: the most vacation it can hold.
    target: f64,
}

/// The days of a range that are booked: those from the first work day on that expect work, so also
/// half holidays.
fn days_to_book(
    from: Date,
    to: Date,
    vacation_year: i32,
    rule: &DayRule<'_>,
) -> Result<Vec<DayToBook>, VacationEntriesError> {
    if from.year() != vacation_year || to.year() != vacation_year {
        return Err(VacationEntriesError::WrongYear { vacation_year });
    }
    if from > to {
        return Err(VacationEntriesError::FromAfterTo);
    }
    if let Some(first_work_day) = rule.first_work_day.filter(|&first| to < first) {
        return Err(VacationEntriesError::BeforeFirstWorkDay { first_work_day });
    }

    let holidays = swiss_public_holidays(from.year());
    let days: Vec<_> = std::iter::successors(Some(from), |d| d.add_days(1))
        .take_while(|&d| d <= to)
        .filter(|&d| rule.first_work_day.is_none_or(|first| d >= first))
        .map(|date| DayToBook {
            date,
            hours: rule.hours.vacation_hours(date, rule.full_day, &holidays),
            target: rule.hours.target(date, &holidays),
        })
        .filter(|day| day.target > 0.0)
        .collect();
    if days.is_empty() {
        return Err(VacationEntriesError::NoWorkdays);
    }
    Ok(days)
}

/// One entry for every day of the range that is booked.
pub(super) fn build_vacation_entries(
    from: Date,
    to: Date,
    vacation_year: i32,
    rule: &DayRule<'_>,
    project_id: i64,
    task_id: i64,
) -> Result<Vec<NewVacation>, VacationEntriesError> {
    let days = days_to_book(from, to, vacation_year, rule)?;
    Ok(days
        .into_iter()
        .map(|day| NewVacation {
            entry: CreateTimeEntry {
                project_id,
                task_id,
                spent_date: day.date.iso(),
                hours: Some(day.hours),
                notes: None,
            },
            limit: day.target,
        })
        .collect())
}

/// An entry to create.
#[derive(Debug)]
pub(super) struct NewVacation {
    pub(super) entry: CreateTimeEntry,
    /// The vacation its date can hold.
    pub(super) limit: f64,
}

/// What the form would book now.
#[derive(Debug)]
pub(crate) struct PlannedVacation {
    days: f64,
    hours: f64,
    entries: usize,
}

impl std::fmt::Display for PlannedVacation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let noun = if self.entries == 1 {
            "entry"
        } else {
            "entries"
        };
        write!(
            f,
            "Books {:.2} days ({:.2}h) in {} {noun}.",
            self.days, self.hours, self.entries
        )
    }
}

/// A range to book. The entries share one project and task and are sorted by date.
#[derive(Debug)]
pub(super) struct VacationBooking {
    pub(super) entries: Vec<NewVacation>,
    pub(super) user_id: i64,
    pub(super) holiday_task_ids: Vec<i64>,
    /// The days the user was told are booked already and wants again.
    pub(super) told_days: Vec<Date>,
}

/// Why a range was not booked. The form asks again only for days already booked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub(crate) enum VacationBookingError {
    #[error(
        "Vacation is already booked on {}. Press \"Book anyway\" to add it a second time.",
        swiss_list(.0)
    )]
    AlreadyBooked(Vec<Date>),
    #[error("The vacation was not booked: {0}")]
    NotBooked(String),
    /// Some days were booked and are removed again. A list read in between shows them.
    #[error("The vacation was not booked: {reason}")]
    TakenBack { reason: String, days: Vec<Date> },
    #[error(
        "The vacation was not booked completely: {}. Still booked: {}. Delete these days here or in Harvest, then try again.",
        super::without_full_stop(.reason),
        swiss_list(.days)
    )]
    Leftovers { reason: String, days: Vec<Date> },
    #[error(
        "The vacation was not booked completely: {}. These days may still be booked: {}. Check them in Harvest before you try again.",
        super::without_full_stop(.reason),
        swiss_list(.days)
    )]
    Unchecked { reason: String, days: Vec<Date> },
}

impl VacationBookingError {
    /// The text away from the form, where nobody can press "Book anyway".
    pub(super) fn banner_text(&self) -> String {
        match self {
            Self::AlreadyBooked(days) => format!(
                "The vacation was not booked: there is vacation on {} already.",
                swiss_list(days)
            ),
            _ => self.to_string(),
        }
    }

    /// The text for an account that is no longer in use: its bookings are not in the app any more.
    pub(super) fn text_for_left_account(&self) -> String {
        match self {
            Self::Leftovers { reason, days } => format!(
                "The vacation was not booked completely: {}. Still booked: {}. Delete these days in Harvest, then try again.",
                super::without_full_stop(reason),
                swiss_list(days)
            ),
            _ => self.banner_text(),
        }
    }
}

fn swiss_list(days: &[Date]) -> String {
    let days: Vec<String> = days.iter().map(|d| d.swiss()).collect();
    days.join(", ")
}

impl VacationBooking {
    /// The first and last date as Harvest writes them; `None` for an empty range.
    fn range(&self) -> Option<(&str, &str)> {
        Some((
            &self.entries.first()?.entry.spent_date,
            &self.entries.last()?.entry.spent_date,
        ))
    }

    /// Days that would hold more vacation than one full day together with the `existing` entries.
    fn double_days(&self, existing: &[TimeEntry]) -> Vec<Date> {
        let mut booked: BTreeMap<&str, f64> = BTreeMap::new();
        for e in existing {
            if self.holiday_task_ids.contains(&e.task.id) {
                *booked.entry(&e.spent_date).or_default() += e.hours;
            }
        }
        self.entries
            .iter()
            .filter(|new| {
                let booked = booked.get(new.entry.spent_date.as_str());
                booked.is_some_and(|hours| {
                    hours + new.entry.hours.unwrap_or(0.0) > new.limit + ROUNDING_HOURS
                })
            })
            .filter_map(|new| Date::parse_iso(&new.entry.spent_date))
            .collect()
    }

    /// The dates of the entries this booking added and did not remove again: the ones in `now`
    /// that `before` does not hold.
    fn left_behind(&self, before: &BTreeSet<i64>, now: &[TimeEntry]) -> Vec<Date> {
        let own = |e: &&TimeEntry| {
            !before.contains(&e.id)
                && self.entries.first().is_some_and(|n| {
                    n.entry.project_id == e.project.id && n.entry.task_id == e.task.id
                })
        };
        let days: BTreeSet<Date> = now
            .iter()
            .filter(own)
            .filter_map(|e| Date::parse_iso(&e.spent_date))
            .collect();
        days.into_iter().collect()
    }
}

/// Books every entry. When one fails, the ones already created are deleted and the range is read
/// again; the error names the days that are left. Every day that is booked or deleted is a step of
/// `steps`.
pub(super) async fn book_all_or_undo(
    client: &HarvestClient,
    booking: &VacationBooking,
    steps: &Steps,
) -> Result<Vec<TimeEntry>, VacationBookingError> {
    let Some((from, to)) = booking.range() else {
        return Ok(Vec::new());
    };
    let before = client
        .list_all_time_entries(booking.user_id, from, to)
        .await
        .map_err(|e| VacationBookingError::NotBooked(super::report(&e)))?;
    let double = booking.double_days(&before);
    // All of them are named again, also those the user was told: the form keeps the last list only.
    if double.iter().any(|day| !booking.told_days.contains(day)) {
        return Err(VacationBookingError::AlreadyBooked(double));
    }

    let mut created: Vec<TimeEntry> = Vec::new();
    for NewVacation { entry, .. } in &booking.entries {
        let e = match client.create_time_entry(entry).await {
            Ok(done) => {
                created.push(done);
                steps.step();
                continue;
            }
            Err(e) => e,
        };
        let mut maybe_left = Vec::new();
        for done in &created {
            match client.delete_time_entry(done.id).await {
                Ok(()) => steps.step(),
                Err(e) => {
                    tracing::warn!(error = %super::full_text(&e), "could not undo a vacation day");
                    maybe_left.extend(Date::parse_iso(&done.spent_date));
                }
            }
        }
        if e.outcome_unknown() {
            maybe_left.extend(Date::parse_iso(&entry.spent_date));
        }
        let reason = super::report(&e);
        if created.is_empty() && maybe_left.is_empty() {
            return Err(VacationBookingError::NotBooked(reason));
        }
        let tried = booking.entries.iter().take(created.len() + 1);
        let tried = tried.filter_map(|new| Date::parse_iso(&new.entry.spent_date));
        let days: Vec<Date> = tried.collect();
        if maybe_left.is_empty() {
            return Err(VacationBookingError::TakenBack { reason, days });
        }
        let before = before.iter().map(|e| e.id).collect();
        return Err(
            match client
                .list_all_time_entries(booking.user_id, from, to)
                .await
            {
                Ok(now) => {
                    let left = booking.left_behind(&before, &now);
                    if left.is_empty() {
                        VacationBookingError::TakenBack { reason, days }
                    } else {
                        VacationBookingError::Leftovers { reason, days: left }
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %super::full_text(&e), "could not read the vacation range again");
                    VacationBookingError::Unchecked {
                        reason,
                        days: maybe_left,
                    }
                }
            },
        );
    }
    Ok(created)
}

impl EasyHarvest {
    /// What submitting the form would book; `None` while its range books nothing.
    pub(crate) fn planned_vacation(&self) -> Option<PlannedVacation> {
        let form = self.vacation.form.as_ref()?;
        let (from, to) = form.range()?;
        let hours = self.work_hours(Person::Own)?;
        let rule = DayRule::new(self.first_work_day(Person::Own), &hours, form.full_day);
        let days = days_to_book(from, to, self.vacation.year, &rule).ok()?;
        Some(PlannedVacation {
            days: days.iter().map(|day| hours.days(day.hours, day.date)).sum(),
            hours: days.iter().map(|day| day.hours).sum(),
            entries: days.len(),
        })
    }

    /// The labels of the "Full day" and "Half day" buttons: with hours only for a single date
    /// that is booked, because the days of a range can differ, and while the pensum is known.
    pub(crate) fn day_type_labels(&self) -> (String, String) {
        let range = self.vacation.form.as_ref().and_then(VacationForm::range);
        let hours = self.work_hours(Person::Own);
        let label = |name: &str, full_day| {
            let booked = range.filter(|(from, to)| from == to).and_then(|(day, _)| {
                let rule =
                    DayRule::new(self.first_work_day(Person::Own), hours.as_ref()?, full_day);
                days_to_book(day, day, self.vacation.year, &rule).ok()
            });
            match booked.as_deref() {
                Some([day]) => format!("{name}  ({:.2}h)", day.hours),
                _ => name.to_owned(),
            }
        };
        (label("Full day", true), label("Half day", false))
    }

    /// Sends the entries of the form. One booking runs at a time, whatever form is open.
    pub(super) fn start_vacation_booking(&mut self, entries: Vec<NewVacation>) -> Task<Message> {
        let busy = self.vacation.booking;
        let installs = self.is_installing();
        let request = self.own_requests(self.harvest_user_id);
        let Some(form) = &mut self.vacation.form else {
            return Task::none();
        };
        if busy {
            form.error = Some("Another vacation booking is still running. Please wait.".into());
            return Task::none();
        }
        if installs {
            form.error = Some(super::leaving::UPDATE_RUNS.to_owned());
            return Task::none();
        }
        let (client, user_id) = match request {
            Ok(request) => request,
            Err(profile_first) => {
                form.error = Some("Harvest is not connected yet. Try again in a moment.".into());
                return profile_first;
            }
        };
        form.submitting = true;
        form.error = None;
        if let Some(last) = form.failure.take() {
            self.notices.remove(last);
        }
        let booking = VacationBooking {
            entries,
            user_id,
            holiday_task_ids: self.settings.holiday_task_ids.clone(),
            told_days: std::mem::take(&mut form.told_days),
        };
        self.vacation.booking = true;
        let steps = self.leaving.steps.clone();
        let answer = self.answer_for_account(Task::perform(
            async move { book_all_or_undo(&client, &booking, &steps).await },
            |result| Message::Vacation(VacationMsg::EntriesCreated(result)),
        ));
        self.before_leaving(Change::Vacation, answer)
    }

    /// Shows a failed booking in the form that sent it, and in the banner when that form is not on
    /// screen. The list is loaded
    /// again when days may have stayed.
    pub(super) fn on_vacation_booking_failed(
        &mut self,
        error: &VacationBookingError,
    ) -> Task<Message> {
        let topic = Topic::VacationBooking(self.notices.next_number());
        self.leaving.note_failure(topic, error.banner_text());
        let own_form = self.vacation.form.as_mut().filter(|f| f.submitting);
        let is_in_form = own_form.is_some();
        if let Some(form) = own_form {
            form.submitting = false;
            // Days that stayed in Harvest are still there after the next try.
            let is_over = matches!(
                error,
                VacationBookingError::NotBooked(_)
                    | VacationBookingError::TakenBack { .. }
                    | VacationBookingError::AlreadyBooked(_)
            );
            form.failure = is_over.then_some(topic);
            form.error = Some(error.to_string());
            form.told_days = match error {
                VacationBookingError::AlreadyBooked(days) => days.clone(),
                _ => Vec::new(),
            };
        }
        if !is_in_form || self.page != Page::Vacation {
            self.notices.add(topic, error.banner_text());
        }
        match error {
            VacationBookingError::Leftovers { days, .. }
            | VacationBookingError::Unchecked { days, .. } => {
                if let Some(&day) = days.first() {
                    self.follow_own_booking(day);
                }
                if self.impersonating.is_some() {
                    return Task::none();
                }
                let day = self.reload_open_day();
                Task::batch([self.load_vacation(Wait::Quiet), day])
            }
            VacationBookingError::TakenBack { days, .. } => {
                let this_year = self.now.date().year();
                if days.iter().any(|day| day.year() < this_year) {
                    self.read_past_years_again(Person::Own);
                }
                let day = self.reload_open_day();
                Task::batch([self.reload_open_vacation(), day])
            }
            VacationBookingError::AlreadyBooked(_) | VacationBookingError::NotBooked(_) => {
                Task::none()
            }
        }
    }
}
