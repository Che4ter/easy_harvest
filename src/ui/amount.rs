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
