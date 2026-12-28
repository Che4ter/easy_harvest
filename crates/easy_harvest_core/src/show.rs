//! How figures and months are written.
//!
//! One place for the pages, the sentences of the app and the banner of the unsubmitted weeks.
//! People compare the hours with a report outside of the app, which shows them in two forms,
//! `5:30` and `5.5`; each has its function here.

use crate::state::work_day::hours_to_minutes;

/// The decimals an amount is shown with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decimals {
    One,
    Two,
}

/// Sums of hours that should be half a unit are a little more or less; this is far below what
/// anybody books.
const TOLERANCE: f64 = 1e-9;

impl Decimals {
    /// `value`, or 0 when it is no more than half of the last decimal. Half a cent counts as
    /// nothing because Harvest keeps two decimals: half a day at 85 % is 3.485 h, so a fully booked
    /// day is half a cent off, and nobody can book that away.
    fn shown(self, value: f64) -> f64 {
        let half_of_the_last = match self {
            Self::One => 0.05,
            Self::Two => 0.005,
        };
        if value.abs() <= half_of_the_last + TOLERANCE {
            0.0
        } else {
            value
        }
    }

    fn text(self, value: f64) -> String {
        match self {
            Self::One => format!("{value:.1}"),
            Self::Two => format!("{value:.2}"),
        }
    }
}

/// `value` without a plus, and never as "-0.00".
#[must_use]
pub fn unsigned(value: f64, decimals: Decimals) -> String {
    decimals.text(decimals.shown(value))
}

/// `value` with its sign, which 0 has none of.
#[must_use]
pub fn signed(value: f64, decimals: Decimals) -> String {
    let shown = decimals.shown(value);
    let plus = if shown > 0.0 { "+" } else { "" };
    format!("{plus}{}", decimals.text(shown))
}

/// Whether `value` is shown as 0.
#[must_use]
pub fn is_nothing(value: f64, decimals: Decimals) -> bool {
    decimals.shown(value) == 0.0
}

/// Whether `value` is shown as less than 0.
#[must_use]
pub fn is_negative(value: f64, decimals: Decimals) -> bool {
    decimals.shown(value) < 0.0
}

/// `share` of 1 in percent with `decimals` of them, never as "-0%". Not [`Decimals`]: those count
/// half of the last one as nothing.
#[must_use]
pub fn percent(share: f64, decimals: usize) -> String {
    let text = format!("{:.decimals$}", share * 100.0);
    let is_zero = |rest: &&str| rest.bytes().all(|b| matches!(b, b'0' | b'.'));
    let text = text.strip_prefix('-').filter(is_zero).unwrap_or(&text);
    format!("{text}%")
}

/// Decimal hours as `h:mm`: 6.6 is "6:36", -0.25 is "-0:15".
#[must_use]
pub fn h_mm(hours: f64) -> String {
    let sign = if hours < 0.0 { "-" } else { "" };
    format!("{sign}{}", minutes(hours_to_minutes(hours.abs())))
}

/// Whether [`h_mm`] shows `hours` as less than 0:00. A budget that is used up exactly can be off by
/// far less than a minute, because sums of hours are not exact.
#[must_use]
pub fn is_below_zero(hours: f64) -> bool {
    hours < 0.0 && hours_to_minutes(-hours) > 0
}

/// Whole minutes as `h:mm`.
#[must_use]
pub fn minutes(total: u32) -> String {
    format!("{}:{:02}", total / 60, total % 60)
}

const MONTHS: [(&str, &str); 12] = [
    ("January", "Jan"),
    ("February", "Feb"),
    ("March", "Mar"),
    ("April", "Apr"),
    ("May", "May"),
    ("June", "Jun"),
    ("July", "Jul"),
    ("August", "Aug"),
    ("September", "Sep"),
    ("October", "Oct"),
    ("November", "Nov"),
    ("December", "Dec"),
];

/// The long and the short name of `month`, 1 to 12; any other number is December.
fn month(month: u32) -> (&'static str, &'static str) {
    let index = month.checked_sub(1).and_then(|i| usize::try_from(i).ok());
    let found = index.and_then(|i| MONTHS.get(i));
    found.copied().unwrap_or(("December", "Dec"))
}

/// `January` .. `December`.
#[must_use]
pub fn month_name(number: u32) -> &'static str {
    month(number).0
}

/// `Jan` .. `Dec`.
#[must_use]
pub fn month_abbr(number: u32) -> &'static str {
    month(number).1
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decimals::{One, Two};

    #[test]
    fn hours_are_below_zero_from_the_first_minute_shown() {
        let used: f64 = [1.0, 1.2, 0.1, 2.0, 0.7].iter().sum();
        assert!(5.0 - used < 0.0, "the sum is not exact");
        for (hours, is_below) in [
            (5.0 - used, false),
            (0.0, false),
            (0.5, false),
            (-0.02, true),
        ] {
            assert_eq!(is_below_zero(hours), is_below, "{hours}");
        }
    }

    #[test]
    fn half_a_cent_is_nothing_and_more_is_shown() {
        for nothing in [
            0.0,
            -0.0,
            -7.1e-15,
            0.004,
            -0.004,
            0.005,
            -0.005,
            -0.005_000_000_1,
        ] {
            assert_eq!(signed(nothing, Two), "0.00", "{nothing}");
            assert_eq!(unsigned(nothing, Two), "0.00", "{nothing}");
            assert!(is_nothing(nothing, Two), "{nothing}");
            assert!(!is_negative(nothing, Two), "{nothing}");
        }
        for (value, text) in [
            (0.01, "+0.01"),
            (-0.01, "-0.01"),
            (12.5, "+12.50"),
            (-3.25, "-3.25"),
        ] {
            assert_eq!(signed(value, Two), text);
            assert!(!is_nothing(value, Two), "{value}");
            assert_eq!(is_negative(value, Two), value < 0.0, "{value}");
        }
        assert_eq!(unsigned(-1.5, Two), "-1.50");
        assert_eq!(unsigned(1.5, Two), "1.50");
    }

    /// The colour goes with the text: -0.04 is 0.0 with one decimal and -0.04 with two.
    #[test]
    fn one_decimal_has_its_own_nothing() {
        assert_eq!(signed(-0.04, One), "0.0");
        assert!(!is_negative(-0.04, One));
        assert!(is_negative(-0.04, Two));
        assert_eq!(signed(-0.06, One), "-0.1");
        assert_eq!(signed(2.0, One), "+2.0");
    }

    #[test]
    fn a_percentage_has_no_minus_before_zero() {
        for (share, decimals, shown) in [
            (-0.0, 0, "0%"),
            (-0.0, 1, "0.0%"),
            (-0.000_4, 1, "0.0%"),
            (-0.001, 1, "-0.1%"),
            (-0.25, 0, "-25%"),
            (0.005, 0, "0%"),
            (0.006, 0, "1%"),
            (1.6, 0, "160%"),
        ] {
            assert_eq!(percent(share, decimals), shown, "{share}");
        }
    }

    /// 23 to 28 December 2026 at 85 %, all booked: the half day is 3.485 h, which Harvest keeps as
    /// 3.49 or 3.48.
    #[test]
    fn a_fully_booked_range_with_a_half_day_shows_no_balance() {
        use crate::holidays::swiss_public_holidays;
        use crate::pensum::{Pensum, Percentage, WorkHours};
        use crate::time::Date;
        let day = |day| Date::new(2026, 12, day).unwrap();
        for percent in [0.85, 0.75, 0.55] {
            let hours = WorkHours {
                weekly: 41.0,
                pensum: Pensum::constant(Percentage::new(percent).unwrap()),
            };
            let expected = hours.expected(day(23), day(28), &swiss_public_holidays(2026));
            let half = hours.daily_hours(day(24)) / 2.0;
            for kept in [half + 0.005, half - 0.005] {
                let balance = hours.daily_hours(day(23)) * 2.0 + kept - expected;
                assert_eq!(signed(balance, Two), "0.00", "{percent}: {balance:e}");
                assert!(!is_negative(balance, Two));
            }
        }
    }

    #[test]
    fn hours_as_h_mm() {
        for (hours, shown) in [
            (0.0, "0:00"),
            (1.0, "1:00"),
            (8.0, "8:00"),
            (0.5, "0:30"),
            (2.5, "2:30"),
            (1.25, "1:15"),
            (1.75, "1:45"),
            (7.75, "7:45"),
            (0.1, "0:06"),
            (12.0, "12:00"),
            (100.5, "100:30"),
            (-2.5, "-2:30"),
            (-0.25, "-0:15"),
            (-8.0, "-8:00"),
        ] {
            assert_eq!(h_mm(hours), shown, "{hours}");
        }
    }

    #[test]
    fn what_is_shown_is_read_back() {
        let read = crate::typed::hours(&h_mm(2.5)).unwrap();
        assert!((read - 2.5).abs() < 1e-9);
    }

    #[test]
    fn each_month_has_its_names() {
        assert_eq!((month_name(1), month_abbr(1)), ("January", "Jan"));
        assert_eq!((month_name(5), month_abbr(9)), ("May", "Sep"));
        for other in [0, 12, 13] {
            assert_eq!(month_name(other), "December", "{other}");
        }
    }
}
