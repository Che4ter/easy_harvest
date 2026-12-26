//! The page that asks since when the app shall count, and what was left before that.

use super::SetupStep;
use super::question::is_something;
use crate::app::carryover_form::{
    BroughtAlong, CarryoverFormError, typed_overtime, typed_vacation_days,
};
use crate::app::profile::{check_start_day, field_text, parse_day};
use crate::app::settings::ProfileError;
use crate::app::stores::note_not_taken_over;
use crate::app::{EasyHarvest, Person};
use easy_harvest_core::carryover::Carried;
use easy_harvest_core::show::month_name;
use easy_harvest_core::time::Date;

/// When somebody started at the company.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Since {
    /// Not answered yet.
    #[default]
    Open,
    /// Before the year of the page.
    Before,
    /// In that year or later.
    ThisYear,
}

/// A field of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartField {
    Overtime,
    Vacation,
    Day,
}

/// The answers of the page.
#[derive(Debug, Clone, Default)]
pub(crate) struct StartForm {
    /// The year in which the page was opened. It stays when midnight passes.
    pub year: i32,
    pub since: Since,
    pub overtime_input: String,
    pub vacation_input: String,
    pub day_input: String,
    /// What the app carries into the year now, for somebody who uses it already.
    pub known: Option<Carried>,
    /// The field that is wrong, and what the page says below it.
    pub error: Option<(StartField, String)>,
}

/// Why the answers were refused. `Display` is the text the page shows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum StartError {
    #[error("Choose when you started.")]
    Unanswered,
    #[error(transparent)]
    Left(#[from] CarryoverFormError),
    #[error(transparent)]
    Day(#[from] ProfileError),
    #[error("That is before {0}. Choose \"Before {0}\" above.")]
    Before(i32),
}

impl StartError {
    /// The field it is about; `None` while there are no fields yet.
    const fn field(&self) -> Option<StartField> {
        use CarryoverFormError::{Overtime, OvertimeRange, Vacation, VacationRange, Year};
        match self {
            Self::Unanswered | Self::Left(Year { .. }) => None,
            Self::Left(Overtime | OvertimeRange) => Some(StartField::Overtime),
            Self::Left(Vacation | VacationRange) => Some(StartField::Vacation),
            Self::Day(_) | Self::Before(_) => Some(StartField::Day),
        }
    }
}

/// The figure of a field: the `known` one while the field still shows it, whatever its size.
fn figure<E>(
    text: &str,
    known: Option<f64>,
    typed: impl FnOnce(&str) -> Result<f64, E>,
) -> Result<f64, E> {
    match known {
        Some(known) if text.trim() == field_text(known) => Ok(known),
        _ => typed(text),
    }
}

impl StartForm {
    /// The page for `year` with what the app carries into it now in the fields.
    pub(super) fn with_known(year: i32, known: Option<Carried>) -> Self {
        let text = |of: fn(Carried) -> f64| known.map(of).map_or_default(field_text);
        Self {
            year,
            overtime_input: text(|known| known.overtime_hours),
            vacation_input: text(|known| known.vacation_days),
            known,
            ..Self::default()
        }
    }

    /// Puts `now` in the place of the known figures, and into each field that still shows one.
    pub(super) fn follow(&mut self, now: Carried) {
        let Some(before) = self.known.filter(|before| *before != now) else {
            return;
        };
        self.known = Some(now);
        for (field, before, now) in [
            (
                &mut self.overtime_input,
                before.overtime_hours,
                now.overtime_hours,
            ),
            (
                &mut self.vacation_input,
                before.vacation_days,
                now.vacation_days,
            ),
        ] {
            if field.trim() == field_text(before) {
                *field = field_text(now);
            }
        }
    }

    /// What the page says about the two fields.
    pub(super) fn hint(&self) -> String {
        match self.known {
            None => "Nothing left: enter 0. Not known yet: enter 0 and correct it later in Settings → Carryover.".to_owned(),
            Some(known) if is_something(known) => {
                "The app has used these values until now.".to_owned()
            }
            Some(_) => format!(
                "Until now the app carried nothing into {}. Enter what you had left, or 0.",
                self.year
            ),
        }
    }

    /// What is wrong with `field`.
    pub(crate) fn error_at(&self, field: StartField) -> Option<&str> {
        let (_, text) = self.error.as_ref().filter(|(at, _)| *at == field)?;
        Some(text)
    }

    /// The day the app counts from, and what was left before it.
    ///
    /// # Errors
    ///
    /// - [`StartError::Unanswered`] before one of the two answers is chosen.
    /// - [`StartError::Left`] for a figure that is missing or out of range.
    /// - [`StartError::Day`] for a day that is missing, no date or too far ahead, and
    ///   [`StartError::Before`] for one that belongs to the other answer.
    pub(super) fn validate(&self, today: Date) -> Result<(Date, Option<BroughtAlong>), StartError> {
        match self.since {
            Since::Open => Err(StartError::Unanswered),
            Since::Before => {
                let left = BroughtAlong {
                    year: self.year,
                    overtime_hours: figure(
                        &self.overtime_input,
                        self.known.map(|known| known.overtime_hours),
                        typed_overtime,
                    )?,
                    vacation_days: figure(
                        &self.vacation_input,
                        self.known.map(|known| known.vacation_days),
                        typed_vacation_days,
                    )?,
                };
                let first = Date::new(self.year, 1, 1).ok_or(ProfileError::FirstWorkDay)?;
                Ok((first, Some(left)))
            }
            Since::ThisYear => {
                let day = parse_day(&self.day_input)?;
                let day = day.ok_or(ProfileError::FirstWorkDay)?;
                if day.year() < self.year {
                    return Err(StartError::Before(self.year));
                }
                Ok((check_start_day(day, today)?, None))
            }
        }
    }
}

/// `1 January 2026`.
fn long_date(day: Date) -> String {
    format!("{} {} {}", day.day(), month_name(day.month()), day.year())
}

/// `1 vacation day`, `2.5 vacation days`.
pub(super) fn vacation_days_text(days: f64) -> String {
    let number = short(days);
    let unit = if number == "1" { "day" } else { "days" };
    format!("{number} vacation {unit}")
}

/// At most two decimals, without trailing zeros.
pub(super) fn short(value: f64) -> String {
    field_text((value * 100.0).round() / 100.0 + 0.0)
}

fn start_sentence(first: Date, brought_along: Option<Carried>) -> String {
    let first = long_date(first);
    match brought_along {
        None => format!("The app counts from {first}."),
        Some(left) => format!(
            "The app counts from {first}, with {} h overtime and {} from before.",
            short(left.overtime_hours),
            vacation_days_text(left.vacation_days)
        ),
    }
}

impl EasyHarvest {
    /// Opens the page. What was typed there stays, unless it was for another year.
    pub(super) fn open_start_page(&mut self) {
        self.setup.step = Some(SetupStep::Start);
        if self.is_start_question() {
            return;
        }
        let is_setup = self.is_setup_open();
        let year = if is_setup {
            self.now.date().year()
        } else {
            self.start_year_to_ask()
        };
        if self.setup.start.year != year {
            let known = (!is_setup).then(|| self.known_fields(year)).flatten();
            self.setup.start = StartForm::with_known(year, known);
        }
    }

    /// Goes to the last page when the answers are right.
    pub(super) fn leave_start_page(&mut self) {
        match self.setup.start.validate(self.now.date()) {
            Ok(_) => {
                self.setup.step = Some(SetupStep::Check);
                if !self.is_setup_open() {
                    // In the setup they come with each look into the folder. Synchronous in
                    // `update`: named exception to RSUI-08, as every load of a changed store.
                    note_not_taken_over(self.take_over_own_adjustments());
                }
            }
            Err(e) => {
                let field = e.field();
                self.setup.start.error = field.map(|field| (field, e.to_string()));
            }
        }
    }

    pub(super) fn type_start(&mut self, change: impl FnOnce(&mut StartForm)) {
        change(&mut self.setup.start);
        self.setup.start.error = None;
        self.setup.error = None;
    }

    /// Since when the app counts by the settings; `None` while they do not say it, and while
    /// somebody is asked for another day.
    pub(crate) fn known_start(&self) -> Option<String> {
        let first = self.first_work_day(Person::Own)?;
        if self.asks_when_to_start() {
            return None;
        }
        Some(start_sentence(first, self.typed_before(first.year())))
    }

    /// Everything that was typed, for the last page, each with the page where it is changed.
    pub(crate) fn check_sentences(&self) -> Vec<(String, SetupStep)> {
        let (Ok(work), Ok(profile)) = (self.work(), self.confirmed_profile()) else {
            return Vec::new();
        };
        let start = profile.first_work_day;
        let days = format!(
            "You have {} a year.",
            vacation_days_text(profile.holidays.into())
        );
        let start = start.map(|first| start_sentence(first, self.brought_along()));
        let mut sentences = vec![
            (work.line(), SetupStep::Work),
            (format!("{days} {}", self.booked_on()), SetupStep::Work),
        ];
        sentences.extend(start.map(|start| (start, SetupStep::Start)));
        sentences
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::pensum::tests::d;

    fn form(since: Since, change: impl FnOnce(&mut StartForm)) -> StartForm {
        let mut form = StartForm {
            year: 2026,
            since,
            ..StartForm::default()
        };
        change(&mut form);
        form
    }

    fn left(overtime: &str, vacation: &str) -> StartForm {
        form(Since::Before, |form| {
            form.overtime_input = overtime.into();
            form.vacation_input = vacation.into();
        })
    }

    fn day(day: &str) -> StartForm {
        form(Since::ThisYear, |form| form.day_input = day.into())
    }

    fn refused(form: &StartForm) -> String {
        form.validate(d(2026, 12, 23)).unwrap_err().to_string()
    }

    #[test]
    fn who_started_before_this_year_counts_from_january_with_what_was_left() {
        for (overtime, vacation, hours, days) in [
            ("12,5", "3", 12.5, 3.0),
            ("0", "0", 0.0, 0.0),
            (" -4.5 ", "-2", -4.5, -2.0),
            ("1000", "100", 1000.0, 100.0),
            ("\u{2212}1'000", "\u{2013}3", -1000.0, -3.0),
        ] {
            let brought = BroughtAlong {
                year: 2026,
                vacation_days: days,
                overtime_hours: hours,
            };
            let found = left(overtime, vacation).validate(d(2026, 12, 23)).unwrap();
            assert_eq!(
                found,
                (d(2026, 1, 1), Some(brought)),
                "{overtime} {vacation}"
            );
        }
        // Midnight has passed since the page was opened.
        let found = left("1", "1").validate(d(2027, 1, 1)).unwrap();
        assert_eq!(found.0, d(2026, 1, 1));
        assert_eq!(found.1.unwrap().year, 2026);
    }

    #[test]
    fn what_was_left_is_needed_and_has_limits() {
        for (overtime, vacation, text) in [
            ("", "", "Enter the hours, or 0."),
            ("x", "3", "Enter the hours, or 0."),
            ("12.5", " ", "Enter the days, or 0."),
            ("1001", "3", "Enter -1000 to 1000 hours."),
            ("0", "-101", "Enter -100 to 100 days."),
        ] {
            assert_eq!(refused(&left(overtime, vacation)), text);
        }
    }

    #[test]
    fn who_started_this_year_or_later_counts_from_the_first_day() {
        for (typed, start) in [
            ("01.07.2026", d(2026, 7, 1)),
            ("01.01.2026", d(2026, 1, 1)),
            (" 23.12.2027 ", d(2027, 12, 23)),
        ] {
            let found = day(typed).validate(d(2026, 12, 23)).unwrap();
            assert_eq!(found, (start, None), "{typed}");
        }
    }

    #[test]
    fn a_first_day_that_cannot_be_right_is_refused() {
        for (typed, text) in [
            ("", "Enter the day like 01.07.2026."),
            ("soon", "Enter the day like 01.07.2026."),
            (
                "1.7.26",
                "Write the year with four digits, for example 01.05.2025.",
            ),
            (
                "31.12.2025",
                "That is before 2026. Choose \"Before 2026\" above.",
            ),
            // Four digits, so nothing is wrong with how it is written.
            (
                "01.07.1900",
                "That is before 2026. Choose \"Before 2026\" above.",
            ),
            (
                "01.07.2101",
                "This day is more than a year away. Check the year.",
            ),
            (
                "24.12.2027",
                "This day is more than a year away. Check the year.",
            ),
        ] {
            assert_eq!(refused(&day(typed)), text, "{typed}");
        }
    }
}
