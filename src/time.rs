//! Checked calendar-date construction.
//!
//! Every helper returns `None` for an impossible date instead of panicking, so
//! callers decide what an empty range means for them.

use chrono::{Datelike, NaiveDate};

/// First day of the given month; `None` for a month outside 1..=12 or a year
/// outside the supported range.
#[must_use]
pub fn month_start(year: i32, month: u32) -> Option<NaiveDate> {
    NaiveDate::from_ymd_opt(year, month, 1)
}

/// First day of the month after the given one (rolls December into January).
#[must_use]
pub fn next_month_start(year: i32, month: u32) -> Option<NaiveDate> {
    month_start(year, month)?;
    if month == 12 {
        month_start(year.checked_add(1)?, 1)
    } else {
        month_start(year, month + 1)
    }
}

/// Last day of the given month.
#[must_use]
pub fn month_end(year: i32, month: u32) -> Option<NaiveDate> {
    next_month_start(year, month)?.pred_opt()
}

/// 1 January and 31 December of `year`.
#[must_use]
pub fn year_bounds(year: i32) -> Option<(NaiveDate, NaiveDate)> {
    Some((
        NaiveDate::from_ymd_opt(year, 1, 1)?,
        NaiveDate::from_ymd_opt(year, 12, 31)?,
    ))
}

/// The first of the month `delta` months away from `first_of_month`'s month.
#[must_use]
pub fn shift_month(first_of_month: NaiveDate, delta: i32) -> Option<NaiveDate> {
    // Months since year 0, so the arithmetic is one checked sum.
    let index = i64::from(first_of_month.year())
        .checked_mul(12)?
        .checked_add(i64::from(first_of_month.month0()))?
        .checked_add(i64::from(delta))?;
    let year = i32::try_from(index.div_euclid(12)).ok()?;
    let month = u32::try_from(index.rem_euclid(12)).ok()? + 1;
    month_start(year, month)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).expect("test date")
    }

    #[test]
    fn month_navigation_crosses_year_boundaries() {
        assert_eq!(shift_month(date(2026, 12, 1), 1), Some(date(2027, 1, 1)));
        assert_eq!(shift_month(date(2026, 1, 1), -1), Some(date(2025, 12, 1)));
        assert_eq!(shift_month(date(2026, 5, 1), 0), Some(date(2026, 5, 1)));
        assert_eq!(shift_month(date(2026, 5, 1), -17), Some(date(2024, 12, 1)));
        assert_eq!(shift_month(NaiveDate::MAX, 12), None);
    }

    #[test]
    fn month_end_respects_leap_years() {
        assert_eq!(month_end(2024, 2), Some(date(2024, 2, 29)));
        assert_eq!(month_end(2026, 2), Some(date(2026, 2, 28)));
        assert_eq!(month_end(2026, 12), Some(date(2026, 12, 31)));
    }

    #[test]
    fn invalid_month_is_none() {
        assert_eq!(month_start(2026, 13), None);
        assert_eq!(month_start(2026, 0), None);
        assert_eq!(next_month_start(2026, 13), None);
        assert_eq!(month_end(2026, 0), None);
        assert_eq!(month_start(2026, 3), Some(date(2026, 3, 1)));
        assert_eq!(next_month_start(2026, 12), Some(date(2027, 1, 1)));
    }

    #[test]
    fn year_bounds_are_first_and_last_day() {
        assert_eq!(
            year_bounds(2026),
            Some((date(2026, 1, 1), date(2026, 12, 31)))
        );
        assert_eq!(year_bounds(i32::MAX), None);
    }
}
