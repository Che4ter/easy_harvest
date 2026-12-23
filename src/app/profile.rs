//! The work profile in the settings form: numbers and the first work day as text and back.

use super::pensum::{HistorySaveError, entry_mut, mark_outdated};
use super::settings::ProfileError;
use super::settings_save::{SettingsSaveError, SettingsWrites};
use super::{EasyHarvest, Message, Person, Task, ValidatedProfile};
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::time::Date;

/// Decimals of a number field, and of the full-time week computed from two of them. Enough that
/// every whole percentage gives the exact hours back.
const DECIMALS: i32 = 4;

/// The years a typed first work day, pensum change or extra vacation day can be in; anything else
/// is a typing error.
pub(super) const PLAUSIBLE_YEARS: std::ops::RangeInclusive<i32> = 1950..=2100;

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

/// A pensum typed in percent, with a point or a comma; `None` unless it is 1 to 100.
pub(super) fn parse_percentage(text: &str) -> Option<Percentage> {
    let percent: f64 = text.trim().replace(',', ".").parse().ok()?;
    let is_allowed = (1.0..=100.0).contains(&percent);
    Percentage::new(percent / 100.0).filter(|_| is_allowed)
}

/// `v` without the noise of a division, to the digits a number field shows.
pub(super) fn rounded(v: f64) -> f64 {
    let scale = 10_f64.powi(DECIMALS);
    (v * scale).round() / scale
}

/// Whether a typed date has a plausible year: "1.5.25" is a date in the year 25.
pub(super) fn is_plausible_year(date: Date) -> bool {
    PLAUSIBLE_YEARS.contains(&date.year())
}

/// The first work day typed as `DD.MM.YYYY`, `None` for an empty field.
///
/// # Errors
///
/// - [`ProfileError::FirstWorkDay`] when it is no such date.
/// - [`ProfileError::FirstWorkDayYear`] when its year is not plausible.
pub(super) fn parse_first_work_day(text: &str) -> Result<Option<Date>, ProfileError> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let date = Date::parse_swiss(text).ok_or(ProfileError::FirstWorkDay)?;
    if !is_plausible_year(date) {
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

/// The saved profile in the inputs of its form.
struct ProfileTexts {
    weekly_hours: String,
    holidays: String,
    first_work_day: String,
}

/// The inputs of the profile form that differ from what is saved, and the pensum they were typed
/// at.
pub(super) struct TypedProfile {
    pensum: Percentage,
    weekly_hours: Option<String>,
    holidays: Option<String>,
    first_work_day: Option<String>,
}

impl EasyHarvest {
    /// Saves the profile, the pensum history first, and calculates the carryovers again that
    /// another first work day or full-time week makes wrong.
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
        let has_new_start = self.settings.first_work_day != profile.first_work_day;
        let has_new_week =
            self.settings.total_weekly_hours.to_bits() != profile.weekly_hours.to_bits();
        let mut affected = Vec::new();
        if has_new_start || has_new_week {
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
        let is_first = self.has_no_own_pensum();
        let needs_history = !affected.is_empty() || is_first;
        if needs_history {
            let (settings, team) = (self.settings.clone(), self.team_settings.clone());
            let saved = self.change_history(|history| {
                if let (true, Some(start), Some(own)) = (
                    is_first,
                    profile.first_pensum,
                    entry_mut(history, Person::Own),
                ) {
                    own.pensum.initial = start;
                }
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

    /// Whether the history can be used and says nothing of the user yet.
    pub(super) fn has_no_own_pensum(&self) -> bool {
        self.has_usable_history() && self.person_pensum(Person::Own).is_none()
    }

    /// The saved profile as the settings form shows it, or the wizard on its profile step.
    fn saved_profile(&self) -> ProfileTexts {
        let hours = self.work_hours(Person::Own);
        // The wizard asks for the hours at the pensum, the settings for the full-time week.
        let weekly = if self.wizard_step == 2 {
            hours.weekly_hours(self.now.date())
        } else {
            hours.weekly
        };
        ProfileTexts {
            weekly_hours: field_text(weekly),
            holidays: self.settings.total_holiday_days_per_year.to_string(),
            first_work_day: self.settings.first_work_day.map_or_default(Date::swiss),
        }
    }

    /// Shows the saved profile in the settings form, or in the wizard on its profile step.
    pub(super) fn fill_profile_form(&mut self) {
        let percentage = percentage_text(self.pensum_today(Person::Own));
        let saved = self.saved_profile();
        let form = &mut self.settings_form;
        form.wizard_hours_manual = false;
        form.percentage_input = percentage;
        form.weekly_hours_input = saved.weekly_hours;
        form.holidays_input = saved.holidays;
        form.first_work_day_input = saved.first_work_day;
    }

    /// What is typed in the profile form and not saved, before another history fills the form.
    pub(super) fn typed_profile(&self) -> TypedProfile {
        let (form, saved) = (&self.settings_form, self.saved_profile());
        let typed = |text: &String, saved: String| (*text != saved).then(|| text.clone());
        TypedProfile {
            pensum: self.pensum_today(Person::Own),
            weekly_hours: typed(&form.weekly_hours_input, saved.weekly_hours),
            holidays: typed(&form.holidays_input, saved.holidays),
            first_work_day: typed(&form.first_work_day_input, saved.first_work_day),
        }
    }

    /// Puts what was `typed` back. Hours typed in the wizard for another pensum would mean another
    /// full-time week, so there the form says that they are replaced.
    pub(super) fn keep_typed_profile(&mut self, typed: TypedProfile) {
        let pensum = self.pensum_today(Person::Own);
        let is_for_other = self.wizard_step == 2 && pensum != typed.pensum;
        let form = &mut self.settings_form;
        if let Some(holidays) = typed.holidays {
            form.holidays_input = holidays;
        }
        if let Some(first_work_day) = typed.first_work_day {
            form.first_work_day_input = first_work_day;
        }
        match typed.weekly_hours {
            Some(hours) if is_for_other => {
                form.profile_error = Some(format!(
                    "Your pensum is {}%, not {}%. Check the weekly hours: {hours} was replaced by {}.",
                    percentage_text(pensum),
                    percentage_text(typed.pensum),
                    form.weekly_hours_input,
                ));
            }
            Some(hours) => {
                form.weekly_hours_input = hours;
                form.wizard_hours_manual = true;
            }
            None => {}
        }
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
