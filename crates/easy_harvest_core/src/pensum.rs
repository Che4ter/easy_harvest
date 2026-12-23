//! The pensum with its dated changes, and the hours it gives on each date.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::holidays::{PublicHoliday, swiss_public_holidays};
use crate::models::TimeEntry;
use crate::stats::working_days_in_range;
use crate::time::Date;

/// Hours that differ by no more than this are the same: Harvest keeps two decimals, and two booked
/// halves can exceed the full day by this much.
pub const ROUNDING_HOURS: f64 = 0.02;

/// A share of the full-time hours, above 0 and at most 1 (1 to 100 % on screen).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct Percentage(f64);

impl Percentage {
    pub const FULL: Self = Self(1.0);

    /// `None` unless `0 < share <= 1`.
    pub fn new(share: f64) -> Option<Self> {
        (share > 0.0 && share <= 1.0).then_some(Self(share))
    }

    pub fn share(self) -> f64 {
        self.0
    }
}

impl<'de> Deserialize<'de> for Percentage {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let share = f64::deserialize(deserializer)?;
        Self::new(share).ok_or_else(|| de::Error::custom("a pensum is above 0 and at most 1"))
    }
}

/// What holds from the date it is stored under.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PensumChange {
    pub percentage: Percentage,
}

/// A person's pensum over time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pensum {
    /// In force before the first change.
    pub initial: Percentage,
    /// The changes by the first date each one is in force.
    #[serde(default)]
    pub changes: BTreeMap<Date, PensumChange>,
}

/// Where two pensum histories start to give different percentages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Difference {
    /// Already before the first change of either.
    FromStart,
    From(Date),
}

/// Neighbouring days on which one pensum history gives `before` and another one `after`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChangedPeriod {
    /// The first day; `None` when it goes back without end.
    pub from: Option<Date>,
    /// The last day; `None` when it goes on without end.
    pub until: Option<Date>,
    pub before: Percentage,
    pub after: Percentage,
}

impl Pensum {
    /// The same percentage on every date.
    pub fn constant(percentage: Percentage) -> Self {
        Self {
            initial: percentage,
            changes: BTreeMap::new(),
        }
    }

    /// The percentage in force on `date`.
    pub fn at(&self, date: Date) -> Percentage {
        self.changes
            .range(..=date)
            .next_back()
            .map_or(self.initial, |(_, change)| change.percentage)
    }

    /// Only what is in force in `year`: the percentage of 1 January and the days with another one.
    #[must_use]
    pub fn of_year(&self, year: i32) -> Self {
        let Some(start) = Date::new(year, 1, 1) else {
            return self.clone();
        };
        let mut of_year = Self::constant(self.at(start));
        for (&date, &change) in self.changes.range(start..) {
            if date.year() == year && change.percentage != of_year.at(date) {
                of_year.changes.insert(date, change);
            }
        }
        of_year
    }

    /// `from` to `to` cut at each change between them: one range per change, in order.
    ///
    /// Without a change inside, also for a reversed range, this is the range itself.
    pub(crate) fn parts(&self, from: Date, to: Date) -> Vec<(Date, Date)> {
        let mut parts = Vec::new();
        let mut start = from;
        for &change in self.changes.keys() {
            if change > from
                && change <= to
                && let Some(last) = change.add_days(-1)
            {
                parts.push((start, last));
                start = change;
            }
        }
        parts.push((start, to));
        parts
    }

    /// The days on which `after` gives another percentage, from `first_day` on, in order.
    pub fn changed_periods(&self, after: &Self, first_day: Option<Date>) -> Vec<ChangedPeriod> {
        let changes = self.changes.keys().chain(after.changes.keys()).copied();
        let changes: BTreeSet<Date> = changes
            .filter(|&date| first_day.is_none_or(|first| date > first))
            .collect();
        let mut periods: Vec<ChangedPeriod> = Vec::new();
        for from in std::iter::once(first_day).chain(changes.into_iter().map(Some)) {
            let (before, after) = from.map_or((self.initial, after.initial), |date| {
                (self.at(date), after.at(date))
            });
            if let Some(last) = periods.last_mut() {
                if (last.before, last.after) == (before, after) {
                    continue;
                }
                last.until = from.and_then(|date| date.add_days(-1));
            }
            periods.push(ChangedPeriod {
                from,
                until: None,
                before,
                after,
            });
        }
        periods.retain(|period| period.before != period.after);
        periods
    }

    /// The first date with another percentage in force, `None` if there is none.
    ///
    /// Another `initial` is always [`Difference::FromStart`], whatever the changes: it is in
    /// force on every date before the first of them.
    pub fn first_difference(&self, other: &Self) -> Option<Difference> {
        let first = self.changed_periods(other, None).into_iter().next()?;
        Some(first.from.map_or(Difference::FromStart, Difference::From))
    }
}

/// The hours a person works: the full-time week and the pensum.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkHours {
    /// Full-time hours per week.
    pub weekly: f64,
    pub pensum: Pensum,
}

impl WorkHours {
    /// The hours of a week at the pensum of `date`.
    pub fn weekly_hours(&self, date: Date) -> f64 {
        self.weekly * self.pensum.at(date).share()
    }

    /// The hours of a working day on `date`, to convert between hours and days.
    pub fn daily_hours(&self, date: Date) -> f64 {
        self.weekly_hours(date) / 5.0
    }

    /// The hours expected on `date`: none on a weekend, less on a public holiday.
    pub fn target(&self, date: Date, holidays: &[PublicHoliday]) -> f64 {
        self.expected(date, date, holidays)
    }

    /// The hours expected from `from` to `to`, both included; never below 0.
    pub fn expected(&self, from: Date, to: Date, holidays: &[PublicHoliday]) -> f64 {
        // Summed per part between two changes. Without a change inside the range this is one
        // product, so balances stay bit-identical to those of a single daily target.
        let worked: f64 = self
            .pensum
            .parts(from, to)
            .into_iter()
            .map(|(start, last)| {
                f64::from(working_days_in_range(start, last)) * self.daily_hours(start)
            })
            .sum();

        let credit: f64 = holidays
            .iter()
            .filter(|h| h.date >= from && h.date <= to && h.date.weekday().days_from_monday() < 5)
            .map(|h| h.credit_hours(self.daily_hours(h.date)))
            .sum();

        (worked - credit).max(0.0)
    }

    /// `hours` as days of `date`; 0 when a day has no hours.
    pub fn days(&self, hours: f64, date: Date) -> f64 {
        let daily = self.daily_hours(date);
        if daily > 0.0 { hours / daily } else { 0.0 }
    }

    /// The hours to book for vacation on `date`.
    ///
    /// A full day is the target of the date, a half day half of the daily hours; on a half
    /// holiday both are the same. The caller leaves out dates without a target.
    pub fn vacation_hours(&self, date: Date, full_day: bool, holidays: &[PublicHoliday]) -> f64 {
        if full_day {
            self.target(date, holidays)
        } else {
            self.daily_hours(date) / 2.0
        }
    }
}

/// A vacation booking that has the hours of an earlier pensum.
#[derive(Debug, Clone, PartialEq)]
pub struct StaleBooking {
    pub entry_id: i64,
    pub task_id: i64,
    pub date: Date,
    /// The hours in Harvest.
    pub booked: f64,
    pub correct: CorrectHours,
    pub is_locked: bool,
}

/// Which entries are vacation of a person, by their settings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VacationScope {
    /// The vacation tasks.
    pub task_ids: Vec<i64>,
    pub first_work_day: Option<Date>,
}

impl VacationScope {
    /// Whether time on the task `task_id` on `date` is vacation.
    pub fn covers(&self, task_id: i64, date: Date) -> bool {
        self.task_ids.contains(&task_id) && self.first_work_day.is_none_or(|first| date >= first)
    }
}

/// The hours a booking of earlier hours should have.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CorrectHours {
    /// The hours the same part of a day has now.
    Sure { was_full_day: bool, hours: f64 },
    /// The booking is as long as the other part of a day is now, so it may be right already.
    /// `hours` if it is still the part it was before.
    MaybeRight { was_full_day: bool, hours: f64 },
    /// It was a full day with one of the earlier pensums and half a day with another.
    FullOrHalf { full_day: f64, half_day: f64 },
}

/// The hours vacation of `booked` hours on `date` should have with `after`: what was a full day
/// with one of `before` becomes a full day, a half day a half day. `known` says whether it is a full
/// day, where that is known. `None` for any other booking, for a date that expected no work, and
/// when the hours are right already.
fn corrected_hours(
    date: Date,
    booked: f64,
    known: Option<bool>,
    before: &[WorkHours],
    after: &WorkHours,
) -> Option<CorrectHours> {
    let holidays = swiss_public_holidays(date.year());
    let is_full_day = |hours: &WorkHours| {
        let mut parts = [true, false].into_iter();
        parts.find(|&full_day| {
            let part = hours.vacation_hours(date, full_day, &holidays);
            known.is_none_or(|known| known == full_day) && (part - booked).abs() <= ROUNDING_HOURS
        })
    };
    let now = is_full_day(after);
    let parts: Vec<bool> = before
        .iter()
        .filter(|hours| hours.target(date, &holidays) > 0.0)
        .filter_map(is_full_day)
        .filter(|&was_full_day| now != Some(was_full_day))
        .collect();
    let &was_full_day = parts.first()?;
    let hours = after.vacation_hours(date, was_full_day, &holidays);
    Some(if parts.contains(&!was_full_day) {
        CorrectHours::FullOrHalf {
            full_day: after.vacation_hours(date, true, &holidays),
            half_day: after.vacation_hours(date, false, &holidays),
        }
    } else if now.is_some() {
        CorrectHours::MaybeRight {
            was_full_day,
            hours,
        }
    } else {
        CorrectHours::Sure {
            was_full_day,
            hours,
        }
    })
}

/// The vacation of `scope` among `entries` that was booked with hours of `before`, by date.
///
/// `before` are the hours before each change since the bookings were last right. `is_full_day` says
/// which part of a day an entry is, where that is known. A running entry is left out: its hours
/// still grow.
pub fn stale_bookings(
    entries: &[TimeEntry],
    scope: &VacationScope,
    is_full_day: impl Fn(&TimeEntry) -> Option<bool>,
    before: &[WorkHours],
    after: &WorkHours,
) -> Vec<StaleBooking> {
    let mut stale: Vec<_> = entries
        .iter()
        .filter(|entry| !entry.is_running)
        .filter_map(|entry| {
            let date = Date::parse_iso(&entry.spent_date)?;
            if !scope.covers(entry.task.id, date) {
                return None;
            }
            Some(StaleBooking {
                entry_id: entry.id,
                task_id: entry.task.id,
                date,
                booked: entry.hours,
                correct: corrected_hours(date, entry.hours, is_full_day(entry), before, after)?,
                is_locked: entry.is_locked,
            })
        })
        .collect();
    stale.sort_by_key(|booking| (booking.date, booking.entry_id));
    stale
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::CorrectHours::{FullOrHalf, MaybeRight, Sure};
    use super::*;

    fn date(month: u32, day: u32) -> Date {
        Date::new(2026, month, day).unwrap()
    }

    fn pct(share: f64) -> Percentage {
        Percentage::new(share).unwrap()
    }

    fn pensum(initial: f64, changes: &[(Date, f64)]) -> Pensum {
        Pensum {
            initial: pct(initial),
            changes: changes
                .iter()
                .map(|&(from, share)| {
                    let percentage = pct(share);
                    (from, PensumChange { percentage })
                })
                .collect(),
        }
    }

    /// 41 hours a week: 8.2 h a day at 100 %.
    fn hours(initial: f64, changes: &[(Date, f64)]) -> WorkHours {
        WorkHours {
            weekly: 41.0,
            pensum: pensum(initial, changes),
        }
    }

    fn assert_hours(actual: f64, expected: f64) {
        assert!((actual - expected).abs() < 1e-9, "{actual} != {expected}");
    }

    #[test]
    fn at_gives_the_percentage_in_force() {
        let p = pensum(1.0, &[(date(7, 1), 0.8), (date(10, 1), 0.6)]);
        assert_eq!(p.at(date(6, 30)), Percentage::FULL);
        assert_eq!(p.at(date(7, 1)), pct(0.8));
        assert_eq!(p.at(date(9, 30)), pct(0.8));
        assert_eq!(p.at(date(12, 31)), pct(0.6));
        assert_eq!(Pensum::constant(pct(0.5)).at(date(1, 1)), pct(0.5));
    }

    #[test]
    fn two_changes_in_a_month_are_expected_by_part() {
        let h = hours(1.0, &[(date(7, 1), 0.8), (date(7, 15), 0.6)]);
        let holidays = swiss_public_holidays(2026);
        // 10 days at 6.56 h and 13 days at 4.92 h.
        assert_hours(h.expected(date(7, 1), date(7, 31), &holidays), 129.56);
    }

    #[test]
    fn a_change_in_mid_year_leaves_the_days_before_it() {
        let h = hours(1.0, &[(date(7, 1), 0.8)]);
        let holidays = swiss_public_holidays(2026);
        let first = h.expected(date(1, 1), date(6, 30), &holidays);
        let second = h.expected(date(7, 1), date(12, 31), &holidays);
        assert_hours(first, 1004.5);
        assert_hours(second, 852.8);
        assert_hours(h.expected(date(1, 1), date(12, 31), &holidays), 1857.3);
    }

    #[test]
    fn a_holiday_on_the_day_of_a_change_is_credited_with_the_new_hours() {
        // Good Friday, 3 April 2026.
        let h = hours(1.0, &[(date(4, 3), 0.8)]);
        let holidays = swiss_public_holidays(2026);
        assert_hours(h.expected(date(3, 30), date(4, 3), &holidays), 32.8);
    }

    #[test]
    fn expected_is_never_negative_and_zero_for_a_reversed_range() {
        // 1 May 2008 is both Ascension and the half holiday: more credit than a day.
        let h = hours(1.0, &[]);
        let may_day = Date::new(2008, 5, 1).unwrap();
        assert_hours(
            h.expected(may_day, may_day, &swiss_public_holidays(2008)),
            0.0,
        );
        assert_hours(h.expected(date(7, 31), date(7, 1), &[]), 0.0);
    }

    #[test]
    fn daily_hours_and_days_follow_the_date() {
        let h = hours(1.0, &[(date(7, 1), 0.8)]);
        assert_hours(h.daily_hours(date(6, 30)), 8.2);
        assert_hours(h.daily_hours(date(7, 1)), 6.56);
        assert_hours(h.weekly_hours(date(6, 30)), 41.0);
        assert_hours(h.weekly_hours(date(7, 1)), 32.8);
        assert_hours(h.days(8.2, date(6, 30)), 1.0);
        assert_hours(h.days(8.2, date(7, 1)), 1.25);
        let none = WorkHours {
            weekly: 0.0,
            pensum: Pensum::constant(Percentage::FULL),
        };
        assert_hours(none.days(8.2, date(7, 1)), 0.0);
    }

    #[test]
    fn the_target_of_a_day() {
        let h = hours(1.0, &[(date(7, 1), 0.8)]);
        let holidays = swiss_public_holidays(2026);
        assert_hours(h.target(date(6, 30), &holidays), 8.2);
        assert_hours(h.target(date(7, 1), &holidays), 6.56);
        assert_hours(h.target(date(7, 4), &holidays), 0.0); // Saturday
        assert_hours(h.target(date(12, 24), &holidays), 3.28); // half holiday
        assert_hours(h.target(date(12, 25), &holidays), 0.0); // full holiday
    }

    #[test]
    fn vacation_on_a_half_holiday_is_half_a_day() {
        let h = hours(1.0, &[]);
        let holidays = swiss_public_holidays(2026);
        assert_hours(h.vacation_hours(date(12, 24), true, &holidays), 4.1);
        assert_hours(h.vacation_hours(date(12, 24), false, &holidays), 4.1);
        assert_hours(h.vacation_hours(date(12, 23), true, &holidays), 8.2);
        assert_hours(h.vacation_hours(date(12, 23), false, &holidays), 4.1);
    }

    #[test]
    fn a_percentage_is_above_zero_and_at_most_one() {
        for refused in [0.0, -0.5, 1.01, f64::NAN, f64::INFINITY] {
            assert_eq!(Percentage::new(refused), None, "{refused}");
        }
        assert_eq!(Percentage::new(1.0), Some(Percentage::FULL));
        assert_hours(pct(0.01).share(), 0.01);
        for refused in ["0", "1.01", "\"NaN\"", "null"] {
            serde_json::from_str::<Percentage>(refused).unwrap_err();
        }
    }

    #[test]
    fn serde_keeps_the_changes_by_date_also_when_flattened() {
        #[derive(Serialize, Deserialize)]
        struct Holder {
            #[serde(flatten)]
            pensum: Pensum,
        }
        let json = r#"{"initial":1.0,"changes":{"2026-07-01":{"percentage":0.8}}}"#;
        let holder: Holder = serde_json::from_str(json).unwrap();
        assert_eq!(holder.pensum, pensum(1.0, &[(date(7, 1), 0.8)]));
        assert_eq!(serde_json::to_string(&holder).unwrap(), json);

        let bare: Pensum = serde_json::from_str(r#"{"initial":0.6}"#).unwrap();
        assert_eq!(bare, Pensum::constant(pct(0.6)));
        serde_json::from_str::<Pensum>(
            r#"{"initial":1.0,"changes":{"2026-07-01":{"percentage":0}}}"#,
        )
        .unwrap_err();
    }

    #[test]
    fn a_year_holds_only_the_changes_that_count_in_it() {
        let year = |year, month| Date::new(year, month, 1).unwrap();
        let changes = [
            (year(2025, 7), 0.8),
            (year(2026, 1), 0.6),
            (year(2026, 3), 0.6),
            (year(2026, 5), 0.8),
            (year(2027, 2), 1.0),
        ];
        let all = pensum(1.0, &changes);
        assert_eq!(all.of_year(2024), Pensum::constant(pct(1.0)));
        assert_eq!(all.of_year(2025), pensum(1.0, &changes[..1]));
        assert_eq!(all.of_year(2026), pensum(0.6, &changes[3..4]));
        assert_eq!(all.of_year(2028), Pensum::constant(pct(1.0)));
    }

    #[test]
    fn first_difference_is_the_first_date_with_another_percentage() {
        let base = pensum(1.0, &[(date(7, 1), 0.8)]);
        let differs = |other: &Pensum| {
            let found = base.first_difference(other);
            assert_eq!(other.first_difference(&base), found);
            found
        };
        assert_eq!(differs(&base.clone()), None);
        // The start counts although a change exists: it is in force before 1 July.
        let start = pensum(0.9, &[(date(7, 1), 0.8)]);
        assert_eq!(differs(&start), Some(Difference::FromStart));
        let added = pensum(1.0, &[(date(3, 1), 0.9), (date(7, 1), 0.8)]);
        assert_eq!(differs(&added), Some(Difference::From(date(3, 1))));
        let edited = pensum(1.0, &[(date(7, 1), 0.6)]);
        assert_eq!(differs(&edited), Some(Difference::From(date(7, 1))));
        let moved = pensum(1.0, &[(date(8, 1), 0.8)]);
        assert_eq!(differs(&moved), Some(Difference::From(date(7, 1))));
        let removed = pensum(1.0, &[]);
        assert_eq!(differs(&removed), Some(Difference::From(date(7, 1))));
        // A change to the percentage already in force changes no day.
        let same = pensum(1.0, &[(date(3, 1), 1.0), (date(7, 1), 0.8)]);
        assert_eq!(differs(&same), None);
    }
    fn period(from: Option<Date>, until: Option<Date>, before: f64, after: f64) -> ChangedPeriod {
        ChangedPeriod {
            from,
            until,
            before: pct(before),
            after: pct(after),
        }
    }

    #[test]
    fn changed_periods_name_the_days_with_both_percentages() {
        let before = pensum(0.8, &[(date(3, 1), 1.0), (date(6, 1), 0.6)]);
        assert_eq!(before.changed_periods(&before, None), []);
        // The change of June moves to February, across the one of March.
        let earlier = pensum(0.8, &[(date(2, 1), 0.6), (date(3, 1), 1.0)]);
        let february = period(Some(date(2, 1)), Some(date(2, 28)), 0.8, 0.6);
        let since_june = period(Some(date(6, 1)), None, 0.6, 1.0);
        assert_eq!(
            before.changed_periods(&earlier, None),
            [february, since_june]
        );
        // Another start holds until the first change, without a beginning.
        let start = pensum(0.5, &[(date(3, 1), 1.0), (date(6, 1), 0.6)]);
        assert_eq!(
            before.changed_periods(&start, None),
            [period(None, Some(date(2, 28)), 0.8, 0.5)]
        );
        let all = Pensum::constant(pct(0.8)).changed_periods(&Pensum::constant(pct(0.5)), None);
        assert_eq!(all, [period(None, None, 0.8, 0.5)]);
    }

    #[test]
    fn changed_periods_begin_at_the_first_day() {
        let before = pensum(0.8, &[(date(3, 1), 1.0), (date(6, 1), 0.6)]);
        let start = pensum(0.5, &[(date(3, 1), 1.0), (date(6, 1), 0.6)]);
        let from = |day| before.changed_periods(&start, Some(day));
        assert_eq!(
            from(date(2, 10)),
            [period(Some(date(2, 10)), Some(date(2, 28)), 0.8, 0.5)]
        );
        // A change on the first day itself decides it.
        assert_eq!(from(date(3, 1)), []);
        assert_eq!(from(date(4, 1)), []);
    }

    #[test]
    fn neighbouring_days_with_the_same_two_percentages_are_one_period() {
        // The change of June gives what is in force already.
        let before = pensum(0.8, &[(date(3, 1), 1.0), (date(6, 1), 1.0)]);
        let after = pensum(0.8, &[(date(6, 1), 0.8)]);
        assert_eq!(
            before.changed_periods(&after, None),
            [period(Some(date(3, 1)), None, 1.0, 0.8)]
        );
        // Another percentage begins a new period, although the days are neighbours.
        let after = pensum(0.8, &[(date(6, 1), 0.6)]);
        assert_eq!(
            before.changed_periods(&after, None),
            [
                period(Some(date(3, 1)), Some(date(5, 31)), 1.0, 0.8),
                period(Some(date(6, 1)), None, 1.0, 0.6),
            ]
        );
    }

    const VACATION: i64 = 99;

    /// Vacation on `task_ids`, whatever the first work day is.
    fn on_tasks(task_ids: &[i64]) -> VacationScope {
        VacationScope {
            task_ids: task_ids.to_vec(),
            first_work_day: None,
        }
    }

    fn vacation(id: i64, date: Date, hours: f64) -> TimeEntry {
        let date = date.iso();
        serde_json::from_value(serde_json::json!({
            "id": id, "spent_date": date, "hours": hours, "hours_without_timer": null,
            "rounded_hours": null, "notes": null, "is_locked": false, "is_running": false,
            "is_billed": false, "timer_started_at": null,
            "project": { "id": 10, "name": "P", "code": null },
            "task": { "id": VACATION, "name": "T" },
            "client": { "id": 1, "name": "C" },
            "user": { "id": 1, "name": null },
            "created_at": "x", "updated_at": "x"
        }))
        .unwrap()
    }

    /// The stale bookings of `entries` with rounded correct hours, by id.
    fn found(
        entries: &[TimeEntry],
        before: &[WorkHours],
        after: &WorkHours,
    ) -> Vec<(i64, CorrectHours)> {
        found_knowing(None, entries, before, after)
    }

    /// [`found`] when it is known for all entries whether they are a full day.
    fn found_knowing(
        known: Option<bool>,
        entries: &[TimeEntry],
        before: &[WorkHours],
        after: &WorkHours,
    ) -> Vec<(i64, CorrectHours)> {
        let rounded = |hours: f64| (hours * 1000.0).round() / 1000.0;
        let found =
            stale_bookings(entries, &on_tasks(&[VACATION]), |_| known, before, after).into_iter();
        found
            .map(|booking| {
                let correct = match booking.correct {
                    Sure {
                        was_full_day,
                        hours,
                    } => sure(was_full_day, rounded(hours)),
                    MaybeRight {
                        was_full_day,
                        hours,
                    } => maybe_right(was_full_day, rounded(hours)),
                    FullOrHalf { full_day, half_day } => FullOrHalf {
                        full_day: rounded(full_day),
                        half_day: rounded(half_day),
                    },
                };
                (booking.entry_id, correct)
            })
            .collect()
    }

    fn sure(was_full_day: bool, hours: f64) -> CorrectHours {
        Sure {
            was_full_day,
            hours,
        }
    }

    fn maybe_right(was_full_day: bool, hours: f64) -> CorrectHours {
        MaybeRight {
            was_full_day,
            hours,
        }
    }

    /// [`found`] for one earlier pensum and bookings whose correct hours are certain.
    fn stale(entries: &[TimeEntry], before: &WorkHours, after: &WorkHours) -> Vec<(i64, f64)> {
        let found = found(entries, std::slice::from_ref(before), after).into_iter();
        found
            .map(|(id, correct)| match correct {
                Sure { hours, .. } => (id, hours),
                other => panic!("{id}: {other:?}"),
            })
            .collect()
    }

    #[test]
    fn a_full_day_becomes_a_full_day_and_a_half_day_a_half_day() {
        let (before, after) = (hours(1.0, &[]), hours(1.0, &[(date(8, 4), 0.8)]));
        let entries = [
            vacation(1, date(8, 3), 8.2), // the day before the change
            vacation(2, date(8, 4), 8.2),
            vacation(3, date(8, 5), 4.1),
            vacation(4, date(12, 24), 4.1), // half holiday: full and half are the same
        ];
        let expected = [(2, 6.56), (3, 3.28), (4, 3.28)];
        assert_eq!(stale(&entries, &before, &after), expected);
    }

    #[test]
    fn hours_that_are_no_part_of_an_old_day_stay() {
        let (before, after) = (hours(1.0, &[]), hours(0.8, &[]));
        let entries = [
            vacation(1, date(8, 3), 3.0),
            vacation(2, date(8, 3), 8.17),
            vacation(3, date(8, 3), 8.23),
            vacation(4, date(8, 3), 6.56), // at the new hours already
            vacation(5, date(8, 3), 3.28),
            vacation(6, date(8, 1), 8.2),   // Saturday
            vacation(7, date(12, 25), 4.1), // holiday
            vacation(8, date(12, 24), 8.2), // more than the half holiday expects
        ];
        assert_eq!(stale(&entries, &before, &after), []);
    }

    #[test]
    fn two_decimals_of_harvest_count_as_the_same_hours() {
        // 5.125 h a day before, which Harvest stores as 5.13 h.
        let (before, after) = (hours(0.625, &[]), hours(0.8, &[]));
        let booked = [vacation(1, date(8, 3), 5.13), vacation(2, date(8, 4), 2.56)];
        let expected = [(1, 6.56), (2, 3.28)];
        assert_eq!(stale(&booked, &before, &after), expected);
        assert_eq!(stale(&booked, &after, &before), []);
        // Another pensum that gives the same two decimals leaves nothing to correct.
        let same = hours(0.6255, &[]);
        assert_eq!(stale(&booked, &before, &same), []);
    }

    #[test]
    fn hours_of_the_other_part_of_a_new_day_may_be_right_already() {
        let (full, half) = (hours(1.0, &[]), hours(0.5, &[]));
        let entries = [
            vacation(1, date(8, 3), 8.2),
            vacation(2, date(8, 4), 4.1),
            vacation(3, date(8, 5), 2.05),
            vacation(4, date(12, 24), 4.1), // half holiday: half of it is 2.05 h now
        ];
        let less = [
            (1, sure(true, 4.1)),
            (2, maybe_right(false, 2.05)),
            (4, sure(true, 2.05)),
        ];
        assert_eq!(found(&entries, std::slice::from_ref(&full), &half), less);
        let more = [(2, maybe_right(true, 8.2)), (3, sure(false, 4.1))];
        assert_eq!(found(&entries, &[half], &full), more);
    }

    #[test]
    fn a_booking_is_compared_with_every_earlier_pensum() {
        let [full, most, some] = [1.0, 0.8, 0.6].map(|share| hours(share, &[]));
        let entries = [
            vacation(1, date(8, 3), 8.2),
            vacation(2, date(8, 4), 6.56),
            vacation(3, date(8, 5), 4.1),
            vacation(4, date(8, 6), 3.28),
            vacation(5, date(8, 7), 4.92),
        ];
        let before = [most, full.clone()];
        let less = [
            (1, sure(true, 4.92)),
            (2, sure(true, 4.92)),
            (3, sure(false, 2.46)),
            (4, sure(false, 2.46)),
        ];
        assert_eq!(found(&entries, &before, &some), less);
        // Back at the first pensum only what was booked meanwhile is wrong.
        let back = [(2, sure(true, 8.2)), (4, sure(false, 4.1))];
        assert_eq!(found(&entries, &before, &full), back);
        assert_eq!(found(&entries, &[], &some), []);
    }

    #[test]
    fn a_full_day_of_one_earlier_pensum_and_half_a_day_of_another_have_two_results() {
        let [full, half, some] = [1.0, 0.5, 0.6].map(|share| hours(share, &[]));
        let entries = [
            vacation(1, date(8, 3), 4.1),
            vacation(2, date(12, 24), 4.1), // half holiday: both are 2.46 h now
        ];
        let two = FullOrHalf {
            full_day: 4.92,
            half_day: 2.46,
        };
        let expected = [(1, two), (2, sure(true, 2.46))];
        for before in [[half.clone(), full.clone()], [full.clone(), half.clone()]] {
            assert_eq!(found(&entries, &before, &some), expected);
        }
        // Back at one of them there is one other result.
        let before = [half, full.clone()];
        let back = [(1, maybe_right(true, 8.2))];
        assert_eq!(found(&entries, &before, &full), back);
    }

    /// At 50 % of the week 4.1 h is a full day, at 100 % half a day.
    #[test]
    fn a_known_part_of_a_day_is_neither_asked_for_nor_compared_as_the_other_part() {
        let [full, half, some] = [1.0, 0.5, 0.6].map(|share| hours(share, &[]));
        let entries = [vacation(1, date(8, 3), 4.1)];
        let before = [half.clone(), full.clone()];
        let correct = |is_full_day, after| {
            let found = found_knowing(Some(is_full_day), &entries, &before, after);
            found.first().map(|&(_, correct)| correct)
        };
        assert_eq!(correct(true, &some), Some(sure(true, 4.92)));
        assert_eq!(correct(false, &some), Some(sure(false, 2.46)));
        assert_eq!(correct(true, &full), Some(sure(true, 8.2)));
        assert_eq!(correct(false, &full), None);
        assert_eq!(correct(true, &half), None);
        assert_eq!(correct(false, &half), Some(sure(false, 2.05)));
    }

    #[test]
    fn bookings_before_the_first_work_day_do_not_count() {
        let (before, after) = (hours(1.0, &[]), hours(0.8, &[]));
        let entries = [3, 4, 5].map(|day| vacation(i64::from(day), date(8, day), 8.2));
        let scope = VacationScope {
            first_work_day: Some(date(8, 4)),
            ..on_tasks(&[VACATION])
        };
        let found = stale_bookings(&entries, &scope, |_| None, &[before], &after);
        let found: Vec<_> = found.iter().map(|b| b.entry_id).collect();
        assert_eq!(found, [4, 5]);
    }

    #[test]
    fn only_finished_entries_on_vacation_tasks_count_and_locked_ones_say_so() {
        let (before, after) = (hours(1.0, &[]), hours(0.8, &[]));
        let mut other_task = vacation(1, date(8, 3), 8.2);
        other_task.task.id = 1;
        let mut running = vacation(2, date(8, 3), 8.2);
        running.is_running = true;
        let mut locked = vacation(3, date(8, 5), 8.2);
        locked.is_locked = true;
        let open = vacation(4, date(8, 4), 8.2);
        let entries = [other_task, running, locked, open];
        let before = [before];
        let found = stale_bookings(&entries, &on_tasks(&[VACATION]), |_| None, &before, &after);
        let found: Vec<_> = found
            .iter()
            .map(|b| (b.entry_id, b.date, b.is_locked))
            .collect();
        assert_eq!(found, [(4, date(8, 4), false), (3, date(8, 5), true)]);
        assert!(stale_bookings(&entries, &on_tasks(&[]), |_| None, &before, &after).is_empty());
    }
}
