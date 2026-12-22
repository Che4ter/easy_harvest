//! Booking a vacation range in Harvest: one entry per day, all or none. The range is read before
//! and, after an error, again, so double days and days left behind are named.

use super::{
    CreateTimeEntry, EasyHarvest, Message, Person, Task, TimeEntry, VacationForm, VacationMsg,
};
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::time::Date;
use easy_harvest_harvest::client::HarvestClient;
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// Harvest keeps two decimals, so two booked halves can exceed the full day by this much.
const ROUNDING_HOURS: f64 = 0.02;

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
    pub(super) fn new(settings: &Settings, hours: &'a WorkHours, full_day: bool) -> Self {
        Self {
            hours,
            first_work_day: settings.first_work_day,
            full_day,
        }
    }
}

/// The days of a range that are booked, each with its hours: those from the first work day on
/// that expect work, so also half holidays.
fn days_to_book(
    from: Date,
    to: Date,
    vacation_year: i32,
    rule: &DayRule<'_>,
) -> Result<Vec<(Date, f64)>, VacationEntriesError> {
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
        .filter(|&d| rule.hours.target(d, &holidays) > 0.0)
        .map(|d| (d, rule.hours.vacation_hours(d, rule.full_day, &holidays)))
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
) -> Result<Vec<CreateTimeEntry>, VacationEntriesError> {
    let days = days_to_book(from, to, vacation_year, rule)?;
    Ok(days
        .into_iter()
        .map(|(date, hours)| CreateTimeEntry {
            project_id,
            task_id,
            spent_date: date.iso(),
            hours: Some(hours),
            notes: None,
        })
        .collect())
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
    pub(super) entries: Vec<CreateTimeEntry>,
    pub(super) user_id: i64,
    pub(super) holiday_task_ids: Vec<i64>,
    /// The vacation a date of the range can hold: its target.
    pub(super) day_limits: BTreeMap<String, f64>,
    /// The user was told about days that are booked already and wants them again.
    pub(super) allow_double: bool,
}

/// Why a range was not booked. The form asks again only for days already booked.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum VacationBookingError {
    #[error(
        "Vacation is already booked on {}. Press \"Book anyway\" to add it a second time.",
        swiss_list(.0)
    )]
    AlreadyBooked(Vec<Date>),
    #[error("The vacation was not booked: {0}")]
    NotBooked(String),
    #[error(
        "The vacation was not booked completely: {reason}. Still booked: {}. Delete these days here or in Harvest, then try again.",
        swiss_list(.days)
    )]
    Leftovers { reason: String, days: Vec<Date> },
    #[error(
        "The vacation was not booked completely: {reason}. These days may still be booked: {}. Check them in Harvest before you try again.",
        swiss_list(.days)
    )]
    Unchecked { reason: String, days: Vec<Date> },
}

fn swiss_list(days: &[Date]) -> String {
    let days: Vec<String> = days.iter().map(|d| d.swiss()).collect();
    days.join(", ")
}

impl VacationBooking {
    /// The first and last date as Harvest writes them; `None` for an empty range.
    fn range(&self) -> Option<(&str, &str)> {
        Some((
            &self.entries.first()?.spent_date,
            &self.entries.last()?.spent_date,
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
                let date = new.spent_date.as_str();
                booked
                    .get(date)
                    .zip(self.day_limits.get(date))
                    .is_some_and(|(hours, limit)| {
                        hours + new.hours.unwrap_or(0.0) > limit + ROUNDING_HOURS
                    })
            })
            .filter_map(|new| Date::parse_iso(&new.spent_date))
            .collect()
    }

    /// The dates of the entries this booking added and did not remove again: the ones in `now`
    /// that `before` does not hold.
    fn left_behind(&self, before: &BTreeSet<i64>, now: &[TimeEntry]) -> Vec<Date> {
        let own = |e: &&TimeEntry| {
            !before.contains(&e.id)
                && self
                    .entries
                    .first()
                    .is_some_and(|n| n.project_id == e.project.id && n.task_id == e.task.id)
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
/// again; the error names the days that are left.
pub(super) async fn book_all_or_undo(
    client: &HarvestClient,
    booking: &VacationBooking,
) -> Result<Vec<TimeEntry>, VacationBookingError> {
    let Some((from, to)) = booking.range() else {
        return Ok(Vec::new());
    };
    let before = client
        .list_all_time_entries(booking.user_id, from, to)
        .await
        .map_err(|e| VacationBookingError::NotBooked(super::report(&e)))?;
    let double = booking.double_days(&before);
    if !booking.allow_double && !double.is_empty() {
        return Err(VacationBookingError::AlreadyBooked(double));
    }

    let mut created: Vec<TimeEntry> = Vec::new();
    for entry in &booking.entries {
        let e = match client.create_time_entry(entry).await {
            Ok(done) => {
                created.push(done);
                continue;
            }
            Err(e) => e,
        };
        let mut maybe_left = Vec::new();
        for done in &created {
            if let Err(e) = client.delete_time_entry(done.id).await {
                tracing::warn!(error = %e, "could not undo a vacation day");
                maybe_left.extend(Date::parse_iso(&done.spent_date));
            }
        }
        if e.outcome_unknown() {
            maybe_left.extend(Date::parse_iso(&entry.spent_date));
        }
        let reason = super::report(&e);
        if maybe_left.is_empty() {
            return Err(VacationBookingError::NotBooked(reason));
        }
        let before = before.iter().map(|e| e.id).collect();
        return Err(
            match client
                .list_all_time_entries(booking.user_id, from, to)
                .await
            {
                Ok(now) => {
                    let days = booking.left_behind(&before, &now);
                    if days.is_empty() {
                        VacationBookingError::NotBooked(reason)
                    } else {
                        VacationBookingError::Leftovers { reason, days }
                    }
                }
                Err(e) => {
                    tracing::warn!(error = %e, "could not read the vacation range again");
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
        let hours = self.work_hours(Person::Own);
        let rule = DayRule::new(&self.settings, &hours, form.full_day);
        let days = days_to_book(from, to, self.vacation.year, &rule).ok()?;
        Some(PlannedVacation {
            days: days.iter().map(|&(date, h)| hours.days(h, date)).sum(),
            hours: days.iter().map(|&(_, h)| h).sum(),
            entries: days.len(),
        })
    }

    /// The labels of the "Full day" and "Half day" buttons: with hours only for a single date
    /// that is booked, because the days of a range can differ.
    pub(crate) fn day_type_labels(&self) -> (String, String) {
        let range = self.vacation.form.as_ref().and_then(VacationForm::range);
        let hours = self.work_hours(Person::Own);
        let label = |name: &str, full_day| {
            let booked = range.filter(|(from, to)| from == to).and_then(|(day, _)| {
                let rule = DayRule::new(&self.settings, &hours, full_day);
                days_to_book(day, day, self.vacation.year, &rule).ok()
            });
            match booked.as_deref() {
                Some(&[(_, h)]) => format!("{name}  ({h:.2}h)"),
                _ => name.to_owned(),
            }
        };
        (label("Full day", true), label("Half day", false))
    }

    /// Sends the entries of the form. One booking runs at a time, whatever form is open.
    pub(super) fn start_vacation_booking(
        &mut self,
        entries: Vec<CreateTimeEntry>,
    ) -> Task<Message> {
        let hours = self.work_hours(Person::Own);
        let day_limits = entries
            .iter()
            .filter_map(|entry| {
                let date = Date::parse_iso(&entry.spent_date)?;
                let target = hours.target(date, &swiss_public_holidays(date.year()));
                Some((entry.spent_date.clone(), target))
            })
            .collect();
        let busy = self.vacation.booking;
        let request = self.own_requests(self.harvest_user_id);
        let Some(form) = &mut self.vacation.form else {
            return Task::none();
        };
        if busy {
            form.error = Some("Another vacation booking is still running. Please wait.".into());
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
        let booking = VacationBooking {
            entries,
            user_id,
            holiday_task_ids: self.settings.holiday_task_ids.clone(),
            day_limits,
            allow_double: std::mem::take(&mut form.allow_double),
        };
        self.vacation.booking = true;
        Task::perform(
            async move { book_all_or_undo(&client, &booking).await },
            |result| Message::Vacation(VacationMsg::EntriesCreated(result)),
        )
    }

    /// Shows a failed booking in the form that sent it, else in the banner. The list is loaded
    /// again when days may have stayed.
    pub(super) fn on_vacation_booking_failed(
        &mut self,
        error: &VacationBookingError,
    ) -> Task<Message> {
        let own_form = self.vacation.form.as_mut().filter(|f| f.submitting);
        if let Some(form) = own_form {
            form.submitting = false;
            form.error = Some(error.to_string());
            form.allow_double = matches!(error, VacationBookingError::AlreadyBooked(_));
        } else {
            super::append_banner(&mut self.error_banner, error.to_string());
        }
        if self.impersonating.is_some() {
            return Task::none();
        }
        match error {
            VacationBookingError::Leftovers { .. } | VacationBookingError::Unchecked { .. } => {
                self.vacation_gen += 1;
                self.load_vacation_task()
            }
            VacationBookingError::AlreadyBooked(_) | VacationBookingError::NotBooked(_) => {
                Task::none()
            }
        }
    }
}
