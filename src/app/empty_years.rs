//! Years that count with missing hours although the person only began to book in Harvest after
//! them.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use super::pensum::{old_carryover, typed_years};
use super::{EasyHarvest, Person};
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::pensum_history::PersonPensum;
use easy_harvest_core::time::Date;

#[cfg(test)]
pub(super) mod tests;

/// The share of the expected hours below which a year counts as empty: somebody may have tried
/// Harvest for a few days.
const EMPTY_BELOW: f64 = 0.05;

/// Fewer missing hours are not worth a word, as after a first work day at the end of December.
const LEAST_MISSING_WEEKS: f64 = 4.0;

/// The years from the first work day on in which almost nothing is booked, found from the stored
/// results. None when a carryover is typed for one of these years or a later one: it replaces
/// what they left.
///
/// They end at the first year with bookings, so a year off later is not among them, and at one
/// without a result or at `outdated_from`, the first one with a wrong result. A year in which
/// nothing is expected is skipped: neither is it among them, nor does it end them.
///
/// Nobody knows which pensum an older version calculated a result with, or whether an adjustment
/// was there already, because it kept its results when these changed. Such a year is empty only
/// when the hours of a full-time year are missing either way. So a part-time year that is booked
/// in full is never among them, but some who worked part-time, or made up for the hours with an
/// adjustment, do not get to know about their empty years.
fn empty_years(
    person: &PersonPensum,
    outdated_from: Option<i32>,
    typed: &BTreeSet<i32>,
    first_work_day: Date,
    hours: &WorkHours,
) -> Option<RangeInclusive<i32>> {
    let first = first_work_day.year();
    if typed.range(first..).next().is_some() {
        return None;
    }
    let full_time = WorkHours {
        weekly: hours.weekly,
        pensum: Pensum::constant(Percentage::FULL),
    };
    let is_outdated = |year| outdated_from.is_some_and(|first| first <= year);
    let (mut before, mut all_missing) = (0.0, 0.0);
    let mut empty = None;
    for year in (first..).take_while(|&year| !is_outdated(year)) {
        let (Some(result), Some((start, end))) =
            (person.carryover.get(&(year + 1)), Date::year_bounds(year))
        else {
            break;
        };
        // Not known only while no file with adjustments was found; most people have none.
        let note = result.calculated_with.as_ref();
        let adjustments = note.and_then(|note| note.adjustments).unwrap_or(0.0);
        let (hours, adjustments) = if result.adopted {
            (&full_time, adjustments.min(0.0))
        } else {
            (hours, adjustments)
        };
        let from = start.max(first_work_day);
        let expected = hours.expected(from, end, &swiss_public_holidays(year));
        if expected <= 0.0 {
            // The first work day is on the last weekend of the year.
            before = result.overtime_hours;
            continue;
        }
        let missing = before + adjustments - result.overtime_hours;
        let booked = expected - missing;
        if booked >= EMPTY_BELOW * expected {
            break;
        }
        before = result.overtime_hours;
        all_missing += missing;
        let first = empty.map_or(year, |years: RangeInclusive<i32>| *years.start());
        empty = Some(first..=year);
    }
    let worth_a_word = LEAST_MISSING_WEEKS * hours.weekly_hours(first_work_day);
    empty.filter(|_| all_missing >= worth_a_word)
}

impl EasyHarvest {
    /// [`empty_years`] of `who`; `None` while their history cannot be used.
    pub(super) fn empty_years_of(&self, who: Person) -> Option<RangeInclusive<i32>> {
        let first_work_day = match who {
            Person::Own => self.settings.first_work_day,
            Person::Member(id) => self.team_settings.member(id)?.first_work_day,
        }?;
        let (_, old) = old_carryover(who, &self.settings, &self.team_settings)?;
        let person = self.person_pensum(who)?;
        empty_years(
            person,
            self.outdated_from(who),
            &typed_years(old),
            first_work_day,
            &self.work_hours(who),
        )
    }

    /// Says that hours are missing in years without bookings; nothing changes by itself.
    pub(crate) fn empty_years_text(&self, who: Person) -> Option<String> {
        let years = self.empty_years_of(who)?;
        let (first, last) = (years.start(), years.end());
        let (years, these) = if first == last {
            (first.to_string(), "this year")
        } else {
            (format!("{first} to {last}"), "these years")
        };
        Some(format!(
            "Almost nothing is booked in Harvest in {years}, so the app counts missing hours for {these}."
        ))
    }
}
