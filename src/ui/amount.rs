//! How a balance, a percentage and other amounts that can be negative are shown.

use super::{DANGER, SUCCESS};
use iced::Color;

/// The decimals an amount is shown with.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Decimals {
    Zero,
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
            Self::Zero => 0.5,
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
            Self::Zero => format!("{value:.0}"),
            Self::One => format!("{value:.1}"),
            Self::Two => format!("{value:.2}"),
        }
    }
}

/// `value` without a plus, and never as "-0.00".
pub(crate) fn unsigned(value: f64, decimals: Decimals) -> String {
    decimals.text(decimals.shown(value))
}

/// `value` with its sign, which 0 has none of.
pub(crate) fn signed(value: f64, decimals: Decimals) -> String {
    let shown = decimals.shown(value);
    let plus = if shown > 0.0 { "+" } else { "" };
    format!("{plus}{}", decimals.text(shown))
}

/// `share` of 1 in percent, never as "-0%".
pub(crate) fn percent(share: f64, decimals: Decimals) -> String {
    let text = decimals.text(share * 100.0);
    let is_zero = |rest: &&str| rest.bytes().all(|b| matches!(b, b'0' | b'.'));
    let text = text.strip_prefix('-').filter(is_zero).unwrap_or(&text);
    format!("{text}%")
}

/// Whether `value` is shown as 0.
pub(crate) fn is_nothing(value: f64, decimals: Decimals) -> bool {
    decimals.shown(value) == 0.0
}

/// Whether `value` is shown as less than 0.
pub(crate) fn is_negative(value: f64, decimals: Decimals) -> bool {
    decimals.shown(value) < 0.0
}

/// Red for what is shown as less than 0, else green.
pub(crate) fn balance_color(value: f64, decimals: Decimals) -> Color {
    if is_negative(value, decimals) {
        DANGER
    } else {
        SUCCESS
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decimals::{One, Two, Zero};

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
            assert_eq!(balance_color(nothing, Two), SUCCESS, "{nothing}");
        }
        for (value, text, color) in [
            (0.01, "+0.01", SUCCESS),
            (-0.01, "-0.01", DANGER),
            (12.5, "+12.50", SUCCESS),
            (-3.25, "-3.25", DANGER),
        ] {
            assert_eq!(signed(value, Two), text);
            assert!(!is_nothing(value, Two), "{value}");
            assert_eq!(balance_color(value, Two), color, "{value}");
        }
        assert_eq!(unsigned(-1.5, Two), "-1.50");
        assert_eq!(unsigned(1.5, Two), "1.50");
    }

    /// The colour goes with the text: -0.04 is 0.0 on the team page and -0.04 in the statistics.
    #[test]
    fn one_decimal_has_its_own_nothing() {
        assert_eq!(signed(-0.04, One), "0.0");
        assert_eq!(balance_color(-0.04, One), SUCCESS);
        assert_eq!(balance_color(-0.04, Two), DANGER);
        assert_eq!(signed(-0.06, One), "-0.1");
        assert_eq!(signed(2.0, One), "+2.0");
    }

    #[test]
    fn a_percentage_has_no_minus_before_zero() {
        for (share, decimals, shown) in [
            (-0.0, Zero, "0%"),
            (-0.0, One, "0.0%"),
            (-0.000_4, One, "0.0%"),
            (-0.001, One, "-0.1%"),
            (-0.25, Zero, "-25%"),
            (0.005, Zero, "0%"),
            (0.006, Zero, "1%"),
            (1.6, Zero, "160%"),
        ] {
            assert_eq!(percent(share, decimals), shown, "{share}");
        }
    }

    /// 23 to 28 December 2026 at 85 %, all booked: the half day is 3.485 h, which Harvest keeps as
    /// 3.49 or 3.48.
    #[test]
    fn a_fully_booked_range_with_a_half_day_shows_no_balance() {
        use easy_harvest_core::holidays::swiss_public_holidays;
        use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
        use easy_harvest_core::time::Date;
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
                assert_eq!(balance_color(balance, Two), SUCCESS);
            }
        }
    }
}
