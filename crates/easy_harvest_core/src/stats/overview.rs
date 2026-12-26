//! A year up to a date, as the Overtime page shows it.

use super::{
    MonthSummary, PeriodStats, YearBalance, YearBalanceInput, month_summaries, period_stats,
};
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

/// The balance from 1 January, or `effective_start`, up to `as_of`, plus what was carried over and
/// adjusted. No entry after `as_of` counts.
///
/// `effective_start` overrides the 1 January lower bound — pass the first work day, so expected
/// hours are prorated from it. A year that ended before it has no expected hours and no entries.
pub fn balance_until(input: YearBalanceInput<'_>) -> YearBalance {
    let YearBalanceInput {
        booked,
        year,
        effective_start,
        hours,
        public_holidays,
        carryover_hours,
        manual_adjustments_hours,
        as_of,
    } = input;
    // A year outside the supported range has no days: an empty balance.
    let Some((year_start, year_end)) = Date::year_bounds(year) else {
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
    let to = year_end.min(as_of);
    let period = period_stats(booked, from, to, hours, public_holidays, as_of);
    YearBalance {
        carryover_hours,
        manual_adjustments_hours,
        total_balance: carryover_hours + period.balance_hours + manual_adjustments_hours,
        period,
    }
}

/// [`balance_until`] with the months, from the same bookings.
pub fn year_overview(input: YearBalanceInput<'_>) -> YearOverview {
    let months = month_summaries(
        input.booked,
        input.year,
        input.effective_start,
        input.hours,
        input.public_holidays,
        input.as_of,
    );
    let balance = balance_until(input);
    YearOverview { balance, months }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{daily, entry, reduced_from};
    use super::*;
    use crate::booked::BookedHours;
    use crate::holidays::swiss_public_holidays;
    use crate::pensum::WorkHours;

    fn d(year: i32, month: u32, day: u32) -> Date {
        Date::new(year, month, day).unwrap()
    }

    /// The year of `as_of` up to it, without holidays, a carryover or adjustments.
    fn until<'a>(
        as_of: Date,
        booked: &'a BookedHours,
        hours: &'a WorkHours,
    ) -> YearBalanceInput<'a> {
        YearBalanceInput {
            booked,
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
        let booked = BookedHours::of(&[
            entry("2025-01-15", 5.0, 1, false),
            entry("2025-01-16", 3.0, 1, false),
            entry("2025-07-01", 8.0, 1, false),
        ]);
        let hours = daily(8.0);
        let input = until(d(2025, 1, 15), &booked, &hours);
        let overview = year_overview(input);
        assert_eq!(overview.balance.period.total_hours, 5.0);
        assert_eq!(balance_until(input), overview.balance);
        let monthly: Vec<f64> = overview.months.iter().map(|m| m.total_hours).collect();
        assert_eq!(monthly[0], 5.0);
        assert_eq!(monthly[6], 0.0, "{monthly:?}");
    }

    /// Somebody who starts in March, with a new pensum from the middle of July on.
    #[test]
    fn the_status_of_the_last_month_is_the_total_balance() {
        let booked = BookedHours::of(&[
            entry("2026-02-10", 6.0, 1, false),
            entry("2026-03-20", 9.5, 1, false),
            entry("2026-07-14", 9.0, 1, false),
            entry("2026-07-15", 7.25, 1, false),
        ]);
        let hours = reduced_from(d(2026, 7, 15));
        let holidays = swiss_public_holidays(2026);
        let overview = year_overview(YearBalanceInput {
            effective_start: Some(d(2026, 3, 16)),
            public_holidays: &holidays,
            carryover_hours: 12.5,
            manual_adjustments_hours: -3.25,
            ..until(d(2026, 8, 12), &booked, &hours)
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
        let booked = BookedHours::of(&[entry("2025-01-11", 2.0, 1, false)]);
        let hours = daily(0.0);
        let overview = year_overview(until(d(2025, 3, 31), &booked, &hours));
        let shown: Vec<_> = overview.months_with_status().collect();
        assert_eq!(shown, [(&overview.months[0], 2.0)]);
    }
}
