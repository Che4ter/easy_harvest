//! A year up to a date, as the Overtime page shows it.

use super::{MonthSummary, YearBalance, YearBalanceInput, month_summaries, year_to_date_balance};
use crate::models::TimeEntry;
use crate::time::Date;

/// The balance of a year with its twelve months.
#[derive(Debug, Clone, PartialEq)]
pub struct YearOverview {
    pub balance: YearBalance,
    pub months: Vec<MonthSummary>,
}

impl YearOverview {
    /// The months with bookings or expected hours, each with the balance at its end. The count
    /// starts with what was carried over and adjusted, so the last one is the total balance.
    pub fn months_with_status(&self) -> impl Iterator<Item = (&MonthSummary, f64)> {
        let start = self.balance.carryover_hours + self.balance.manual_adjustments_hours;
        let is_shown = |m: &&MonthSummary| m.total_hours > 0.0 || m.expected_hours > 0.0;
        let months = self.months.iter().filter(is_shown);
        months.scan(start, |status, month| {
            *status += month.balance_hours;
            Some((month, *status))
        })
    }
}

/// The last date that counts toward `year`'s balance: today, or 31 December of a past year.
///
/// A year that has not begun ends before it starts, so it has no expected hours and no balance yet;
/// vacation planned in it still counts in the holiday statistics, which read every entry.
pub fn balance_end(year: i32, today: Date) -> Date {
    Date::new(year, 12, 31).map_or(today, |last| last.min(today))
}

/// The balance up to `as_of`; no entry after it counts.
pub fn balance_until(input: YearBalanceInput<'_>) -> YearBalance {
    let entries = entries_until(input.entries, input.as_of);
    year_to_date_balance(YearBalanceInput {
        entries: &entries,
        ..input
    })
}

/// [`balance_until`] with the months, from the same entries.
pub fn year_overview(input: YearBalanceInput<'_>) -> YearOverview {
    let entries = entries_until(input.entries, input.as_of);
    let months = month_summaries(
        &entries,
        input.year,
        input.effective_start,
        input.hours,
        input.public_holidays,
        input.as_of,
    );
    let balance = year_to_date_balance(YearBalanceInput {
        entries: &entries,
        ..input
    });
    YearOverview { balance, months }
}

/// The entries dated `end` or earlier.
fn entries_until(entries: &[TimeEntry], end: Date) -> Vec<TimeEntry> {
    let end = end.iso();
    entries
        .iter()
        .filter(|e| e.spent_date.as_str() <= end.as_str())
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{daily, entry, reduced_from};
    use super::*;
    use crate::holidays::swiss_public_holidays;
    use crate::pensum::WorkHours;

    fn d(year: i32, month: u32, day: u32) -> Date {
        Date::new(year, month, day).unwrap()
    }

    /// The year of `as_of` up to it, without holidays, a carryover or adjustments.
    fn until<'a>(
        as_of: Date,
        entries: &'a [TimeEntry],
        hours: &'a WorkHours,
    ) -> YearBalanceInput<'a> {
        YearBalanceInput {
            entries,
            year: as_of.year(),
            effective_start: None,
            hours,
            public_holidays: &[],
            carryover_hours: 0.0,
            manual_adjustments_hours: 0.0,
            as_of,
        }
    }

    #[test]
    fn a_year_counts_until_today_and_a_past_one_to_its_end() {
        let today = d(2025, 1, 15);
        for (year, end) in [(2024, d(2024, 12, 31)), (2025, today), (2026, today)] {
            assert_eq!(balance_end(year, today), end, "{year}");
        }
    }

    /// Booked early: in the month that runs, and in one that has not begun.
    #[test]
    fn entries_after_the_end_count_in_no_figure() {
        let entries = [
            entry("2025-01-15", 5.0, 1, false),
            entry("2025-01-16", 3.0, 1, false),
            entry("2025-07-01", 8.0, 1, false),
        ];
        let hours = daily(8.0);
        let input = until(d(2025, 1, 15), &entries, &hours);
        let overview = year_overview(input);
        assert_eq!(overview.balance.period.total_hours, 5.0);
        assert_eq!(balance_until(input), overview.balance);
        let booked: Vec<f64> = overview.months.iter().map(|m| m.total_hours).collect();
        assert_eq!(booked[0], 5.0);
        assert_eq!(booked[6], 0.0, "{booked:?}");
    }

    /// Somebody who starts in March, with a new pensum from the middle of July on.
    #[test]
    fn the_status_of_the_last_month_is_the_total_balance() {
        let entries = [
            entry("2026-02-10", 6.0, 1, false),
            entry("2026-03-20", 9.5, 1, false),
            entry("2026-07-14", 9.0, 1, false),
            entry("2026-07-15", 7.25, 1, false),
        ];
        let hours = reduced_from(d(2026, 7, 15));
        let holidays = swiss_public_holidays(2026);
        let overview = year_overview(YearBalanceInput {
            effective_start: Some(d(2026, 3, 16)),
            public_holidays: &holidays,
            carryover_hours: 12.5,
            manual_adjustments_hours: -3.25,
            ..until(d(2026, 8, 12), &entries, &hours)
        });
        let shown: Vec<_> = overview.months_with_status().collect();
        let months: Vec<u32> = shown.iter().map(|(m, _)| m.month).collect();
        assert_eq!(months, [3, 4, 5, 6, 7, 8]);
        let (march, status) = shown[0];
        assert!((status - (12.5 - 3.25 + march.balance_hours)).abs() < 1e-9);
        let (_, last) = shown[5];
        let total = overview.balance.total_balance;
        assert!((last - total).abs() < 1e-9, "{last} {total}");
    }

    #[test]
    fn a_month_without_expected_hours_is_shown_for_what_is_booked_in_it() {
        let entries = [entry("2025-01-11", 2.0, 1, false)];
        let hours = daily(0.0);
        let overview = year_overview(until(d(2025, 3, 31), &entries, &hours));
        let shown: Vec<_> = overview.months_with_status().collect();
        assert_eq!(shown, [(&overview.months[0], 2.0)]);
    }
}
