//! The work profile in the settings form: numbers and the first work day as text and back.

use super::pensum::{HistorySaveError, mark_outdated, old_percentage, set_in_force};
use super::settings::ProfileError;
use super::settings_save::{SettingsSaveError, SettingsWrites};
use super::{EasyHarvest, Message, Person, Task, ValidatedProfile};
use easy_harvest_core::pensum::Percentage;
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

/// A pensum as the percentage fields show it.
pub(crate) fn percentage_text(pensum: Percentage) -> String {
    field_text(pensum.share() * 100.0)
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

/// Why a profile was not saved. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(super) enum ProfileSaveError {
    #[error(transparent)]
    History(#[from] HistorySaveError),
    #[error(transparent)]
    Settings(#[from] SettingsSaveError),
}

impl EasyHarvest {
    /// The share behind a percentage field: the pensum in force while the field still shows
    /// it, because the field shows fewer digits, otherwise the `typed` one.
    pub(super) fn own_percentage_value(&self, text: &str, typed: f64) -> f64 {
        let in_force = self.pensum_today(Person::Own);
        if text.trim() == percentage_text(in_force) {
            in_force.share()
        } else {
            typed
        }
    }

    /// Saves the profile, the pensum history first, and calculates the carryovers again that
    /// another pensum, first work day or full-time week makes wrong.
    ///
    /// # Errors
    ///
    /// - [`ProfileSaveError::History`] when the history has to change and cannot be saved; the
    ///   settings stay as they were.
    /// - [`ProfileSaveError::Settings`] when the settings cannot be saved.
    pub(super) fn store_profile(
        &mut self,
        profile: &ValidatedProfile,
    ) -> Result<Task<Message>, ProfileSaveError> {
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return Err(SettingsSaveError::Blocked.into());
        }
        let today = self.now.date();
        let percentage = old_percentage(profile.percentage);
        let has_new_start = self.settings.first_work_day != profile.first_work_day;
        let has_new_week =
            self.settings.total_weekly_hours.to_bits() != profile.weekly_hours.to_bits();
        let mut affected = Vec::new();
        if has_new_start || has_new_week || self.pensum_today(Person::Own) != percentage {
            affected.push(Person::Own);
        }
        // Every member's stored carryover was calculated with the lead's full-time week.
        if has_new_week && self.settings.team_lead_mode {
            let members = self.team_settings.members.iter();
            affected.extend(members.map(|m| Person::Member(m.harvest_user_id)));
        }

        let before = self.settings.clone();
        self.settings.total_weekly_hours = profile.weekly_hours;
        self.settings.total_holiday_days_per_year = profile.holidays;
        self.settings.first_work_day = profile.first_work_day;
        let was_known = self.pensum.set_settings_known(true);
        let needs_history = !affected.is_empty()
            || (self.has_usable_history() && self.person_pensum(Person::Own).is_none());
        if needs_history {
            let (settings, team) = (self.settings.clone(), self.team_settings.clone());
            let saved = self.change_history(|history| {
                set_in_force(history, Person::Own, percentage, today);
                for &who in &affected {
                    mark_outdated(history, who, &settings, &team);
                }
            });
            if let Err(e) = saved {
                self.settings = before;
                self.pensum.set_settings_known(was_known);
                return Err(e.into());
            }
        }
        let changed = self.update_old_fields();
        let saved = self.save_settings();
        if changed.team {
            self.save_team_or_warn();
        }
        saved?;
        self.recompute_expected_hours();
        self.recompute_vacation_summary();
        let jobs = affected
            .into_iter()
            .map(|who| self.start_carryover_job(who));
        Ok(Task::batch(jobs.collect::<Vec<_>>()))
    }

    /// Shows the saved profile in the settings form.
    pub(super) fn fill_profile_form(&mut self) {
        let percentage = percentage_text(self.pensum_today(Person::Own));
        let form = &mut self.settings_form;
        form.weekly_hours_input = field_text(self.settings.total_weekly_hours);
        form.percentage_input = percentage;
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
