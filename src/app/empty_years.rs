//! Years that count with missing hours although the person only began to book in Harvest after
//! them.

use std::ops::RangeInclusive;

use super::{EasyHarvest, Person};
use easy_harvest_core::carryover::empty_years;

#[cfg(test)]
pub(super) mod tests;

impl EasyHarvest {
    /// [`empty_years`] of `who`; `None` while their facts are not known.
    pub(super) fn empty_years_of(&self, who: Person) -> Option<RangeInclusive<i32>> {
        let this_year = self.now.date().year();
        let years = self.with_facts(who, |facts| empty_years(facts, self.booked(who), this_year));
        years.flatten()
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
