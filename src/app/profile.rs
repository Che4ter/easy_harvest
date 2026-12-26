//! The work profile in the settings form: numbers and the first work day as text and back.

use super::pensum::{
    HistoryBefore, HistorySaveError, OtherFiles, entry_mut, remove_before_start, stale_after,
};
use super::person::hours_at;
use super::settings::{ProfileError, parse_weekly_hours};
use super::settings_save::{SettingsSaveError, SettingsWrites};
use super::{EasyHarvest, Message, Person, Task, ValidatedProfile};
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::state::pensum_history::{PensumHistory, TypedVacation};
use easy_harvest_core::time::Date;
use easy_harvest_core::typed::{self, DayError};
use easy_harvest_store::StoreError;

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
    let percent = typed::number(text)?;
    let is_allowed = (1.0..=100.0).contains(&percent);
    Percentage::new(percent / 100.0).filter(|_| is_allowed)
}

/// Whether a typed date has a plausible year: "1.5.25" is a date in the year 25.
pub(super) fn is_plausible_year(date: Date) -> bool {
    PLAUSIBLE_YEARS.contains(&date.year())
}

/// A day typed as `DD.MM.YYYY`, `None` for an empty field.
///
/// # Errors
///
/// - [`ProfileError::FirstWorkDay`] when it is no such date.
/// - [`ProfileError::FirstWorkDayYear`] when its year has less than four digits.
pub(super) fn parse_day(text: &str) -> Result<Option<Date>, ProfileError> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    typed::day(text).map(Some).map_err(|error| match error {
        DayError::NotADay => ProfileError::FirstWorkDay,
        DayError::ShortYear(_) => ProfileError::FirstWorkDayYear,
    })
}

/// [`parse_day`] for a first work day.
///
/// # Errors
///
/// - Those of [`parse_day`], and [`ProfileError::FirstWorkDayRange`] when its year is not plausible.
pub(super) fn parse_first_work_day(text: &str) -> Result<Option<Date>, ProfileError> {
    let date = parse_day(text)?;
    if date.is_some_and(|date| !is_plausible_year(date)) {
        return Err(ProfileError::FirstWorkDayRange);
    }
    Ok(date)
}

/// `date`, unless it is more than a year away: nobody enters a start day that early.
///
/// # Errors
///
/// - [`ProfileError::TooFarAhead`] when it is more than a year after `today`.
pub(super) fn check_start_day(date: Date, today: Date) -> Result<Date, ProfileError> {
    let year_later = (today.year() + 1, today.month(), today.day());
    if (date.year(), date.month(), date.day()) > year_later {
        return Err(ProfileError::TooFarAhead);
    }
    Ok(date)
}

/// [`parse_first_work_day`] and [`check_start_day`] in one, for a form that shows one error.
///
/// # Errors
///
/// - Those of the two.
pub(super) fn parse_start_day(text: &str, today: Date) -> Result<Option<Date>, ProfileError> {
    parse_first_work_day(text)?
        .map(|date| check_start_day(date, today))
        .transpose()
}

/// Why a profile was not saved. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(super) enum ProfileSaveError {
    #[error(transparent)]
    History(#[from] HistorySaveError),
    #[error(transparent)]
    Settings(#[from] SettingsSaveError),
    /// The settings are not saved, and the history before them is: the caller takes it back.
    #[error("{source}")]
    Half {
        source: SettingsSaveError,
        before: HistoryBefore,
    },
}

impl ProfileSaveError {
    /// What went wrong in the data folder; `None` when nothing was tried there.
    pub(super) const fn in_folder(&self) -> Option<&StoreError> {
        match self {
            Self::History(HistorySaveError::Store(e))
            | Self::Settings(SettingsSaveError::Store(e))
            | Self::Half {
                source: SettingsSaveError::Store(e),
                ..
            } => Some(e),
            Self::History(HistorySaveError::Unusable(_))
            | Self::Settings(SettingsSaveError::Blocked)
            | Self::Half {
                source: SettingsSaveError::Blocked,
                ..
            } => None,
        }
    }
}

/// The saved profile in the inputs of its form.
struct ProfileTexts {
    weekly_hours: String,
    holidays: String,
    first_work_day: String,
}

/// The inputs of the profile form that differ from what is saved.
pub(super) struct UnsavedProfile {
    weekly_hours: Option<String>,
    holidays: Option<String>,
    first_work_day: Option<String>,
}

/// What a new profile changes in the pensum history.
pub(super) struct ProfileChange {
    /// Whose carryovers it makes wrong.
    affected: Vec<Person>,
    /// The history says nothing of the user yet.
    is_first: bool,
    first_pensum: Option<Percentage>,
    /// The typed days of a year, and whether they or its hours are others than before.
    typed: Option<(i32, TypedVacation, bool)>,
}

impl ProfileChange {
    fn needs_history(&self) -> bool {
        !self.affected.is_empty() || self.is_first || self.typed.is_some()
    }

    pub(super) fn apply(&self, history: &mut PensumHistory, files: OtherFiles<'_>) {
        if let (true, Some(start), Some(own)) = (
            self.is_first,
            self.first_pensum,
            entry_mut(history, Person::Own),
        ) {
            own.pensum.initial = start;
        }
        if let (Some((year, vacation, is_change)), Some(own)) =
            (&self.typed, entry_mut(history, Person::Own))
        {
            own.typed_vacation.insert(*year, *vacation);
            if *is_change {
                stale_after(history, Person::Own, *year, files);
            }
        }
        remove_before_start(history, Person::Own, files);
    }
}

impl EasyHarvest {
    /// The start day typed in the settings.
    ///
    /// # Errors
    ///
    /// - A [`ProfileError`] when it is wrong, or empty although one is stored: without it nothing
    ///   is carried into a new year.
    pub(super) fn typed_start_day(&self) -> Result<Option<Date>, ProfileError> {
        let day = parse_start_day(&self.settings_form.first_work_day_input, self.now.date())?;
        if day.is_none() && self.settings.first_work_day.is_some() {
            return Err(ProfileError::FirstWorkDay);
        }
        Ok(day)
    }

    /// The profile typed in the settings.
    ///
    /// # Errors
    ///
    /// - A [`ProfileError`] when a field is wrong.
    pub(super) fn typed_profile(&self) -> Result<ValidatedProfile, ProfileError> {
        let form = &self.settings_form;
        let mut profile = form.validate_profile()?;
        profile.first_work_day = self.typed_start_day()?;
        profile.weekly_hours = field_value(
            &form.weekly_hours_input,
            profile.weekly_hours,
            self.settings.total_weekly_hours,
        );
        profile.brought_along = self.carried_into_start(profile.first_work_day);
        Ok(profile)
    }

    /// [`Self::store_profile`] for somebody who uses the app. After any error the settings, the
    /// history and the copies for older versions are as before.
    ///
    /// # Errors
    ///
    /// As [`Self::store_profile`], without [`ProfileSaveError::Half`].
    pub(super) fn save_profile(
        &mut self,
        profile: &ValidatedProfile,
    ) -> Result<Task<Message>, ProfileSaveError> {
        let settings = self.settings.clone();
        let was_known = self.pensum.settings_known;
        let (source, before) = match self.store_profile(profile) {
            Err(ProfileSaveError::Half { source, before }) => (source, before),
            saved => return saved,
        };
        self.settings = settings;
        self.take_back(before);
        self.pensum.set_settings_known(was_known);
        self.copy_pensum_to_old_fields();
        Err(source.into())
    }

    /// Saves the profile, the pensum history first, and calculates the carryovers again that
    /// another first work day or full-time week makes wrong.
    ///
    /// # Errors
    ///
    /// - [`ProfileSaveError::History`] when the history has to change and cannot be saved; the
    ///   settings stay as they were.
    /// - [`ProfileSaveError::Settings`] when the settings must not be saved; nothing was changed.
    /// - [`ProfileSaveError::Half`] when the settings cannot be saved: the profile is in the
    ///   history and in memory, and the caller takes it back.
    pub(super) fn store_profile(
        &mut self,
        profile: &ValidatedProfile,
    ) -> Result<Task<Message>, ProfileSaveError> {
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return Err(SettingsSaveError::Blocked.into());
        }
        let before = self.settings.clone();
        let change = self.enter_profile(profile);
        let was_known = self.pensum.set_settings_known(true);
        let mut history_before = HistoryBefore::default();
        if change.needs_history() {
            let saved = self
                .by_user()
                .change_history_with_files(|history, files| change.apply(history, files));
            history_before = match saved {
                Ok(history_before) => history_before,
                Err(e) => {
                    self.settings = before;
                    self.pensum.set_settings_known(was_known);
                    return Err(e.into());
                }
            };
        }
        let changed = self.update_old_fields();
        if let Err(source) = self.save_settings() {
            return Err(ProfileSaveError::Half {
                source,
                before: history_before,
            });
        }
        if changed.team {
            self.save_team_or_warn();
        }
        if before.first_work_day != self.settings.first_work_day {
            self.forget_taken_over();
        }
        self.recompute_expected_hours();
        self.recompute_vacation_summary();
        let jobs = change
            .affected
            .into_iter()
            .map(|who| self.start_carryover_job(who));
        Ok(Task::batch(jobs.collect::<Vec<_>>()))
    }

    /// Puts `profile` into the settings in memory, and returns what it changes in the history.
    pub(super) fn enter_profile(&mut self, profile: &ValidatedProfile) -> ProfileChange {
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
        let brought_along = profile.brought_along.map(|typed| {
            let is_change = self.typed_before(typed.year) != Some(typed.carried());
            (typed, is_change)
        });
        if brought_along.is_some() && !affected.contains(&Person::Own) {
            affected.push(Person::Own);
        }
        self.settings.total_weekly_hours = profile.weekly_hours;
        self.settings.total_holiday_days_per_year = profile.holidays;
        self.settings.first_work_day = profile.first_work_day;
        if let Some(tasks) = &profile.vacation_task_ids {
            self.settings.holiday_task_ids.clone_from(tasks);
        }
        let is_first = self.has_no_own_pensum();
        // The days become hours with the week and the pensum that are saved with them.
        let hours = match profile.first_pensum {
            Some(first) if is_first => hours_at(profile.weekly_hours, first),
            _ => self.work_hours(Person::Own),
        };
        let typed = brought_along.map(|(typed, is_change)| {
            let (entry, vacation) = typed.entries(&hours);
            self.settings.carryover.insert(typed.year, entry);
            (typed.year, vacation, is_change)
        });
        ProfileChange {
            affected,
            is_first,
            first_pensum: profile.first_pensum,
            typed,
        }
    }

    /// Whether the history can be used and says nothing of the user yet.
    pub(super) fn has_no_own_pensum(&self) -> bool {
        self.has_usable_history() && self.person_pensum(Person::Own).is_none()
    }

    /// The saved profile as the settings form shows it.
    fn saved_profile(&self) -> ProfileTexts {
        ProfileTexts {
            weekly_hours: field_text(self.settings.total_weekly_hours),
            holidays: self.settings.total_holiday_days_per_year.to_string(),
            first_work_day: self.settings.first_work_day.map_or_default(Date::swiss),
        }
    }

    /// Shows the saved profile in the settings form.
    pub(super) fn fill_profile_form(&mut self) {
        let saved = self.saved_profile();
        let form = &mut self.settings_form;
        form.weekly_hours_input = saved.weekly_hours;
        form.holidays_input = saved.holidays;
        form.first_work_day_input = saved.first_work_day;
    }

    /// What is typed in the profile form and not saved, before another history fills the form.
    pub(super) fn unsaved_profile(&self) -> UnsavedProfile {
        let (form, saved) = (&self.settings_form, self.saved_profile());
        let typed = |text: &String, saved: String| (*text != saved).then(|| text.clone());
        UnsavedProfile {
            weekly_hours: typed(&form.weekly_hours_input, saved.weekly_hours),
            holidays: typed(&form.holidays_input, saved.holidays),
            first_work_day: typed(&form.first_work_day_input, saved.first_work_day),
        }
    }

    /// Whether the profile form says something else than what is saved.
    pub(super) fn is_profile_typed(&self) -> bool {
        self.typed_fields().contains(&true)
    }

    /// The same for the week, the days and the start day.
    pub(super) fn typed_fields(&self) -> [bool; 3] {
        let (typed, saved) = (self.unsaved_profile(), &self.settings);
        let week = |text: String| parse_weekly_hours(&text) != Some(saved.total_weekly_hours);
        let days = |text: String| text.trim().parse() != Ok(saved.total_holiday_days_per_year);
        let day = |text: String| parse_first_work_day(&text).ok() != Some(saved.first_work_day);
        [
            typed.weekly_hours.is_some_and(week),
            typed.holidays.is_some_and(days),
            typed.first_work_day.is_some_and(day),
        ]
    }

    /// Shows what another computer changed in the saved profile, but not in a field that
    /// `was_typed` before.
    pub(super) fn follow_profile(&mut self, was_typed: [bool; 3]) {
        let is_other = self.typed_fields();
        let saved = self.saved_profile();
        let form = &mut self.settings_form;
        let fields = [
            (&mut form.weekly_hours_input, saved.weekly_hours),
            (&mut form.holidays_input, saved.holidays),
            (&mut form.first_work_day_input, saved.first_work_day),
        ];
        for ((input, text), (was_typed, is_other)) in
            fields.into_iter().zip(was_typed.into_iter().zip(is_other))
        {
            if is_other && !was_typed {
                *input = text;
            }
        }
    }

    /// Puts what was `typed` back.
    pub(super) fn keep_unsaved_profile(&mut self, typed: UnsavedProfile) {
        let form = &mut self.settings_form;
        for (typed, input) in [
            (typed.weekly_hours, &mut form.weekly_hours_input),
            (typed.holidays, &mut form.holidays_input),
            (typed.first_work_day, &mut form.first_work_day_input),
        ] {
            if let Some(typed) = typed {
                *input = typed;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tests::team_member;
    use crate::app::{Clock, SettingsMsg, TeamMsg};
    use easy_harvest_core::state::pensum_history::ComputedCarryover;
    use easy_harvest_core::time::Timestamp;

    #[test]
    fn a_first_work_day_needs_a_year_with_four_digits() {
        for text in ["1.5.25", "01.05.0025"] {
            let err = parse_first_work_day(text).unwrap_err();
            assert_eq!(
                err.to_string(),
                "Write the year with four digits, for example 01.05.2025."
            );
        }
        for text in ["01.07.1900", "01.05.2101"] {
            let err = parse_first_work_day(text).unwrap_err();
            assert_eq!(err.to_string(), "Enter a year from 1950 to 2100.");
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

    const TOO_FAR: &str = "This day is more than a year away. Check the year.";

    /// The app on 23.12.2026, with Chell in the team.
    fn app(dir: &std::path::Path) -> EasyHarvest {
        let mut app = EasyHarvest::test_instance(dir);
        app.clock = Clock::Fixed(Timestamp::from_unix_seconds(1_798_027_200).unwrap());
        app.refresh_now();
        assert_eq!(app.now.date(), Date::new(2026, 12, 23).unwrap());
        app.team_settings.members = vec![team_member(17, "Chell")];
        app.fill_profile_form();
        app
    }

    /// Saves `day` for `who`; what the page says about it and the day in use afterwards.
    fn save_start(app: &mut EasyHarvest, who: Person, day: &str) -> (Option<String>, Option<Date>) {
        match who {
            Person::Own => {
                app.settings_form.first_work_day_input = day.into();
                app.settings_form.profile_error = None;
                drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
                let error = app.settings_form.profile_error.clone();
                (error, app.settings.first_work_day)
            }
            Person::Member(id) => {
                app.team.first_work_day_inputs.insert(id, day.into());
                app.notices.clear();
                drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(id))));
                let start = app.team_settings.members[0].first_work_day;
                let line = app.notices.text();
                let what = "The day was not saved: ";
                (line.map(|line| line.replace(what, "")), start)
            }
        }
    }

    #[test]
    fn a_start_day_can_be_a_year_ahead_and_no_more() {
        let day = |y, m, d| Date::new(y, m, d).unwrap();
        for (today, last) in [
            (day(2026, 12, 23), day(2027, 12, 23)),
            // The next year has no 29 February.
            (day(2028, 2, 29), day(2029, 2, 28)),
        ] {
            assert_eq!(check_start_day(last, today).unwrap(), last);
            let next = last.add_days(1).unwrap();
            let error = check_start_day(next, today).unwrap_err();
            assert_eq!(error.to_string(), TOO_FAR);
        }
    }

    #[test]
    fn a_start_day_too_far_ahead_is_not_saved() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        for who in [Person::Own, Person::Member(17)] {
            let last = Date::new(2027, 12, 23);
            assert_eq!(save_start(&mut app, who, "23.12.2027"), (None, last));
            for day in ["24.12.2027", "01.07.2062"] {
                let shown = save_start(&mut app, who, day);
                assert_eq!(shown, (Some(TOO_FAR.into()), last), "{who:?} {day}");
            }
        }
    }

    #[test]
    fn a_known_start_day_cannot_be_emptied() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        assert_eq!(save_start(&mut app, Person::Own, ""), (None, None));
        let start = Date::new(2026, 7, 1);
        assert_eq!(
            save_start(&mut app, Person::Own, "01.07.2026"),
            (None, start)
        );
        let refused = Some("Enter the day like 01.07.2026.".to_owned());
        for text in ["", "  ", "soon"] {
            let shown = save_start(&mut app, Person::Own, text);
            assert_eq!(shown, (refused.clone(), start), "{text:?}");
        }
    }

    /// Results of later years were calculated with what was there before.
    #[test]
    fn other_typed_days_let_the_years_after_them_be_calculated_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.fill_profile_form();
        let result = ComputedCarryover {
            vacation_days: 1.0,
            overtime_hours: 1.0,
            adopted: true,
            vacation_days_per_year: None,
            stale: false,
            calculated_with: None,
        };
        for (days, is_stale) in [(3.0, true), (3.0, false), (4.0, true)] {
            let mut profile = app.settings_form.validate_profile().unwrap();
            profile.brought_along = Some(crate::app::carryover_form::BroughtAlong {
                year: 2025,
                overtime_hours: 12.5,
                vacation_days: days,
            });
            let change = app.enter_profile(&profile);
            app.change_history_with_files(|history, files| {
                let own = entry_mut(history, Person::Own).unwrap();
                own.carryover = [2025, 2026].map(|into| (into, result.clone())).into();
                change.apply(history, files);
                let own = entry_mut(history, Person::Own).unwrap();
                let stale = own.carryover.values().map(|result| result.stale);
                assert_eq!(stale.collect::<Vec<_>>(), [false, is_stale], "{days}");
            })
            .unwrap();
        }
    }

    /// What was taken over behind the next typed carryover has nothing to do with this one.
    #[test]
    fn a_typed_carryover_leaves_what_is_behind_the_next_typed_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path());
        app.settings.first_work_day = Date::new(2023, 1, 1);
        let entry = easy_harvest_core::holidays::YearCarryover {
            is_user_defined: true,
            ..Default::default()
        };
        app.settings.carryover.insert(2025, entry);
        let result = ComputedCarryover {
            vacation_days: 1.0,
            overtime_hours: 1.0,
            adopted: true,
            vacation_days_per_year: None,
            stale: false,
            calculated_with: None,
        };
        let days = TypedVacation {
            vacation_days: 3.0,
            holiday_hours: 24.0,
            overtime_hours: None,
        };
        app.change_history(|history| {
            let own = entry_mut(history, Person::Own).unwrap();
            for into in 2023..=2026 {
                own.carryover.insert(into, result.clone());
            }
        })
        .unwrap();
        let profile = ProfileChange {
            affected: Vec::new(),
            is_first: false,
            first_pensum: None,
            typed: Some((2023, days, true)),
        };
        app.change_history_with_files(|history, files| profile.apply(history, files))
            .unwrap();
        let own = app.person_pensum(Person::Own).unwrap();
        let stale = own.carryover.iter().filter(|(_, result)| result.stale);
        assert_eq!(
            stale.map(|(into, _)| *into).collect::<Vec<_>>(),
            [2024, 2025]
        );
    }
}
