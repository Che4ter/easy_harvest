//! What each year starts with, calculated from the facts of a person and their bookings.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use crate::booked::BookedHours;
use crate::holidays::{PublicHoliday, effective_holiday_days, swiss_public_holidays};
use crate::pensum::WorkHours;
use crate::state::employment::{CarriedVacation, Employment, Figure, FigureOrigin};
use crate::stats::{YearBalanceInput, balance_until, holiday_stats};
use crate::time::Date;

mod empty_years;
pub use empty_years::empty_years;

/// What the years of one person are calculated from, besides the bookings.
#[derive(Debug, Clone, Copy)]
pub struct Facts<'a> {
    pub employment: &'a Employment,
    /// The full-time week.
    pub weekly_hours: f64,
    /// The tasks whose hours count as vacation.
    pub vacation_tasks: &'a [i64],
    /// The sum of the manual overtime adjustments of each year, in hours.
    pub adjustments: &'a BTreeMap<i32, f64>,
}

/// What the balance and the vacation of one year are calculated from, besides the bookings.
#[derive(Debug, Clone, PartialEq)]
pub struct YearFacts {
    pub year: i32,
    pub start: YearStart,
    pub hours: WorkHours,
    pub first_work_day: Option<Date>,
    pub vacation_tasks: Vec<i64>,
    /// The vacation days of the year with the carried and the extra ones.
    pub entitlement: f64,
    /// The extra vacation days; 0 before the first year.
    pub extra_days: f64,
    /// The sum of the manual overtime adjustments, in hours. Those of a year before the first one
    /// count in that year only.
    pub adjustments: f64,
}

/// What a known year starts with, in days and hours. It is calculated from facts whenever it is
/// needed and never saved, so it cannot become JSON:
///
/// ```compile_fail,E0277
/// use easy_harvest_core::carryover::YearStart;
/// fn saved(start: &YearStart) -> serde_json::Result<String> {
///     serde_json::to_string(start)
/// }
/// ```
///
/// A figure of the file can, with the same function:
///
/// ```
/// use easy_harvest_core::{carryover::YearStart, state::employment::Figure};
/// fn saved(figure: &Figure) -> serde_json::Result<String> {
///     serde_json::to_string(figure)
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct YearStart {
    pub vacation_days: f64,
    pub overtime_hours: f64,
    pub origin: Origin,
}

impl YearStart {
    /// What the user has typed for the year; `None` when it comes from somewhere else.
    pub fn typed(self) -> Option<Carried> {
        (self.origin == Origin::Typed).then(|| self.into())
    }
}

/// What a year starts with, without where it comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Carried {
    pub vacation_days: f64,
    pub overtime_hours: f64,
}

impl From<YearStart> for Carried {
    fn from(start: YearStart) -> Self {
        Self {
            vacation_days: start.vacation_days,
            overtime_hours: start.overtime_hours,
        }
    }
}

/// Where a [`YearStart`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The year starts with 0: it is the first one, or nothing is known of the years before.
    Nothing,
    /// A figure the user entered.
    Typed,
    /// A figure an older version calculated.
    Imported,
    /// What the year before left.
    Calculated,
}

/// A year into which nothing is carried.
const NOTHING: YearStart = YearStart {
    vacation_days: 0.0,
    overtime_hours: 0.0,
    origin: Origin::Nothing,
};

/// What the years of one person start with, see [`year_starts`].
#[derive(Debug, Clone, PartialEq)]
pub struct YearStarts {
    /// The years with a figure and those after a past year; `None` when a year before is not loaded.
    by_year: BTreeMap<i32, Option<YearStart>>,
}

impl YearStarts {
    /// What `year` starts with. `None` means only that the bookings of a year before it are not
    /// loaded.
    pub fn start_of(&self, year: i32) -> Option<YearStart> {
        self.by_year.get(&year).copied().unwrap_or(Some(NOTHING))
    }
}

/// The years whose bookings are needed for somebody with this first work day: the first one to last
/// year, none for somebody who starts this year or later.
pub fn needed_years(first_work_day: Date, this_year: i32) -> RangeInclusive<i32> {
    first_work_day.year()..=this_year - 1
}

impl Facts<'_> {
    /// [`needed_years`]; `None` without a first work day, because then nothing is calculated.
    pub(crate) fn needed_years(&self, this_year: i32) -> Option<RangeInclusive<i32>> {
        let first = self.employment.first_work_day?;
        Some(needed_years(first, this_year))
    }

    /// What `year` is calculated from when it begins with `start`.
    pub fn year(&self, year: i32, start: YearStart) -> YearFacts {
        let employment = self.employment;
        let first_work_day = employment.first_work_day;
        let is_before_the_first = first_work_day.is_some_and(|day| year < day.year());
        let extra_days = if is_before_the_first {
            0.0
        } else {
            employment.extra_vacation.total(year)
        };
        YearFacts {
            year,
            start,
            hours: self.hours(),
            first_work_day,
            vacation_tasks: self.vacation_tasks.to_vec(),
            entitlement: effective_holiday_days(
                employment.vacation_days_per_year.of_year(year),
                first_work_day,
                start.vacation_days + extra_days,
                year,
            ),
            extra_days,
            adjustments: self.adjustments.get(&year).copied().unwrap_or(0.0),
        }
    }

    fn hours(&self) -> WorkHours {
        WorkHours {
            weekly: self.weekly_hours,
            pensum: self.employment.pensum.clone(),
        }
    }

    /// What `figure` carries into `year`.
    fn start_with(&self, year: i32, figure: &Figure) -> YearStart {
        YearStart {
            vacation_days: match figure.vacation {
                CarriedVacation::Days(days) => days,
                CarriedVacation::Hours(hours) => {
                    Date::new(year, 1, 1).map_or(0.0, |start| self.hours().days(hours, start))
                }
            },
            overtime_hours: figure.overtime_hours,
            origin: match figure.origin {
                FigureOrigin::Typed => Origin::Typed,
                FigureOrigin::Imported => Origin::Imported,
            },
        }
    }
}

impl YearFacts {
    /// What the balance of the year up to `as_of` is calculated from.
    pub fn balance_input<'a>(
        &'a self,
        booked: &'a BookedHours,
        public_holidays: &'a [PublicHoliday],
        as_of: Date,
    ) -> YearBalanceInput<'a> {
        YearBalanceInput {
            booked,
            year: self.year,
            effective_start: self.first_work_day,
            hours: &self.hours,
            public_holidays,
            carryover_hours: self.start.overtime_hours,
            manual_adjustments_hours: self.adjustments,
            as_of,
        }
    }

    /// What is left at the end of the year. `None` for a year the calendar does not have.
    fn left(&self, booked: &BookedHours) -> Option<YearStart> {
        let (_, last) = Date::year_bounds(self.year)?;
        let public_holidays = swiss_public_holidays(self.year);
        let balance = balance_until(self.balance_input(booked, &public_holidays, last));
        let vacation = holiday_stats(
            booked,
            self.year,
            &self.vacation_tasks,
            self.entitlement,
            &self.hours,
        );
        Some(YearStart {
            vacation_days: vacation.days_remaining,
            overtime_hours: balance.total_balance,
            origin: Origin::Calculated,
        })
    }
}

/// What each year starts with: its figure, else what is left of the year before.
///
/// The first year is that of the first work day; without a figure it starts with 0. So does every
/// year before it and after `this_year`, and every year of somebody without a first work day.
/// `booked` holds the past years that are loaded: a missing one leaves nothing known of the years
/// after it, up to the next figure.
pub fn year_starts(
    facts: &Facts<'_>,
    booked: &BTreeMap<i32, BookedHours>,
    this_year: i32,
) -> YearStarts {
    let figures = facts.employment.figures.iter();
    let mut by_year: BTreeMap<i32, Option<YearStart>> = figures
        .map(|(&year, figure)| (year, Some(facts.start_with(year, figure))))
        .collect();
    let first_work_day = facts.employment.first_work_day;
    let into_first = first_work_day.and_then(|day| by_year.get(&day.year()).copied());
    let mut start = into_first.unwrap_or(Some(NOTHING));
    for year in facts.needed_years(this_year).into_iter().flatten() {
        // What a year before a figure left is not needed.
        start = *by_year.entry(year + 1).or_insert_with(|| {
            let booked = booked.get(&year)?;
            facts.year(year, start?).left(booked)
        });
    }
    YearStarts { by_year }
}

#[cfg(test)]
mod tests;
