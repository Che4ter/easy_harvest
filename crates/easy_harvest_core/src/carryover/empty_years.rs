//! Years that count with missing hours although the person only began to book in Harvest after
//! them.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use super::Facts;
use crate::booked::BookedHours;
use crate::holidays::swiss_public_holidays;
use crate::state::employment::FigureOrigin;
use crate::time::Date;

/// The share of the expected hours below which a year counts as empty: somebody may have tried
/// Harvest for a few days.
const EMPTY_BELOW: f64 = 0.05;

/// Fewer missing hours are not worth a word, as after a first work day at the end of December.
const LEAST_MISSING_WEEKS: f64 = 4.0;

/// The past years from the first work day on in which almost nothing is booked. None when a figure
/// is typed for one of these years or a later one: it replaces what they left.
///
/// They end at the first year with bookings, so a year off later is not among them, and at one that
/// is not loaded. A year in which nothing is expected is skipped: neither is it among them, nor does
/// it end them.
pub fn empty_years(
    facts: &Facts<'_>,
    booked: &BTreeMap<i32, BookedHours>,
    this_year: i32,
) -> Option<RangeInclusive<i32>> {
    let first_work_day = facts.employment.first_work_day?;
    let mut figures = facts.employment.figures.range(first_work_day.year()..);
    if figures.any(|(_, figure)| figure.origin == FigureOrigin::Typed) {
        return None;
    }
    let hours = facts.hours();
    let mut all_missing = 0.0;
    let mut empty = None;
    for year in facts.needed_years(this_year)? {
        let (Some(booked), Some((start, end))) = (booked.get(&year), Date::year_bounds(year))
        else {
            break;
        };
        let from = start.max(first_work_day);
        let expected = hours.expected(from, end, &swiss_public_holidays(year));
        if expected <= 0.0 {
            // The first work day is on the last weekend of the year.
            continue;
        }
        let booked = booked.total(from, end);
        if booked >= EMPTY_BELOW * expected {
            break;
        }
        all_missing += expected - booked;
        let first = empty.map_or(year, |years: RangeInclusive<i32>| *years.start());
        empty = Some(first..=year);
    }
    let worth_a_word = LEAST_MISSING_WEEKS * hours.weekly_hours(first_work_day);
    empty.filter(|_| all_missing >= worth_a_word)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{d, entry, since, week_of};
    use super::*;
    use crate::pensum::{Pensum, PensumChange, Percentage, WorkHours};
    use crate::state::employment::{CarriedVacation, Employment, Figure};

    /// The expected hours of 2022, 2023 and 2024 at 41 hours a week.
    const EXPECTED: [f64; 3] = [2058.2, 2045.9, 2062.3];

    fn full_time(first: Date) -> Employment {
        since(Some(first))
    }

    /// `hours` booked in 2022, 2023 and so on, each on the last day of the year.
    fn booked(hours: &[f64]) -> BTreeMap<i32, BookedHours> {
        let years = (2022..).zip(hours);
        let years = years
            .map(|(year, &hours)| (year, BookedHours::of(&[entry(d(year, 12, 31), hours, 1)])));
        years.collect()
    }

    /// In 2025, at 41 hours a week.
    fn found(
        person: &Employment,
        booked: &BTreeMap<i32, BookedHours>,
    ) -> Option<RangeInclusive<i32>> {
        empty_years(&week_of(41.0, person, &BTreeMap::new()), booked, 2025)
    }

    fn figure(origin: FigureOrigin) -> Figure {
        Figure {
            origin,
            vacation: CarriedVacation::Days(3.0),
            overtime_hours: 12.5,
        }
    }

    #[test]
    fn years_below_five_percent_are_empty() {
        let chell = full_time(d(2022, 1, 1));
        let found = |hours: [f64; 3]| found(&chell, &booked(&hours));
        assert_eq!(found([0.0, 0.0, EXPECTED[2]]), Some(2022..=2023));
        assert_eq!(found([102.0, 0.0, EXPECTED[2]]), Some(2022..=2023));
        assert_eq!(found([103.0, 0.0, EXPECTED[2]]), None);
        assert_eq!(found([0.0; 3]), Some(2022..=2024), "not this year");
        let four_percent = 0.04 * EXPECTED[0];
        assert_eq!(
            found([four_percent, EXPECTED[1], EXPECTED[2]]),
            Some(2022..=2022)
        );
    }

    /// Somebody who took a year off later did not start too early.
    #[test]
    fn an_empty_year_after_a_worked_one_does_not_count() {
        let chell = full_time(d(2022, 1, 1));
        let found = |hours: [f64; 3]| found(&chell, &booked(&hours));
        assert_eq!(found([EXPECTED[0], 0.0, EXPECTED[2]]), None);
        assert_eq!(found([0.0, EXPECTED[1], 0.0]), Some(2022..=2022));
    }

    /// It hides the hours that are missing and books none.
    #[test]
    fn an_adjustment_makes_no_year_a_worked_one() {
        let chell = full_time(d(2022, 1, 1));
        let adjustments = BTreeMap::from([(2022, EXPECTED[0])]);
        let facts = week_of(41.0, &chell, &adjustments);
        let years = booked(&[0.0, 0.0, EXPECTED[2]]);
        assert_eq!(empty_years(&facts, &years, 2025), Some(2022..=2023));
    }

    /// It replaces every year before it. Typed into the first one, it is what was before the app.
    #[test]
    fn a_typed_figure_settles_the_years_before_it() {
        let two_empty = booked(&[0.0, 0.0, EXPECTED[2]]);
        let with = |year, origin| {
            let mut chell = full_time(d(2022, 1, 1));
            chell.figures.insert(year, figure(origin));
            found(&chell, &two_empty)
        };
        for year in 2022..=2026 {
            assert_eq!(with(year, FigureOrigin::Typed), None, "{year}");
            let imported = with(year, FigureOrigin::Imported);
            assert_eq!(imported, Some(2022..=2023), "{year}");
        }
        assert_eq!(with(2021, FigureOrigin::Typed), Some(2022..=2023));
    }

    #[test]
    fn it_ends_at_a_year_that_is_not_loaded() {
        let chell = full_time(d(2022, 1, 1));
        let mut years = booked(&[0.0; 3]);
        years.remove(&2023);
        assert_eq!(found(&chell, &years), Some(2022..=2022));
        years.remove(&2022);
        assert_eq!(found(&chell, &years), None);
    }

    #[test]
    fn nobody_knows_without_a_start_day() {
        assert_eq!(found(&since(None), &booked(&[0.0; 3])), None);
    }

    /// The hours expected of the year begin on the first work day and follow the pensum.
    #[test]
    fn a_part_of_a_year_and_a_changed_pensum_are_compared_with_their_own_hours() {
        let first = d(2022, 7, 1);
        let mut chell = full_time(first);
        let percentage = Percentage::new(0.5).unwrap();
        let change = PensumChange { percentage };
        chell.pensum.changes.insert(d(2022, 10, 1), change);
        let hours = WorkHours {
            weekly: 41.0,
            pensum: chell.pensum.clone(),
        };
        let expected = hours.expected(first, d(2022, 12, 31), &swiss_public_holidays(2022));
        assert!(expected > 700.0 && expected < 850.0, "{expected}");
        for (share, is_empty) in [(0.0, true), (0.049, true), (0.051, false)] {
            // Before the first work day nothing counts.
            let before = entry(d(2022, 6, 30), 500.0, 1);
            let counted = entry(d(2022, 12, 31), expected * share, 1);
            let years = BTreeMap::from([(2022, BookedHours::of(&[before, counted]))]);
            let empty = is_empty.then_some(2022..=2022);
            assert_eq!(found(&chell, &years), empty, "{share}");
        }
    }

    #[test]
    fn a_part_time_year_booked_in_full_is_never_empty() {
        for share in [0.8, 0.5, 0.2, 0.04] {
            let mut chell = full_time(d(2022, 1, 1));
            chell.pensum = Pensum::constant(Percentage::new(share).unwrap());
            let years = booked(&EXPECTED.map(|hours| hours * share));
            assert_eq!(found(&chell, &years), None, "{share}");
            assert_eq!(
                found(&chell, &booked(&[0.0; 3])),
                Some(2022..=2024),
                "{share}"
            );
        }
    }

    /// Hired on the last days of December, with nothing booked in the rest of the year.
    #[test]
    fn a_few_missing_days_are_not_worth_a_word() {
        let chell = full_time(d(2022, 12, 30));
        assert_eq!(found(&chell, &booked(&[0.0, EXPECTED[1], 0.0])), None);
        // The year after it is empty too.
        let years = booked(&[0.0, 0.0, EXPECTED[2]]);
        assert_eq!(found(&chell, &years), Some(2022..=2023));
    }

    /// First work day on the last weekend of a year: nothing is expected there, so the years after
    /// it are looked at, and only they are named.
    #[test]
    fn a_year_without_expected_hours_is_skipped() {
        let chell = full_time(d(2022, 12, 31));
        // Somebody may have tried Harvest on that day.
        for tried in [0.0, 8.0] {
            let years = booked(&[tried, 0.0, EXPECTED[2]]);
            assert_eq!(found(&chell, &years), Some(2023..=2023), "{tried}");
        }
        assert_eq!(found(&chell, &booked(&[0.0; 3])), Some(2023..=2024));
        assert_eq!(found(&chell, &booked(&[0.0, EXPECTED[1], 0.0])), None);
    }
}
