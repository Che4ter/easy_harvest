//! The pensum with its dated changes, and the hours it gives on each date.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize, de};

use crate::holidays::PublicHoliday;
use crate::stats::working_days_in_range;
use crate::time::Date;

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

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};

    use super::*;
    use crate::holidays::swiss_public_holidays;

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
}
