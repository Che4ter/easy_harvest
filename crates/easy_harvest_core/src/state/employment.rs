//! `employment.json`: what a person entered or a company decided. Nothing in it was calculated by
//! this version.

use std::collections::BTreeMap;
use std::ops::{Bound, RangeInclusive};

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::carryover::YearStart;
use crate::pensum::Pensum;
use crate::state::extra_vacation::ExtraVacationDays;
use crate::time::Date;

mod import;
pub use import::OldPerson;

/// The years a first work day, a pensum change or an extra vacation day can be in; anything else is
/// a typing error.
pub const PLAUSIBLE_YEARS: RangeInclusive<i32> = 1950..=2100;

/// The facts of the user and of each team member.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Employments {
    /// Left out of the file while there is none: a `null` in its place would let the first entry
    /// of one computer replace that of another as a whole.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub own: Option<Employment>,
    /// By Harvest user id.
    pub members: BTreeMap<i64, Employment>,
}

/// The facts of one person.
///
/// The maps are in the file also when they are empty: a save that leaves one out would remove what
/// another computer added to it. So one that is missing is damage and not "nothing entered".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Employment {
    /// Left out of the file until it is known. Without it no year is calculated.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_work_day: Option<Date>,
    pub pensum: Pensum,
    pub vacation_days_per_year: DaysPerYear,
    /// Days given once; left out of the file until the first entry.
    #[serde(default, skip_serializing_if = "ExtraVacationDays::is_unused")]
    pub extra_vacation: ExtraVacationDays,
    /// The fixed figures by the year that starts with them. Those before the first year count
    /// nowhere.
    pub figures: BTreeMap<i32, Figure>,
}

impl Employment {
    /// Enters another first work day.
    ///
    /// Nothing is carried into a year that begins with a day after 1 January, so a figure imported
    /// into it goes. A 1 January that is the first day ever entered keeps `carried`, what that year
    /// starts with so far, as typed; `None` when that belongs to somebody else. Typed figures stay
    /// as they are.
    pub fn enter_first_work_day(&mut self, day: Date, carried: Option<YearStart>) {
        let before = self.first_work_day.replace(day);
        let year = day.year();
        let is_1_january = Date::new(year, 1, 1) == Some(day);
        let is_kept = before == Some(day) || (is_1_january && before.is_some());
        let figure = self.figures.get(&year);
        if is_kept || figure.is_some_and(|figure| figure.origin == FigureOrigin::Typed) {
            return;
        }
        self.figures.remove(&year);
        let carried = carried.filter(|_| is_1_january);
        // A year without a figure starts with 0 anyway.
        if let Some(start) = carried.filter(|c| c.vacation_days != 0.0 || c.overtime_hours != 0.0) {
            let typed = Figure {
                origin: FigureOrigin::Typed,
                vacation: CarriedVacation::Days(start.vacation_days),
                overtime_hours: start.overtime_hours,
            };
            self.figures.insert(year, typed);
        }
    }

    /// The year of the first imported figure that misses a change of `years`: the next figure after
    /// one of them. A year reaches no further than that, so a typed figure hides those behind it
    /// from the years before it. A year before the first one counts as the first one.
    pub fn imported_after(&self, years: RangeInclusive<i32>) -> Option<i32> {
        let (year, last) = years.into_inner();
        let first = self.first_work_day.map_or(year, Date::year);
        let after = (Bound::Excluded(year.max(first)), Bound::Unbounded);
        for (&next, figure) in self.figures.range(after) {
            if figure.origin == FigureOrigin::Imported {
                return Some(next);
            }
            if next > last {
                break;
            }
        }
        None
    }

    /// Removes the imported figures except that of the first year, and gives all years the
    /// vacation days of `this_year`. Changes nothing without a first work day, because then nothing
    /// takes the place of the figures.
    pub fn recalculate_all(&mut self, this_year: i32) {
        let Some(first) = self.first_work_day.map(Date::year) else {
            return;
        };
        self.figures
            .retain(|&year, figure| year == first || figure.origin == FigureOrigin::Typed);
        let days = self.vacation_days_per_year.of_year(this_year);
        self.vacation_days_per_year = DaysPerYear::constant(days);
    }
}

/// The vacation days per year, with changes that count from a year on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaysPerYear {
    /// In force before the first change.
    initial: u32,
    /// By the first year each number counts for.
    changes: BTreeMap<i32, DaysChange>,
}

/// What holds from the year it is stored under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct DaysChange {
    days: u32,
}

impl DaysPerYear {
    /// The same number in every year.
    pub fn constant(days: u32) -> Self {
        Self {
            initial: days,
            changes: BTreeMap::new(),
        }
    }

    pub fn of_year(&self, year: i32) -> u32 {
        let change = self.changes.range(..=year).next_back();
        change.map_or(self.initial, |(_, change)| change.days)
    }

    /// `days` count from `year` on, the years before keep theirs. In the first year of the person or
    /// before it there are none to keep.
    pub fn enter(&mut self, year: i32, days: u32, first_year: Option<i32>) {
        if first_year.is_some_and(|first| year <= first) {
            *self = Self::constant(days);
            return;
        }
        self.changes.retain(|&from, _| from < year);
        if self.of_year(year) != days {
            self.changes.insert(year, DaysChange { days });
        }
    }
}

/// A fixed figure that a year starts with, whatever the year before left.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(into = "StoredFigure")]
pub struct Figure {
    pub origin: FigureOrigin,
    pub vacation: CarriedVacation,
    pub overtime_hours: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FigureOrigin {
    /// Entered by the user.
    Typed,
    /// Calculated by an older version.
    Imported,
}

/// The vacation of a [`Figure`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CarriedVacation {
    Days(f64),
    /// Typed in an older version: hours that count with the pensum of 1 January.
    Hours(f64),
}

/// A [`Figure`] as it is in the file: one of the two keys says what its vacation is.
#[derive(Serialize, Deserialize)]
struct StoredFigure {
    origin: FigureOrigin,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vacation_days: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vacation_hours: Option<f64>,
    overtime_hours: f64,
}

impl From<Figure> for StoredFigure {
    fn from(figure: Figure) -> Self {
        let (vacation_days, vacation_hours) = match figure.vacation {
            CarriedVacation::Days(days) => (Some(days), None),
            CarriedVacation::Hours(hours) => (None, Some(hours)),
        };
        Self {
            origin: figure.origin,
            vacation_days,
            vacation_hours,
            overtime_hours: figure.overtime_hours,
        }
    }
}

impl<'de> Deserialize<'de> for Figure {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stored = StoredFigure::deserialize(deserializer)?;
        let vacation = match (stored.vacation_days, stored.vacation_hours) {
            (Some(days), None) => CarriedVacation::Days(days),
            (None, Some(hours)) => CarriedVacation::Hours(hours),
            (Some(_), Some(_)) | (None, None) => {
                return Err(de::Error::custom(
                    "a figure has either vacation_days or vacation_hours",
                ));
            }
        };
        Ok(Self {
            origin: stored.origin,
            vacation,
            overtime_hours: stored.overtime_hours,
        })
    }
}

#[cfg(test)]
mod tests;
