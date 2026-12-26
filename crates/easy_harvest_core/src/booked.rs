//! What somebody booked, as hours by day and task, without names and notes.

use std::collections::{BTreeMap, HashSet};
use std::ops::RangeInclusive;

use crate::models::TimeEntry;
use crate::time::Date;

/// Hours by day and task. An entry without a valid date is left out, and an ID that comes twice
/// counts once.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BookedHours {
    /// Sorted by the day and the task, each pair once. One list and not a map for each day: the
    /// years of a whole team are summed with each drawing.
    hours: Vec<(Date, i64, f64)>,
}

type ByDayAndTask = BTreeMap<(Date, i64), f64>;

impl BookedHours {
    pub fn of(entries: &[TimeEntry]) -> Self {
        let mut hours = ByDayAndTask::new();
        for (date, entry) in dated_once(entries) {
            *hours.entry((date, entry.task.id)).or_default() += entry.hours;
        }
        Self::sorted(hours)
    }

    /// One value for each year of `years`, also for one without entries. An ID counts once over
    /// all of `entries`.
    pub fn by_year(entries: &[TimeEntry], years: RangeInclusive<i32>) -> BTreeMap<i32, Self> {
        let mut by_year: BTreeMap<_, _> = years.map(|year| (year, ByDayAndTask::new())).collect();
        for (date, entry) in dated_once(entries) {
            if let Some(hours) = by_year.get_mut(&date.year()) {
                *hours.entry((date, entry.task.id)).or_default() += entry.hours;
            }
        }
        let by_year = by_year.into_iter();
        by_year
            .map(|(year, hours)| (year, Self::sorted(hours)))
            .collect()
    }

    fn sorted(hours: ByDayAndTask) -> Self {
        let hours = hours.into_iter();
        Self {
            hours: hours
                .map(|((date, task), hours)| (date, task, hours))
                .collect(),
        }
    }

    /// The hours from `from` to `to`, both included.
    pub fn total(&self, from: Date, to: Date) -> f64 {
        self.between(from, to).map(|(_, _, hours)| hours).sum()
    }

    /// The hours of [`Self::total`] that are on one of `tasks`.
    pub(crate) fn on_tasks(&self, tasks: &[i64], from: Date, to: Date) -> f64 {
        self.between(from, to)
            .filter(|(_, task, _)| tasks.contains(task))
            .map(|(_, _, hours)| hours)
            .sum()
    }

    /// The days from `from` to `to` that have an entry, also one of zero hours.
    pub(crate) fn days_with_entries(&self, from: Date, to: Date) -> u32 {
        let (mut days, mut last) = (0, None);
        for (date, ..) in self.between(from, to) {
            if last.replace(date) != Some(date) {
                days += 1;
            }
        }
        days
    }

    /// What is booked from `from` to `to`, in the order of the days; nothing when `to` is before
    /// `from`.
    fn between(&self, from: Date, to: Date) -> impl Iterator<Item = (Date, i64, f64)> {
        let start = self.hours.partition_point(|(date, ..)| *date < from);
        let rest = self.hours.iter().skip(start);
        rest.copied().take_while(move |(date, ..)| *date <= to)
    }
}

/// The entries with a valid date, each ID once.
fn dated_once(entries: &[TimeEntry]) -> impl Iterator<Item = (Date, &TimeEntry)> {
    let mut seen = HashSet::new();
    entries
        .iter()
        .filter(move |entry| seen.insert(entry.id))
        .filter_map(|entry| Some((Date::parse_iso(&entry.spent_date)?, entry)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TASK: i64 = 1;

    fn entry(id: i64, date: &str, hours: f64) -> TimeEntry {
        serde_json::from_value(serde_json::json!({
            "id": id, "spent_date": date, "hours": hours,
            "notes": null, "is_locked": false, "is_running": false, "is_billed": false,
            "project": { "id": 1, "name": "Test Chamber", "code": null },
            "task": { "id": TASK, "name": "Turret QA" },
            "client": { "id": 1, "name": "Aperture Science" },
            "user": { "id": 1, "name": null }
        }))
        .unwrap()
    }

    fn d(year: i32, month: u32, day: u32) -> Date {
        Date::new(year, month, day).unwrap()
    }

    /// Total of 2025.
    fn total_of_2025(booked: &BookedHours) -> f64 {
        booked.total(d(2025, 1, 1), d(2025, 12, 31))
    }

    #[test]
    fn an_entry_that_comes_twice_counts_once() {
        let day = "2025-03-03";
        let entries = [entry(1, day, 8.0), entry(1, day, 8.0), entry(2, day, 4.0)];
        assert_eq!(total_of_2025(&BookedHours::of(&entries)), 12.0);
        let years = BookedHours::by_year(&entries, 2025..=2025);
        assert_eq!(total_of_2025(&years[&2025]), 12.0);
    }

    #[test]
    fn each_year_asked_for_is_there_also_an_empty_one() {
        let entries = [entry(1, "2024-03-04", 8.0), entry(2, "2022-03-04", 8.0)];
        let years = BookedHours::by_year(&entries, 2023..=2025);
        assert_eq!(
            years.keys().copied().collect::<Vec<_>>(),
            [2023, 2024, 2025]
        );
        assert_eq!(years[&2023], BookedHours::default());
        assert_eq!(years[&2024], BookedHours::of(&entries[..1]));
    }

    #[test]
    fn a_day_with_zero_hours_is_a_day_with_entries() {
        let booked = BookedHours::of(&[entry(1, "2025-03-03", 0.0)]);
        assert_eq!(booked.days_with_entries(d(2025, 1, 1), d(2025, 12, 31)), 1);
        assert_eq!(total_of_2025(&booked), 0.0);
    }

    #[test]
    fn a_range_that_ends_before_it_begins_has_no_hours() {
        let booked = BookedHours::of(&[entry(1, "2024-03-04", 8.0)]);
        let (from, to) = (d(2024, 6, 1), d(2023, 12, 31));
        assert_eq!(booked.total(from, to), 0.0);
        assert_eq!(booked.on_tasks(&[TASK], from, to), 0.0);
        assert_eq!(booked.days_with_entries(from, to), 0);
    }

    #[test]
    fn an_entry_without_a_valid_date_is_left_out() {
        let booked = BookedHours::of(&[entry(1, "2025-13-40", 8.0)]);
        assert_eq!(booked, BookedHours::default());
        assert_eq!(total_of_2025(&booked), 0.0);
    }

    #[test]
    fn only_the_hours_of_the_tasks_asked_for_count() {
        let mut other = entry(2, "2025-03-03", 4.0);
        other.task.id = TASK + 1;
        let booked = BookedHours::of(&[entry(1, "2025-03-03", 8.0), other]);
        let (from, to) = (d(2025, 1, 1), d(2025, 12, 31));
        assert_eq!(booked.on_tasks(&[TASK + 1], from, to), 4.0);
        assert_eq!(booked.on_tasks(&[], from, to), 0.0);
        assert_eq!(total_of_2025(&booked), 12.0);
    }
}
