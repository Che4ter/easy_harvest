//! The colour of an amount that can be negative. How it is written says
//! [`easy_harvest_core::show`].

use super::theme::{DANGER, SUCCESS};
use easy_harvest_core::show::{Decimals, is_negative};
use iced::Color;

/// Red for what is shown as less than 0, else green.
pub(crate) fn balance_color(value: f64, decimals: Decimals) -> Color {
    if is_negative(value, decimals) {
        DANGER
    } else {
        SUCCESS
    }
}

/// `days` in words: "½ day".
pub(crate) fn days_in_words(days: f64) -> String {
    if (days - 1.0).abs() < 0.02 {
        "1 day".to_owned()
    } else if (days - 0.5).abs() < 0.02 {
        "½ day".to_owned()
    } else {
        format!("{days:.2} days")
    }
}

/// [`days_in_words`] with their hours: "½ day  (4.10h)".
pub(crate) fn days_with_hours(days: f64, hours: f64) -> String {
    format!("{}  ({hours:.2}h)", days_in_words(days))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Decimals::{One, Two};

    /// The colour goes with the text: -0.04 is 0.0 with one decimal and -0.04 with two.
    #[test]
    fn the_colour_follows_what_is_shown() {
        for (value, decimals, color) in [
            (-0.0, Two, SUCCESS),
            (-0.005, Two, SUCCESS),
            (0.01, Two, SUCCESS),
            (-0.01, Two, DANGER),
            (-0.04, One, SUCCESS),
            (-0.04, Two, DANGER),
        ] {
            assert_eq!(balance_color(value, decimals), color, "{value}");
        }
    }
}
