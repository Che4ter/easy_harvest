use std::collections::{BTreeMap, HashSet};

use crate::holidays::PublicHoliday;
use crate::models::TimeEntry;
use crate::pensum::WorkHours;
use crate::time::Date;

// ---------------------------------------------------------------------------
// Result types
// ---------------------------------------------------------------------------

/// Aggregated stats for a calendar period.
#[derive(Debug, Clone, PartialEq)]
pub struct PeriodStats {
    /// Sum of all entry hours.
    pub total_hours: f64,
    /// Expected hours = the daily hours of each working day − public holiday credits.
    pub expected_hours: f64,
    /// `total_hours` − `expected_hours`. Positive = overtime, negative = undertime.
    pub balance_hours: f64,
    /// Calendar working days (Mon–Fri) in the period (up to `as_of`).
    pub working_days_expected: u32,
    /// Distinct dates that have at least one entry (includes weekends).
    pub days_with_entries: u32,
}

/// Holiday usage for a calendar year.
#[derive(Debug, Clone, PartialEq)]
pub struct HolidayStats {
    /// Fractional days taken (holiday hours ÷ the daily hours of their date).
    pub days_taken: f64,
    /// `total_days` − `days_taken`.
    pub days_remaining: f64,
    /// Entitlement of the year plus the carried days.
    pub total_days: f64,
}

/// Aggregated stats for a single calendar month.
#[derive(Debug, Clone, PartialEq)]
pub struct MonthSummary {
    pub month: u32,
    pub total_hours: f64,
    pub expected_hours: f64,
    pub balance_hours: f64,
}

/// Hours summary for a single day.
#[derive(Debug, Clone)]
pub struct DailySummary {
    pub date: Date,
    pub total_hours: f64,
    pub entry_count: usize,
}

/// Year-to-date balance including overtime carryover from the previous year.
#[derive(Debug, Clone, PartialEq)]
pub struct YearBalance {
    pub period: PeriodStats,
    pub carryover_hours: f64,
    /// Sum of manual overtime adjustments (positive = added, negative = deducted).
    pub manual_adjustments_hours: f64,
    /// carryover + `period.balance_hours` + `manual_adjustments_hours`.
    pub total_balance: f64,
}

// ---------------------------------------------------------------------------
// Core calculations (pure functions — no I/O, no clock)
// ---------------------------------------------------------------------------

/// Calculate period stats for entries that fall within [from, to] inclusive.
///
/// `as_of` clamps the upper bound for expected hours so that querying a
/// mid-month or future range does not penalise unworked future days.  Pass
/// today's local date for live dashboards.
///
/// Public holidays on weekdays within [from, min(to, `as_of`)] reduce expected
/// hours by their stored credit.
pub fn period_stats(
    entries: &[TimeEntry],
    from: Date,
    to: Date,
    hours: &WorkHours,
    public_holidays: &[PublicHoliday],
    as_of: Date,
) -> PeriodStats {
    let effective_to = to.min(as_of);

    let in_range: Vec<&TimeEntry> = entries
        .iter()
        .filter(|e| parse_date(&e.spent_date).is_some_and(|d| d >= from && d <= to))
        .collect();

    let total_hours: f64 = in_range.iter().map(|e| e.hours).sum();
    let working_days_expected = working_days_in_range(from, effective_to);

    let expected_hours = hours.expected(from, effective_to, public_holidays);

    let distinct_dates: HashSet<&str> = in_range.iter().map(|e| e.spent_date.as_str()).collect();
    let days_with_entries = u32::try_from(distinct_dates.len()).unwrap_or(u32::MAX);

    PeriodStats {
        total_hours,
        expected_hours,
        balance_hours: total_hours - expected_hours,
        working_days_expected,
        days_with_entries,
    }
}

/// Calculate holiday usage for entries in `year` whose task ID is in
/// `holiday_task_ids`. Hours are converted to days with the daily hours of their date.
pub fn holiday_stats(
    entries: &[TimeEntry],
    year: i32,
    holiday_task_ids: &[i64],
    total_days: f64,
    hours: &WorkHours,
) -> HolidayStats {
    let hours_between = |from: Date, to: Date| -> f64 {
        entries
            .iter()
            .filter(|e| {
                let in_range = parse_date(&e.spent_date).is_some_and(|d| d >= from && d <= to);
                in_range && holiday_task_ids.contains(&e.task.id)
            })
            .map(|e| e.hours)
            .sum()
    };
    // Divided once per part between two changes, not per entry: without a change the result
    // stays bit-identical to that of a single daily target. No date lies in an impossible year.
    let days_taken = Date::year_bounds(year).map_or(0.0, |(first, last)| {
        hours
            .pensum
            .parts(first, last)
            .into_iter()
            .map(|(from, to)| hours.days(hours_between(from, to), from))
            .sum()
    });

    HolidayStats {
        days_taken,
        days_remaining: total_days - days_taken,
        total_days,
    }
}

/// Inputs of [`year_to_date_balance`].
#[derive(Debug, Clone, Copy)]
pub struct YearBalanceInput<'a> {
    /// Time entries; only those inside the period count.
    pub entries: &'a [TimeEntry],
    /// The calendar year.
    pub year: i32,
    /// Overrides the Jan 1 lower bound, see [`year_to_date_balance`].
    pub effective_start: Option<Date>,
    /// The hours the person works.
    pub hours: &'a WorkHours,
    /// Public holidays that reduce the expected hours.
    pub public_holidays: &'a [PublicHoliday],
    /// Hours carried over from the previous year.
    pub carryover_hours: f64,
    /// Manual adjustments in hours.
    pub manual_adjustments_hours: f64,
    /// The balance runs up to and including this date.
    pub as_of: Date,
}

/// Year-to-date balance: period stats from `effective_start` (or Jan 1) to `as_of`, plus carryover.
///
/// `effective_start` overrides the Jan 1 lower bound — pass the first work day, so expected hours
/// are prorated from it. A year that ended before it has no expected hours and no entries.
pub fn year_to_date_balance(input: YearBalanceInput<'_>) -> YearBalance {
    let YearBalanceInput {
        entries,
        year,
        effective_start,
        hours,
        public_holidays,
        carryover_hours,
        manual_adjustments_hours,
        as_of,
    } = input;
    // A year outside the supported range has no days: an empty balance.
    let Some((year_start, to)) = Date::year_bounds(year) else {
        return YearBalance {
            carryover_hours,
            manual_adjustments_hours,
            total_balance: carryover_hours + manual_adjustments_hours,
            period: PeriodStats {
                total_hours: 0.0,
                expected_hours: 0.0,
                balance_hours: 0.0,
                working_days_expected: 0,
                days_with_entries: 0,
            },
        };
    };
    let from = effective_start
        .filter(|d| *d > year_start)
        .unwrap_or(year_start);
    let period = period_stats(entries, from, to, hours, public_holidays, as_of);
    YearBalance {
        carryover_hours,
        manual_adjustments_hours,
        total_balance: carryover_hours + period.balance_hours + manual_adjustments_hours,
        period,
    }
}

/// Find the earliest year whose *next* year's carryover has not yet been
/// computed, searching from `start_year` (inclusive) up to `current_year`
/// (exclusive).
///
/// Carryover chains sequentially — `carryover[N]` is derived from the
/// computed balance of year `N-1` — so only one gap should ever be fetched
/// at a time; the caller re-invokes this after each fetch completes to walk
/// forward until every year is caught up.
pub fn first_missing_carryover_year(
    carryover: &std::collections::BTreeMap<i32, crate::holidays::YearCarryover>,
    start_year: i32,
    current_year: i32,
) -> Option<i32> {
    (start_year..current_year).find(|&y| !carryover.contains_key(&(y + 1)))
}

/// Per-month breakdown for all 12 months of `year`.
///
/// `effective_start` mirrors the same parameter in `year_to_date_balance`: when
/// set to a date within `year`, months before that date have their `from` clamped
/// forward so no expected hours are counted for days before employment started.
///
/// Months entirely in the future (after `as_of`) will have `expected_hours = 0`
/// but still reflect any entries that were booked early.
pub fn month_summaries(
    entries: &[TimeEntry],
    year: i32,
    effective_start: Option<Date>,
    hours: &WorkHours,
    public_holidays: &[PublicHoliday],
    as_of: Date,
) -> Vec<MonthSummary> {
    (1..=12)
        .map(|month| {
            // An impossible month is an empty month.
            let Some((first, to)) = month_bounds(year, month) else {
                return MonthSummary {
                    month,
                    total_hours: 0.0,
                    expected_hours: 0.0,
                    balance_hours: 0.0,
                };
            };
            // Clamp `from` to effective_start so months before employment don't
            // accumulate expected hours.
            let from = match effective_start {
                Some(start) if start > first => start,
                _ => first,
            };
            let stats = period_stats(entries, from, to, hours, public_holidays, as_of);
            MonthSummary {
                month,
                total_hours: stats.total_hours,
                expected_hours: stats.expected_hours,
                balance_hours: stats.balance_hours,
            }
        })
        .collect()
}

/// Group entries by date and return sorted daily summaries.
pub fn daily_summaries(entries: &[TimeEntry]) -> Vec<DailySummary> {
    let mut by_date: BTreeMap<Date, (f64, usize)> = BTreeMap::new();

    for e in entries {
        if let Some(date) = parse_date(&e.spent_date) {
            let slot = by_date.entry(date).or_insert((0.0, 0));
            slot.0 += e.hours;
            slot.1 += 1;
        }
    }

    by_date
        .into_iter()
        .map(|(date, (total_hours, entry_count))| DailySummary {
            date,
            total_hours,
            entry_count,
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Date helpers
// ---------------------------------------------------------------------------

/// Count working days (Monday–Friday) in [from, to] inclusive.
pub fn working_days_in_range(from: Date, to: Date) -> u32 {
    if from > to {
        return 0;
    }
    // `from <= to`, so the span is non-negative; dates span far fewer than 2^32 days.
    let total = u32::try_from(from.days_until(to))
        .unwrap_or(u32::MAX)
        .saturating_add(1);
    let from_dow = from.weekday().days_from_monday(); // 0=Mon … 6=Sun
    let remainder = total % 7;
    // `remainder < 7`, so the count fits `u32`; a saturating fallback avoids a cast.
    let weekend_in_remainder = u32::try_from(
        (0..remainder)
            .filter(|&i| {
                let dow = (from_dow + i) % 7;
                dow == 5 || dow == 6
            })
            .count(),
    )
    .unwrap_or(u32::MAX);
    let full_weeks = total / 7;
    total - full_weeks * 2 - weekend_in_remainder
}

/// Monday of the ISO week containing `date`.
pub fn week_start(date: Date) -> Date {
    date.add_days(-i64::from(date.weekday().days_from_monday()))
        .unwrap_or(date)
}

/// Monday and Sunday (inclusive) of the week containing `date`.
pub fn week_bounds(date: Date) -> (Date, Date) {
    let start = week_start(date);
    (start, start.add_days(6).unwrap_or(start))
}

/// First and last day of a calendar month.
///
/// `None` for a month outside 1..=12 or a year outside the supported range.
pub fn month_bounds(year: i32, month: u32) -> Option<(Date, Date)> {
    Some((
        Date::month_start(year, month)?,
        Date::month_end(year, month)?,
    ))
}

fn parse_date(s: &str) -> Option<Date> {
    Date::parse_iso(s)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holidays::swiss_public_holidays;
    use crate::models::{ClientRef, ProjectRef, TaskRef, UserRef};
    use crate::pensum::{Pensum, PensumChange, Percentage};
    use crate::time::Weekday;

    fn entry(date: &str, hours: f64, task_id: i64, locked: bool) -> TimeEntry {
        TimeEntry {
            id: 0,
            spent_date: date.to_string(),
            hours,
            hours_without_timer: None,
            rounded_hours: None,
            notes: None,
            is_locked: locked,
            is_running: false,
            is_billed: false,
            approval_status: None,
            billable: false,
            timer_started_at: None,
            project: ProjectRef {
                id: 1,
                name: "Proj".into(),
                code: None,
            },
            task: TaskRef {
                id: task_id,
                name: "Task".into(),
            },
            client: ClientRef {
                id: 1,
                name: "Client".into(),
            },
            user: UserRef { id: 1, name: None },
            created_at: "2025-01-01T00:00:00Z".into(),
            updated_at: "2025-01-01T00:00:00Z".into(),
        }
    }

    /// Full time with `hours` a day.
    fn daily(hours: f64) -> WorkHours {
        WorkHours {
            weekly: hours * 5.0,
            pensum: Pensum::constant(Percentage::FULL),
        }
    }

    /// 41 hours a week, 100 % and from `date` on 80 %: 8.2 h a day, then 6.56 h.
    fn reduced_from(date: Date) -> WorkHours {
        let percentage = Percentage::new(0.8).unwrap();
        WorkHours {
            weekly: 41.0,
            pensum: Pensum {
                initial: Percentage::FULL,
                changes: BTreeMap::from([(date, PensumChange { percentage })]),
            },
        }
    }

    /// A date far in the future so that `as_of` clamping has no effect on
    /// historical test data.
    fn far_future() -> Date {
        Date::new(2099, 12, 31).unwrap()
    }

    // --- working_days_in_range ---

    #[test]
    fn test_working_days_full_week() {
        let mon = Date::new(2025, 1, 6).unwrap(); // Monday
        let fri = Date::new(2025, 1, 10).unwrap(); // Friday
        assert_eq!(working_days_in_range(mon, fri), 5);
    }

    #[test]
    fn test_working_days_includes_weekend() {
        let mon = Date::new(2025, 1, 6).unwrap(); // Monday
        let sun = Date::new(2025, 1, 12).unwrap(); // Sunday
        assert_eq!(working_days_in_range(mon, sun), 5);
    }

    #[test]
    fn test_working_days_single_day_weekday() {
        let wed = Date::new(2025, 1, 8).unwrap();
        assert_eq!(working_days_in_range(wed, wed), 1);
    }

    #[test]
    fn test_working_days_single_day_weekend() {
        let sat = Date::new(2025, 1, 11).unwrap();
        assert_eq!(working_days_in_range(sat, sat), 0);
    }

    #[test]
    fn test_working_days_reversed_range() {
        let a = Date::new(2025, 1, 10).unwrap();
        let b = Date::new(2025, 1, 6).unwrap();
        assert_eq!(working_days_in_range(a, b), 0);
    }

    #[test]
    fn test_working_days_whole_month_jan_2025() {
        // Jan 2025: 31 days, 23 working days
        let from = Date::new(2025, 1, 1).unwrap();
        let to = Date::new(2025, 1, 31).unwrap();
        assert_eq!(working_days_in_range(from, to), 23);
    }

    // --- period_stats ---

    #[test]
    fn test_period_stats_basic() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false), // Monday
            entry("2025-01-07", 7.5, 1, false), // Tuesday
            entry("2025-01-08", 8.0, 1, false), // Wednesday
        ];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 10).unwrap();
        let stats = period_stats(&entries, from, to, &daily(8.0), &[], far_future());

        assert_eq!(stats.total_hours, 23.5);
        assert_eq!(stats.expected_hours, 40.0); // 5 working days × 8h
        assert_eq!(stats.balance_hours, 23.5 - 40.0);
        assert_eq!(stats.working_days_expected, 5);
        assert_eq!(stats.days_with_entries, 3);
    }

    #[test]
    fn test_period_stats_overtime() {
        let entries = vec![
            entry("2025-01-06", 10.0, 1, false),
            entry("2025-01-07", 10.0, 1, false),
            entry("2025-01-08", 10.0, 1, false),
            entry("2025-01-09", 10.0, 1, false),
            entry("2025-01-10", 10.0, 1, false),
        ];
        let (from, to) = week_bounds(Date::new(2025, 1, 6).unwrap());
        let stats = period_stats(&entries, from, to, &daily(8.0), &[], far_future());

        assert_eq!(stats.total_hours, 50.0);
        assert_eq!(stats.expected_hours, 40.0);
        assert_eq!(stats.balance_hours, 10.0);
    }

    #[test]
    fn test_period_stats_filters_out_of_range() {
        let entries = vec![
            entry("2025-01-05", 8.0, 1, false), // Sunday — outside range
            entry("2025-01-06", 8.0, 1, false), // Monday — in range
            entry("2025-01-13", 8.0, 1, false), // next week — outside range
        ];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 10).unwrap();
        let stats = period_stats(&entries, from, to, &daily(8.0), &[], far_future());

        assert_eq!(stats.total_hours, 8.0);
        assert_eq!(stats.days_with_entries, 1);
    }

    #[test]
    fn test_period_stats_weekend_entries_counted() {
        // Working on Saturday — should appear in days_with_entries and total_hours,
        // but not inflate working_days_expected.
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false), // Monday
            entry("2025-01-11", 4.0, 1, false), // Saturday
        ];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 12).unwrap();
        let stats = period_stats(&entries, from, to, &daily(8.0), &[], far_future());

        assert_eq!(stats.total_hours, 12.0);
        assert_eq!(stats.days_with_entries, 2);
        assert_eq!(stats.working_days_expected, 5); // only Mon–Fri
        assert_eq!(stats.balance_hours, 12.0 - 40.0);
    }

    // --- as_of clamping ---

    #[test]
    fn test_period_stats_clamps_to_as_of() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false), // Monday
            entry("2025-01-07", 8.0, 1, false), // Tuesday
            entry("2025-01-08", 8.0, 1, false), // Wednesday
        ];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 10).unwrap();
        // as_of is Wednesday — only 3 working days expected
        let as_of = Date::new(2025, 1, 8).unwrap();
        let stats = period_stats(&entries, from, to, &daily(8.0), &[], as_of);

        assert_eq!(stats.working_days_expected, 3);
        assert_eq!(stats.expected_hours, 24.0);
        // Still counts all entries through `to` (Fri), not just through as_of
        assert_eq!(stats.total_hours, 24.0);
        assert_eq!(stats.balance_hours, 0.0);
    }

    #[test]
    fn test_period_stats_fully_future_range() {
        // Entire range is past as_of → 0 expected hours
        let entries = vec![entry("2025-02-03", 8.0, 1, false)];
        let from = Date::new(2025, 2, 3).unwrap();
        let to = Date::new(2025, 2, 7).unwrap();
        let as_of = Date::new(2025, 1, 31).unwrap();
        let stats = period_stats(&entries, from, to, &daily(8.0), &[], as_of);

        assert_eq!(stats.working_days_expected, 0);
        assert_eq!(stats.expected_hours, 0.0);
        assert_eq!(stats.total_hours, 8.0);
        assert_eq!(stats.balance_hours, 8.0);
    }

    // --- public holidays ---

    #[test]
    fn test_period_stats_subtracts_public_holiday() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false), // Mon
            entry("2025-01-07", 8.0, 1, false), // Tue
            entry("2025-01-09", 8.0, 1, false), // Thu
            entry("2025-01-10", 8.0, 1, false), // Fri
        ];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 10).unwrap();
        // Wed Jan 8 is a public holiday (full day)
        let holidays = vec![PublicHoliday {
            date: crate::time::Date::new(2025, 1, 8).unwrap(),
            name: "Test".into(),
            half_day: false,
        }];
        let stats = period_stats(&entries, from, to, &daily(8.0), &holidays, far_future());

        assert_eq!(stats.working_days_expected, 5);
        assert_eq!(stats.expected_hours, 32.0); // 5 × 8 − 8 = 32
        assert_eq!(stats.total_hours, 32.0);
        assert_eq!(stats.balance_hours, 0.0);
    }

    #[test]
    fn test_period_stats_half_day_holiday() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false),
            entry("2025-01-07", 4.0, 1, false), // half day worked
        ];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 7).unwrap();
        // Tue Jan 7 is a half-day holiday (4h credit at 8h/day)
        let holidays = vec![PublicHoliday {
            date: crate::time::Date::new(2025, 1, 7).unwrap(),
            name: "Half Day".into(),
            half_day: true,
        }];
        let stats = period_stats(&entries, from, to, &daily(8.0), &holidays, far_future());

        assert_eq!(stats.expected_hours, 12.0); // 2 × 8 − 4 = 12
        assert_eq!(stats.total_hours, 12.0);
        assert_eq!(stats.balance_hours, 0.0);
    }

    #[test]
    fn test_period_stats_weekend_holiday_ignored() {
        // A public holiday on Saturday should not reduce expected hours.
        let entries = vec![entry("2025-01-06", 8.0, 1, false)];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 12).unwrap();
        let holidays = vec![PublicHoliday {
            date: crate::time::Date::new(2025, 1, 11).unwrap(), // Saturday
            name: "Sat Holiday".into(),
            half_day: false,
        }];
        let stats = period_stats(&entries, from, to, &daily(8.0), &holidays, far_future());

        assert_eq!(stats.expected_hours, 40.0); // unchanged — Sat holiday has no effect
    }

    #[test]
    fn test_period_stats_holiday_outside_range_ignored() {
        let entries = vec![entry("2025-01-06", 8.0, 1, false)];
        let from = Date::new(2025, 1, 6).unwrap();
        let to = Date::new(2025, 1, 10).unwrap();
        let holidays = vec![PublicHoliday {
            date: crate::time::Date::new(2025, 1, 13).unwrap(), // next week
            name: "Out of Range".into(),
            half_day: false,
        }];
        let stats = period_stats(&entries, from, to, &daily(8.0), &holidays, far_future());

        assert_eq!(stats.expected_hours, 40.0);
    }

    // --- year_to_date_balance ---

    #[test]
    fn test_year_to_date_with_carryover() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false),
            entry("2025-01-07", 8.0, 1, false),
            entry("2025-01-08", 8.0, 1, false),
            entry("2025-01-09", 8.0, 1, false),
            entry("2025-01-10", 8.0, 1, false),
        ];
        // as_of = Jan 10 → Jan 1 (Wed) + Jan 2 (Thu) + Jan 3 (Fri) + Jan 6-10 = 8 working days
        let as_of = Date::new(2025, 1, 10).unwrap();
        let ytd = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2025,
            effective_start: None,
            hours: &daily(8.0),
            public_holidays: &[],
            carryover_hours: 5.5,
            manual_adjustments_hours: 0.0,
            as_of,
        });

        assert_eq!(ytd.period.total_hours, 40.0);
        assert_eq!(ytd.period.expected_hours, 64.0); // 8 days × 8h
        assert_eq!(ytd.carryover_hours, 5.5);
        // total = 5.5 + (40 − 64) = −18.5
        assert!((ytd.total_balance - (-18.5)).abs() < 1e-9);
    }

    #[test]
    fn test_year_to_date_with_negative_carryover() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false),
            entry("2025-01-07", 8.0, 1, false),
            entry("2025-01-08", 8.0, 1, false),
            entry("2025-01-09", 8.0, 1, false),
            entry("2025-01-10", 8.0, 1, false),
        ];
        let as_of = Date::new(2025, 1, 10).unwrap();
        let ytd = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2025,
            effective_start: None,
            hours: &daily(8.0),
            public_holidays: &[],
            carryover_hours: -10.0,
            manual_adjustments_hours: 0.0,
            as_of,
        });

        // total = −10 + (40 − 64) = −34
        assert!((ytd.total_balance - (-34.0)).abs() < 1e-9);
    }

    // --- first_missing_carryover_year ---

    fn yc() -> crate::holidays::YearCarryover {
        crate::holidays::YearCarryover::default()
    }

    #[test]
    fn first_missing_carryover_year_full_history_returns_none() {
        let mut carryover = std::collections::BTreeMap::new();
        carryover.insert(2024, yc());
        carryover.insert(2025, yc());
        carryover.insert(2026, yc());
        assert_eq!(first_missing_carryover_year(&carryover, 2023, 2026), None);
    }

    #[test]
    fn first_missing_carryover_year_empty_history_returns_start_year() {
        let carryover = std::collections::BTreeMap::new();
        assert_eq!(
            first_missing_carryover_year(&carryover, 2023, 2026),
            Some(2023)
        );
    }

    #[test]
    fn first_missing_carryover_year_multi_year_gap_returns_earliest() {
        // Employee started in 2023; no carryover has ever been computed.
        // The gap spans three years (2024, 2025, 2026 all missing) — the
        // earliest one (2023 → yields 2024) must be picked first so the
        // chain always advances one year at a time.
        let carryover = std::collections::BTreeMap::new();
        assert_eq!(
            first_missing_carryover_year(&carryover, 2023, 2026),
            Some(2023)
        );

        // Once 2024 is filled, the next gap (2025) becomes earliest.
        let mut carryover = std::collections::BTreeMap::new();
        carryover.insert(2024, yc());
        assert_eq!(
            first_missing_carryover_year(&carryover, 2023, 2026),
            Some(2024)
        );

        // Once 2024 and 2025 are filled, only 2026 remains.
        let mut carryover = std::collections::BTreeMap::new();
        carryover.insert(2024, yc());
        carryover.insert(2025, yc());
        assert_eq!(
            first_missing_carryover_year(&carryover, 2023, 2026),
            Some(2025)
        );
    }

    #[test]
    fn first_missing_carryover_year_skips_gap_in_middle_at_earliest_hole() {
        // A hole earlier in the range must win even if later years exist
        // (e.g. from a manually entered future carryover).
        let mut carryover = std::collections::BTreeMap::new();
        carryover.insert(2027, yc()); // manually entered far-future entry
        assert_eq!(
            first_missing_carryover_year(&carryover, 2023, 2026),
            Some(2023)
        );
    }

    #[test]
    fn test_year_to_date_with_holidays() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false),
            entry("2025-01-07", 8.0, 1, false),
            entry("2025-01-08", 8.0, 1, false),
            entry("2025-01-09", 8.0, 1, false),
            entry("2025-01-10", 8.0, 1, false),
        ];
        // Jan 1 (Wed) + Jan 2 (Thu) are public holidays
        let holidays = vec![
            PublicHoliday {
                date: crate::time::Date::new(2025, 1, 1).unwrap(),
                name: "Neujahr".into(),
                half_day: false,
            },
            PublicHoliday {
                date: crate::time::Date::new(2025, 1, 2).unwrap(),
                name: "Berchtoldstag".into(),
                half_day: false,
            },
        ];
        let as_of = Date::new(2025, 1, 10).unwrap();
        let ytd = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2025,
            effective_start: None,
            hours: &daily(8.0),
            public_holidays: &holidays,
            carryover_hours: 0.0,
            manual_adjustments_hours: 0.0,
            as_of,
        });

        // 8 working days × 8h − 16h holidays = 48h expected
        assert_eq!(ytd.period.expected_hours, 48.0);
        // 40h worked − 48h expected = −8h
        assert_eq!(ytd.period.balance_hours, -8.0);
        assert_eq!(ytd.total_balance, -8.0);
    }

    // --- year_to_date_balance with manual adjustments ---

    #[test]
    fn test_year_to_date_with_positive_adjustment() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false),
            entry("2025-01-07", 8.0, 1, false),
            entry("2025-01-08", 8.0, 1, false),
            entry("2025-01-09", 8.0, 1, false),
            entry("2025-01-10", 8.0, 1, false),
        ];
        let as_of = Date::new(2025, 1, 10).unwrap();
        // 5.0h carryover + 10.0h manual adjustment
        let ytd = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2025,
            effective_start: None,
            hours: &daily(8.0),
            public_holidays: &[],
            carryover_hours: 5.0,
            manual_adjustments_hours: 10.0,
            as_of,
        });
        assert_eq!(ytd.manual_adjustments_hours, 10.0);
        // total = 5.0 + (40 − 64) + 10.0 = −9.0
        assert!((ytd.total_balance - (-9.0)).abs() < 1e-9);
    }

    #[test]
    fn test_year_to_date_with_negative_adjustment() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false),
            entry("2025-01-07", 8.0, 1, false),
            entry("2025-01-08", 8.0, 1, false),
            entry("2025-01-09", 8.0, 1, false),
            entry("2025-01-10", 8.0, 1, false),
        ];
        let as_of = Date::new(2025, 1, 10).unwrap();
        // −8h payout adjustment
        let ytd = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2025,
            effective_start: None,
            hours: &daily(8.0),
            public_holidays: &[],
            carryover_hours: 0.0,
            manual_adjustments_hours: -8.0,
            as_of,
        });
        assert_eq!(ytd.manual_adjustments_hours, -8.0);
        // total = 0.0 + (40 − 64) + (−8.0) = −32.0
        assert!((ytd.total_balance - (-32.0)).abs() < 1e-9);
    }

    // --- holiday_stats ---

    #[test]
    fn test_holiday_stats_full_week() {
        let holiday_task = 999;
        let entries = vec![
            entry("2025-01-06", 8.0, holiday_task, false),
            entry("2025-01-07", 8.0, holiday_task, false),
            entry("2025-01-08", 8.0, 1, false), // not holiday
        ];
        let stats = holiday_stats(&entries, 2025, &[holiday_task], 30.0, &daily(8.0));

        assert_eq!(stats.days_taken, 2.0);
        assert_eq!(stats.days_remaining, 28.0);
        assert_eq!(stats.total_days, 30.0);
    }

    #[test]
    fn test_holiday_stats_partial_day() {
        let holiday_task = 999;
        let entries = vec![entry("2025-06-01", 4.0, holiday_task, false)];
        let stats = holiday_stats(&entries, 2025, &[holiday_task], 25.0, &daily(8.0));

        assert_eq!(stats.days_taken, 0.5);
        assert_eq!(stats.days_remaining, 24.5);
    }

    #[test]
    fn test_holiday_stats_filters_other_years() {
        let holiday_task = 999;
        let entries = vec![
            entry("2024-12-31", 8.0, holiday_task, false), // wrong year
            entry("2025-01-02", 8.0, holiday_task, false),
        ];
        let stats = holiday_stats(&entries, 2025, &[holiday_task], 25.0, &daily(8.0));

        assert_eq!(stats.days_taken, 1.0);
    }

    #[test]
    fn test_holiday_stats_zero_hours_per_day() {
        let entries = vec![entry("2025-01-06", 8.0, 999, false)];
        let stats = holiday_stats(&entries, 2025, &[999], 25.0, &daily(0.0));
        assert_eq!(stats.days_taken, 0.0);
    }

    #[test]
    fn a_vacation_day_is_one_day_before_and_after_a_change() {
        let hours = reduced_from(Date::new(2026, 7, 1).unwrap());
        let booked = [("2026-06-30", 8.2, 1.0), ("2026-07-01", 6.56, 1.0)];
        for (date, hours_booked, days) in booked {
            let stats = holiday_stats(
                &[entry(date, hours_booked, 999, false)],
                2026,
                &[999],
                25.0,
                &hours,
            );
            assert!((stats.days_taken - days).abs() < 1e-9, "{date}: {stats:?}");
        }
        let both = booked.map(|(date, hours_booked, _)| entry(date, hours_booked, 999, false));
        let stats = holiday_stats(&both, 2026, &[999], 25.0, &hours);
        assert!((stats.days_taken - 2.0).abs() < 1e-9, "{stats:?}");
        assert!((stats.days_remaining - 23.0).abs() < 1e-9, "{stats:?}");
    }

    // --- daily_summaries ---

    #[test]
    fn test_daily_summaries_groups_same_day() {
        let entries = vec![
            entry("2025-01-06", 3.0, 1, false),
            entry("2025-01-06", 4.5, 2, false),
            entry("2025-01-07", 8.0, 1, false),
        ];
        let summaries = daily_summaries(&entries);

        assert_eq!(summaries.len(), 2);
        assert_eq!(summaries[0].date, Date::new(2025, 1, 6).unwrap());
        assert_eq!(summaries[0].total_hours, 7.5);
        assert_eq!(summaries[0].entry_count, 2);
        assert_eq!(summaries[1].total_hours, 8.0);
    }

    // --- week / month / year bounds ---

    #[test]
    fn test_week_bounds() {
        let wed = Date::new(2025, 1, 8).unwrap();
        let (mon, sun) = week_bounds(wed);
        assert_eq!(mon.weekday(), Weekday::Monday);
        assert_eq!(sun.weekday(), Weekday::Sunday);
        assert_eq!(mon.days_until(sun), 6);
    }

    #[test]
    fn test_month_bounds() {
        let (start, end) = month_bounds(2025, 2).unwrap();
        assert_eq!(start, Date::new(2025, 2, 1).unwrap());
        assert_eq!(end, Date::new(2025, 2, 28).unwrap());

        let (_, end_jan) = month_bounds(2025, 1).unwrap();
        assert_eq!(end_jan, Date::new(2025, 1, 31).unwrap());
    }

    #[test]
    fn test_month_bounds_december_wraps() {
        let (start, end) = month_bounds(2025, 12).unwrap();
        assert_eq!(start, Date::new(2025, 12, 1).unwrap());
        assert_eq!(end, Date::new(2025, 12, 31).unwrap());
    }

    // --- month_summaries ---

    #[test]
    fn test_month_summaries_returns_12_months() {
        let summaries = month_summaries(&[], 2025, None, &daily(8.0), &[], far_future());
        assert_eq!(summaries.len(), 12);
        assert_eq!(summaries[0].month, 1);
        assert_eq!(summaries[11].month, 12);
    }

    #[test]
    fn test_month_summaries_totals_per_month() {
        let entries = vec![
            entry("2025-01-06", 8.0, 1, false),
            entry("2025-01-07", 6.5, 1, false),
            entry("2025-03-03", 7.0, 1, false),
        ];
        let summaries = month_summaries(&entries, 2025, None, &daily(8.0), &[], far_future());

        assert!((summaries[0].total_hours - 14.5).abs() < 1e-9); // January
        assert!((summaries[1].total_hours - 0.0).abs() < 1e-9); // February
        assert!((summaries[2].total_hours - 7.0).abs() < 1e-9); // March
    }

    #[test]
    fn test_month_summaries_balance_correct() {
        // January 2025: 23 working days × 8h = 184h expected
        // Book exactly one day (8h) and check balance = 8 - 184 = -176
        let single = vec![entry("2025-01-06", 8.0, 1, false)];
        let summaries = month_summaries(&single, 2025, None, &daily(8.0), &[], far_future());
        let jan = &summaries[0];
        assert!((jan.total_hours - 8.0).abs() < 1e-9);
        assert!((jan.expected_hours - 184.0).abs() < 1e-9); // 23 days × 8h
        assert!((jan.balance_hours - (8.0 - 184.0)).abs() < 1e-9);
    }

    #[test]
    fn test_month_summaries_future_months_have_zero_expected() {
        // as_of = end of January: February onwards should have 0 expected hours.
        let as_of = Date::new(2025, 1, 31).unwrap();
        let summaries = month_summaries(&[], 2025, None, &daily(8.0), &[], as_of);

        // January has working days up to as_of
        assert!(summaries[0].expected_hours > 0.0);
        // February and beyond: as_of < Feb start → 0 expected
        for m in &summaries[1..] {
            assert_eq!(
                m.expected_hours, 0.0,
                "month {} should have 0 expected",
                m.month
            );
        }
    }

    #[test]
    fn test_month_summaries_holiday_reduces_expected() {
        // Jan 1 2025 is a Wednesday — public holiday reduces January expected by 8h.
        let holidays = vec![PublicHoliday {
            date: crate::time::Date::new(2025, 1, 1).unwrap(),
            name: "New Year".into(),
            half_day: false,
        }];
        let summaries = month_summaries(&[], 2025, None, &daily(8.0), &holidays, far_future());
        let jan = &summaries[0];
        // 23 working days × 8h − 8h holiday = 176h
        assert!((jan.expected_hours - 176.0).abs() < 1e-9);
        // February unaffected
        let feb = &summaries[1];
        assert!((feb.expected_hours - 160.0).abs() < 1e-9); // 20 working days × 8h
    }

    #[test]
    fn test_month_summaries_entries_outside_year_ignored() {
        let entries = vec![
            entry("2024-12-31", 8.0, 1, false), // previous year
            entry("2026-01-02", 8.0, 1, false), // next year
            entry("2025-06-02", 5.0, 1, false), // correct year
        ];
        let summaries = month_summaries(&entries, 2025, None, &daily(8.0), &[], far_future());
        let total: f64 = summaries.iter().map(|m| m.total_hours).sum();
        assert!((total - 5.0).abs() < 1e-9);
    }

    #[test]
    fn test_month_summaries_balance_equals_total_minus_expected() {
        let entries = vec![
            entry("2025-04-07", 10.0, 1, false),
            entry("2025-04-08", 10.0, 1, false),
        ];
        let summaries = month_summaries(&entries, 2025, None, &daily(8.0), &[], far_future());
        let apr = &summaries[3];
        assert!((apr.balance_hours - (apr.total_hours - apr.expected_hours)).abs() < 1e-9);
    }

    #[test]
    fn test_month_summaries_effective_start_clamps_expected() {
        // Employee starts June 15 — Jan–May should have 0 expected hours.
        let start = Date::new(2025, 6, 15).unwrap();
        let summaries = month_summaries(&[], 2025, Some(start), &daily(8.0), &[], far_future());

        // Months before June: 0 expected hours
        for m in &summaries[..5] {
            assert_eq!(
                m.expected_hours, 0.0,
                "month {} before start should have 0 expected",
                m.month
            );
        }
        // June: only days from the 15th count, so fewer than a full month
        let full_june_days = working_days_in_range(
            Date::new(2025, 6, 1).unwrap(),
            Date::new(2025, 6, 30).unwrap(),
        );
        let partial_june_days = working_days_in_range(start, Date::new(2025, 6, 30).unwrap());
        assert!(summaries[5].expected_hours < f64::from(full_june_days) * 8.0);
        assert!((summaries[5].expected_hours - f64::from(partial_june_days) * 8.0).abs() < 1e-9);
        // July onwards: full month expected hours
        assert!(summaries[6].expected_hours > 0.0);
    }

    #[test]
    fn test_month_summaries_effective_start_excludes_pre_start_entries() {
        // Entries before effective_start are excluded from total_hours, matching
        // the behaviour of year_to_date_balance which uses the same clamped from.
        let start = Date::new(2025, 6, 1).unwrap();
        let entries = vec![entry("2025-03-10", 8.0, 1, false)];
        let summaries =
            month_summaries(&entries, 2025, Some(start), &daily(8.0), &[], far_future());
        let mar = &summaries[2];
        assert_eq!(mar.total_hours, 0.0);
        assert_eq!(mar.expected_hours, 0.0);
    }

    #[test]
    fn the_months_add_up_to_the_year_with_a_change_in_mid_month() {
        let hours = reduced_from(Date::new(2026, 7, 15).unwrap());
        let holidays = swiss_public_holidays(2026);
        let entries = [
            entry("2026-07-14", 9.0, 1, false),
            entry("2026-07-15", 9.0, 1, false),
        ];
        let months = month_summaries(&entries, 2026, None, &hours, &holidays, far_future());
        // 10 days at 8.2 h and 13 days at 6.56 h.
        assert!((months[6].expected_hours - 167.28).abs() < 1e-9);

        let year = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2026,
            effective_start: None,
            hours: &hours,
            public_holidays: &holidays,
            carryover_hours: 0.0,
            manual_adjustments_hours: 0.0,
            as_of: far_future(),
        });
        let expected: f64 = months.iter().map(|m| m.expected_hours).sum();
        let balance: f64 = months.iter().map(|m| m.balance_hours).sum();
        assert!((expected - year.period.expected_hours).abs() < 1e-9);
        assert!((balance - year.total_balance).abs() < 1e-9);
    }

    // --- year_to_date_balance: part-time and combined scenarios ---

    #[test]
    fn test_year_to_date_part_time_epd() {
        // 80% at 41h/week → epd = 6.56h/day.
        // One full week (Mon-Fri, Jan 6-10 2025) of 6.56h each = 32.8h booked.
        // as_of = Jan 10 → 8 working days × 6.56h = 52.48h expected.
        let epd = (41.0_f64 * 0.8) / 5.0; // 6.56
        let entries = vec![
            entry("2025-01-06", epd, 1, false),
            entry("2025-01-07", epd, 1, false),
            entry("2025-01-08", epd, 1, false),
            entry("2025-01-09", epd, 1, false),
            entry("2025-01-10", epd, 1, false),
        ];
        let as_of = Date::new(2025, 1, 10).unwrap();
        let ytd = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2025,
            effective_start: None,
            hours: &daily(epd),
            public_holidays: &[],
            carryover_hours: 0.0,
            manual_adjustments_hours: 0.0,
            as_of,
        });

        assert!((ytd.period.total_hours - 5.0 * epd).abs() < 1e-9);
        assert!((ytd.period.expected_hours - 8.0 * epd).abs() < 1e-9);
        // balance = 5 days worked − 8 days expected = −3 days × epd
        assert!((ytd.period.balance_hours - (-3.0 * epd)).abs() < 1e-9);
        assert_eq!(ytd.total_balance, ytd.period.balance_hours);
    }

    #[test]
    fn test_year_to_date_full_scenario_carryover_payout_part_time() {
        // Reproduces the colleague's scenario:
        //   • Full-time (8.2h/day)
        //   • Overtime carryover +20h from previous year
        //   • One hours payout of −16h booked as a negative manual adjustment
        //   • One positive correction of +4h
        //   • One regular week of entries (5 × 8.2h)
        //
        // Expected total = 20 + (41 − 41) + (−16 + 4) = 20 + 0 + (−12) = 8h
        let epd = 8.2_f64;
        let entries = vec![
            entry("2025-01-06", epd, 1, false),
            entry("2025-01-07", epd, 1, false),
            entry("2025-01-08", epd, 1, false),
            entry("2025-01-09", epd, 1, false),
            entry("2025-01-10", epd, 1, false),
        ];
        // Jan 1 (Wed) – Jan 3 (Fri) + Jan 6 – Jan 10 = 8 working days expected.
        // 5 days booked → period balance = (5 − 8) × 8.2 = −24.6h.
        let as_of = Date::new(2025, 1, 10).unwrap();
        let carryover = 20.0_f64;
        let adj_total = -16.0 + 4.0; // payout − correction = −12h net
        let ytd = year_to_date_balance(YearBalanceInput {
            entries: &entries,
            year: 2025,
            effective_start: None,
            hours: &daily(epd),
            public_holidays: &[],
            carryover_hours: carryover,
            manual_adjustments_hours: adj_total,
            as_of,
        });

        assert_eq!(ytd.carryover_hours, 20.0);
        assert_eq!(ytd.manual_adjustments_hours, -12.0);
        let expected_total = 20.0 + ytd.period.balance_hours + (-12.0);
        assert!((ytd.total_balance - expected_total).abs() < 1e-9);
        // Sanity: period balance = 5×8.2 − 8×8.2 = −24.6
        assert!((ytd.period.balance_hours - (-3.0 * epd)).abs() < 1e-9);
        // total = 20 − 24.6 − 12 = −16.6
        assert!((ytd.total_balance - (20.0 - 3.0 * epd - 12.0)).abs() < 1e-9);
    }
}
