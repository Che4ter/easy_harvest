//! Years that count as not worked although the person only began to book in Harvest after them.

use std::collections::BTreeSet;
use std::ops::RangeInclusive;

use super::pensum::{old_carryover, typed_years};
use super::{EasyHarvest, Person};
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::state::pensum_history::PersonPensum;
use easy_harvest_core::time::Date;

#[cfg(test)]
mod tests;

/// The share of the expected hours below which a year counts as empty: somebody may have tried
/// Harvest for a few days.
const EMPTY_BELOW: f64 = 0.05;

/// The years from the first work day on in which almost nothing is booked, found from the stored
/// results.
///
/// They end at the first year with bookings, so a year off later is not among them, and at one of
/// which the bookings are not known: without a result, with one that is marked to be calculated
/// again, or with a typed carryover before or after it.
fn empty_years(
    person: &PersonPensum,
    typed: &BTreeSet<i32>,
    first_work_day: Date,
    hours: &WorkHours,
) -> Option<RangeInclusive<i32>> {
    let first = first_work_day.year();
    let is_typed = |year| typed.contains(&year) || typed.contains(&(year + 1));
    let is_marked = |year| person.recalculate_from.is_some_and(|mark| mark <= year);
    let mut before = 0.0;
    let mut last = None;
    for year in (first..).take_while(|&year| !is_typed(year) && !is_marked(year)) {
        let (Some(result), Some((start, end))) =
            (person.carryover.get(&(year + 1)), Date::year_bounds(year))
        else {
            break;
        };
        // Not known only while no file with adjustments was found; most people have none.
        let note = result.calculated_with.as_ref();
        let adjustments = note.and_then(|note| note.adjustments).unwrap_or(0.0);
        let expected = hours.expected(start.max(first_work_day), end, &swiss_public_holidays(year));
        let booked = result.overtime_hours - before - adjustments + expected;
        if booked >= EMPTY_BELOW * expected {
            break;
        }
        before = result.overtime_hours;
        last = Some(year);
    }
    last.map(|last| first..=last)
}

impl EasyHarvest {
    /// [`empty_years`] of `who`; `None` while their history cannot be used.
    fn empty_years_of(&self, who: Person) -> Option<RangeInclusive<i32>> {
        let first_work_day = match who {
            Person::Own => self.settings.first_work_day,
            Person::Member(id) => self.team_settings.member(id)?.first_work_day,
        }?;
        let (_, old) = old_carryover(who, &self.settings, &self.team_settings)?;
        let person = self.person_pensum(who)?;
        empty_years(
            person,
            &typed_years(old),
            first_work_day,
            &self.work_hours(who),
        )
    }

    /// Says that years without bookings count as not worked; nothing changes by itself.
    pub(crate) fn empty_years_text(&self, who: Person) -> Option<String> {
        let years = self.empty_years_of(who)?;
        let (first, last) = (years.start(), years.end());
        let (years, these) = if first == last {
            (first.to_string(), "this year")
        } else {
            (format!("{first} to {last}"), "these years")
        };
        Some(format!(
            "Almost nothing is booked in Harvest in {years}, but the app counts {these} as not worked."
        ))
    }
}
