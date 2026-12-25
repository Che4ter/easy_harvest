//! What somebody types into a form, read the same way in every form. Each form has its own limits.
//! Persisted files and Harvest have their own readers.

use crate::time::Date;

/// The first year with four digits.
const FOUR_DIGITS: i32 = 1000;

/// Why a text is not a day somebody means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DayError {
    /// It is no date.
    NotADay,
    /// Its year has less than four digits, so "1.5.25" is this day of the year 25.
    ShortYear(Date),
}

/// A day typed as `DD.MM.YYYY`.
///
/// # Errors
///
/// - [`DayError::NotADay`] when it is no such date.
/// - [`DayError::ShortYear`] when its year has less than four digits.
pub fn day(text: &str) -> Result<Date, DayError> {
    four_digits(Date::parse_swiss(text.trim()))
}

/// [`day`], or typed as `YYYY-MM-DD`.
///
/// # Errors
///
/// As [`day`].
pub fn day_or_iso(text: &str) -> Result<Date, DayError> {
    let text = text.trim();
    four_digits(Date::parse_swiss(text).or_else(|| Date::parse_iso(text)))
}

fn four_digits(date: Option<Date>) -> Result<Date, DayError> {
    let date = date.ok_or(DayError::NotADay)?;
    if date.year() < FOUR_DIGITS {
        return Err(DayError::ShortYear(date));
    }
    Ok(date)
}

/// What sets thousands apart: the straight and the curly apostrophe, and the thin and the
/// unbreakable spaces of Word and Excel.
const THOUSANDS: [char; 5] = ['\'', '\u{2019}', '\u{2009}', '\u{202f}', '\u{a0}'];

/// A number typed with a point or a comma, or copied from Word or Excel, which write a longer
/// minus and set thousands apart.
#[must_use]
pub fn number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".");
    let text = text.replace(['\u{2212}', '\u{2013}'], "-");
    if !text.contains(THOUSANDS) {
        return text.parse().ok();
    }
    let whole = text.split('.').next()?.trim_start_matches('-');
    let mut groups = whole.split(THOUSANDS);
    let first = groups.next()?.len();
    let are_thousands = (1..=3).contains(&first) && groups.all(|group| group.len() == 3);
    let number = text.replace(THOUSANDS, "").parse().ok();
    number.filter(|_| are_thousands)
}

/// Hours that are booked, as `H:MM` or as a [`number`]; `None` unless they are more than 0.
#[must_use]
pub fn hours(text: &str) -> Option<f64> {
    let hours = match text.split_once(':') {
        None => number(text)?,
        Some((hours, minutes)) => {
            let part = |part: &str| part.replace(',', ".").parse::<f64>().ok();
            let minutes = part(minutes.trim_end())?;
            if !(0.0..60.0).contains(&minutes) {
                return None;
            }
            part(hours.trim_start())? + minutes / 60.0
        }
    };
    (hours > 0.0 && hours.is_finite()).then_some(hours)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_can_be_copied_from_word_or_excel() {
        for (typed, expected) in [
            (" 12,5 ", 12.5),
            ("-4.5", -4.5),
            // The long minus and the dash that Word makes of it.
            ("\u{2212}4.5", -4.5),
            ("\u{2013}4,5", -4.5),
            ("1'000", 1000.0),
            ("-1\u{2019}000.5", -1000.5),
            ("1\u{2009}000", 1000.0),
            ("1\u{202f}000", 1000.0),
            ("1\u{a0}000", 1000.0),
            ("1'234'567", 1_234_567.0),
        ] {
            assert_eq!(number(typed), Some(expected), "{typed}");
        }
        // Not thousands: nobody knows what was meant.
        for typed in [
            "12'5", "'500", "1'0000", "1'", "4'-5", "1''000", "1000'000", "x", "",
        ] {
            assert_eq!(number(typed), None, "{typed}");
        }
    }

    #[test]
    fn hours_are_typed_with_a_colon_or_as_a_number() {
        for (typed, expected) in [
            ("2.5", 2.5),
            ("8", 8.0),
            ("0.25", 0.25),
            ("2,5", 2.5),
            ("7,75", 7.75),
            ("2:30", 2.5),
            ("1:15", 1.25),
            ("0:45", 0.75),
            ("8:00", 8.0),
            ("0:30", 0.5),
            ("0:15", 0.25),
            ("0:01", 1.0 / 60.0),
            ("  2.5  ", 2.5),
            (" 1:30 ", 1.5),
        ] {
            assert_eq!(hours(typed), Some(expected), "{typed}");
        }
    }

    #[test]
    fn a_day_has_four_digits_in_its_year_and_iso_only_where_it_is_asked_for() {
        let may = Date::new(2025, 5, 1).unwrap();
        let short = Date::new(25, 5, 1).unwrap();
        for typed in ["01.05.2025", " 1.5.2025 "] {
            assert_eq!(day(typed), Ok(may), "{typed}");
            assert_eq!(day_or_iso(typed), Ok(may), "{typed}");
        }
        assert_eq!(day_or_iso(" 2025-05-01 "), Ok(may));
        assert_eq!(day("2025-05-01"), Err(DayError::NotADay));
        assert_eq!(day("1.5.25"), Err(DayError::ShortYear(short)));
        assert_eq!(day_or_iso("25-05-01"), Err(DayError::ShortYear(short)));
        for typed in ["", "1.5.", "31.02.2025", "soon"] {
            assert_eq!(day_or_iso(typed), Err(DayError::NotADay), "{typed}");
        }
    }

    #[test]
    fn hours_of_nothing_or_less_and_what_is_no_number_are_refused() {
        for typed in [
            "0", "0.0", "-1", "0:00", "1:60", "1:99", "1:-5", "abc", "", "::", "1:2:3", "é:30",
            "1:é", "é", "1 :30", "1: 30",
        ] {
            assert_eq!(hours(typed), None, "{typed}");
        }
    }
}
