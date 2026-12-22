//! The work profile in the settings form: numbers and the first work day as text and back.

use super::EasyHarvest;
use super::settings::ProfileError;
use easy_harvest_core::time::Date;

/// Decimals of a number field, and of the full-time week computed from two of them. Enough that
/// every whole percentage gives the exact hours back.
const DECIMALS: i32 = 4;

/// The years a first work day can be in; anything else is a typing error.
const FIRST_WORK_DAY_YEARS: std::ops::RangeInclusive<i32> = 1950..=2100;

/// `v` as a number field shows it: at most four decimals, without trailing zeros.
pub(super) fn field_text(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The value behind a number field: `stored` while the field still shows it, because the field
/// shows fewer digits, otherwise the `typed` one.
pub(super) fn field_value(text: &str, typed: f64, stored: f64) -> f64 {
    if text.trim() == field_text(stored) {
        stored
    } else {
        typed
    }
}

/// `v` without the noise of a division, to the digits a number field shows.
pub(super) fn rounded(v: f64) -> f64 {
    let scale = 10_f64.powi(DECIMALS);
    (v * scale).round() / scale
}

/// The first work day typed as `DD.MM.YYYY`, `None` for an empty field.
///
/// # Errors
///
/// - [`ProfileError::FirstWorkDay`] when it is no such date.
/// - [`ProfileError::FirstWorkDayYear`] when its year is not one of [`FIRST_WORK_DAY_YEARS`]: "1.5.25" is a date in the year 25.
pub(super) fn parse_first_work_day(text: &str) -> Result<Option<Date>, ProfileError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let date = Date::parse_swiss(text).ok_or(ProfileError::FirstWorkDay)?;
    if !FIRST_WORK_DAY_YEARS.contains(&date.year()) {
        return Err(ProfileError::FirstWorkDayYear);
    }
    Ok(Some(date))
}

impl EasyHarvest {
    /// Shows the saved profile in the settings form.
    pub(super) fn fill_profile_form(&mut self) {
        let form = &mut self.settings_form;
        form.weekly_hours_input = field_text(self.settings.total_weekly_hours);
        form.percentage_input = field_text(self.settings.work_percentage * 100.0);
        form.holidays_input = self.settings.total_holiday_days_per_year.to_string();
        form.first_work_day_input = self.settings.first_work_day.map_or_default(Date::swiss);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_work_day_needs_a_year_with_four_digits() {
        for text in ["1.5.25", "01.05.0025", "01.05.2101"] {
            let err = parse_first_work_day(text).unwrap_err();
            assert_eq!(
                err.to_string(),
                "Write the year of the first work day with four digits, for example 01.05.2025"
            );
        }
        assert_eq!(
            parse_first_work_day(" 1.5.2025 ").unwrap(),
            Date::new(2025, 5, 1)
        );
        assert_eq!(parse_first_work_day("").unwrap(), None);
        assert!(matches!(
            parse_first_work_day("soon"),
            Err(ProfileError::FirstWorkDay)
        ));
    }

    #[test]
    fn a_field_shows_up_to_four_decimals_and_keeps_an_untouched_value() {
        assert_eq!(field_text(41.0), "41");
        assert_eq!(field_text(41.0 * 0.75), "30.75");
        let stored = 41.0 / 3.0;
        assert_eq!(field_text(stored), "13.6667");
        assert_eq!(field_value("13.6667", 13.6667, stored), stored);
        assert_eq!(field_value("14", 14.0, stored), 14.0);
    }
}
