//! The work profile in the settings form: numbers and the first work day as text and back.

use super::late_booking::SharedSetting;
use super::pensum::{Changer, FactsSaveError, imported_user};
use super::settings::{ProfileError, parse_weekly_hours};
use super::settings_save::SettingsSaveError;
use super::setup::FiguresOf;
use super::stores::note_not_taken_over;
use super::{EasyHarvest, Person, ValidatedProfile};
use easy_harvest_core::pensum::{Pensum, Percentage};
use easy_harvest_core::state::employment::{DaysPerYear, Employment};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::time::Date;
use easy_harvest_core::typed::{self, DayError};
use easy_harvest_store::StoreError;
use std::collections::BTreeMap;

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

/// Why a profile was not saved, or not all of it. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(super) enum ProfileSaveError {
    #[error(transparent)]
    Facts(#[from] FactsSaveError),
    /// The facts, which are saved first by somebody who uses the app, are saved then.
    #[error(transparent)]
    Settings(#[from] SettingsSaveError),
}

impl ProfileSaveError {
    /// What went wrong in the data folder; `None` when nothing was tried there.
    pub(super) const fn in_folder(&self) -> Option<&StoreError> {
        match self {
            Self::Facts(FactsSaveError::Store(e)) | Self::Settings(SettingsSaveError::Store(e)) => {
                Some(e)
            }
            Self::Facts(
                FactsSaveError::Unusable(_)
                | FactsSaveError::Damaged
                | FactsSaveError::NobodyKnown
                | FactsSaveError::NoEntry(_),
            )
            | Self::Settings(SettingsSaveError::Blocked) => None,
        }
    }
}

/// What is known when somebody confirms their profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KnownFacts {
    /// Only what the settings say, so the profile has the pensum too.
    Imported,
    Theirs,
    /// Found by the first setup in a folder without settings: the pages show the pensum and ask for
    /// the rest.
    Found,
    OfAnother,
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

impl ValidatedProfile {
    /// Puts what is no fact of the user into the settings.
    pub(super) fn put_into(&self, settings: &mut Settings) {
        settings.total_weekly_hours = self.weekly_hours;
        if let Some(tasks) = &self.vacation_task_ids {
            settings.holiday_task_ids.clone_from(tasks);
        }
    }

    /// Puts what is a fact of the user into `facts`, of which `known` says what they are.
    fn put_into_facts(&self, facts: &mut Employment, known: KnownFacts, today: Date) {
        match known {
            KnownFacts::Imported => {
                if let Some(pensum) = self.first_pensum {
                    facts.pensum = Pensum::constant(pensum);
                }
            }
            KnownFacts::Found => {
                // The pages have shown the pensum with its changes and the extra days, and nobody
                // has said that they are of somebody else.
                facts.first_work_day = None;
                facts.figures.clear();
            }
            KnownFacts::OfAnother if self.first_work_day.is_some() => {
                // The page has shown the pensum of today, unless it asked for one.
                let shown = facts.pensum.at(today);
                *facts = Employment {
                    first_work_day: None,
                    pensum: Pensum::constant(self.first_pensum.unwrap_or(shown)),
                    vacation_days_per_year: DaysPerYear::constant(self.holidays),
                    extra_vacation: ExtraVacationDays::default(),
                    figures: BTreeMap::new(),
                };
            }
            KnownFacts::OfAnother | KnownFacts::Theirs => {}
        }
        if let Some(left) = self.brought_along {
            facts.figures.insert(left.year, left.figure());
        }
        if let Some(day) = self.first_work_day {
            facts.enter_first_work_day(day, self.carried);
        }
        let this_year = today.year();
        let days = &mut facts.vacation_days_per_year;
        if days.of_year(this_year) != self.holidays {
            let first_year = facts.first_work_day.map(Date::year);
            days.enter(this_year, self.holidays, first_year);
        }
    }

    /// Whether [`Self::put_into`] changes `settings`.
    fn changes(&self, settings: &Settings) -> bool {
        let mut next = settings.clone();
        self.put_into(&mut next);
        next.total_weekly_hours.to_bits() != settings.total_weekly_hours.to_bits()
            || next.holiday_task_ids != settings.holiday_task_ids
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
        if day.is_none() && self.first_work_day(Person::Own).is_some() {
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
        let start = profile.first_work_day;
        profile.carried = start.and_then(|day| self.known_into(day.year()));
        Ok(profile)
    }

    /// The facts of the user with what `profile` says; `None` while they cannot be used.
    pub(super) fn facts_with(&self, profile: &ValidatedProfile) -> Option<Employment> {
        let mut known = self.own_or_imported()?;
        profile.put_into_facts(&mut known, self.known_facts(), self.now.date());
        Some(known)
    }

    fn known_facts(&self) -> KnownFacts {
        if self.has_no_own_pensum() {
            KnownFacts::Imported
        } else if self.is_first_setup() {
            KnownFacts::Found
        } else if self.has_figures_of_another() {
            KnownFacts::OfAnother
        } else {
            KnownFacts::Theirs
        }
    }

    /// Saves the profile of somebody who uses the app: the facts first, then the settings. The banner
    /// says which figures do not count what is new.
    ///
    /// # Errors
    ///
    /// What was saved before the error stays, and the next try saves the rest:
    ///
    /// - [`ProfileSaveError::Facts`] when nothing was saved, as [`Self::change_facts`].
    /// - [`ProfileSaveError::Settings`] when only the settings were not saved.
    pub(super) fn save_profile(
        &mut self,
        profile: &ValidatedProfile,
    ) -> Result<(), ProfileSaveError> {
        if !self.pensum.settings_known {
            return self.save_profile_anew(profile);
        }
        let start_before = self.first_work_day(Person::Own);
        self.save_profile_facts(profile)?;
        self.drop_outdated_follow_ups();
        let start = self.first_work_day(Person::Own);
        if let Some(day) = start.filter(|_| start != start_before) {
            self.note_not_counted(Person::Own, day.year()..=day.year());
        }
        self.save_profile_settings(profile)?;
        Ok(())
    }

    fn save_profile_facts(&mut self, profile: &ValidatedProfile) -> Result<(), FactsSaveError> {
        // Before it is asked what they are: another computer can have entered them meanwhile.
        self.facts_before_save(Changer::User)?;
        let is_of_another = self.has_figures_of_another() && profile.first_work_day.is_some();
        if is_of_another {
            // The other person can come back.
            self.keep_facts_of_before()?;
        }
        let (known, today) = (self.known_facts(), self.now.date());
        self.change_facts(Person::Own, |facts| {
            profile.put_into_facts(facts, known, today);
        })?;
        if is_of_another {
            self.set_figures_of(FiguresOf::User);
        }
        Ok(())
    }

    /// Saves the full-time week and the vacation tasks, when they are new.
    fn save_profile_settings(
        &mut self,
        profile: &ValidatedProfile,
    ) -> Result<(), SettingsSaveError> {
        if !profile.changes(&self.settings) {
            return Ok(());
        }
        let before = self.settings.clone();
        self.change_settings(Changer::User, |settings| profile.put_into(settings))?;
        self.recompute_expected_hours();
        self.drop_outdated_follow_ups();
        let now = &self.settings;
        let has_new_week = before.total_weekly_hours.to_bits() != now.total_weekly_hours.to_bits();
        let has_new_tasks = before.holiday_task_ids != now.holiday_task_ids;
        if has_new_week {
            self.note_shared_not_counted(SharedSetting::FullTimeWeek);
        }
        if has_new_tasks {
            self.note_shared_not_counted(SharedSetting::VacationTasks);
        }
        Ok(())
    }

    /// Saves the profile while the settings are defaults in place of a damaged file: from now on they
    /// are those of the user. The settings come first, because without them nobody is imported.
    fn save_profile_anew(&mut self, profile: &ValidatedProfile) -> Result<(), ProfileSaveError> {
        note_not_taken_over(self.take_over_facts());
        let own = match &self.pensum.facts {
            Ok(facts) => facts.own.clone(),
            Err(problem) => return Err(FactsSaveError::Unusable(problem.clone()).into()),
        };
        let known = own
            .as_ref()
            .map_or(KnownFacts::Imported, |_| KnownFacts::Theirs);
        let mut facts = own.unwrap_or_else(|| imported_user(&self.settings));
        let today = self.now.date();
        profile.put_into_facts(&mut facts, known, today);
        self.change_settings(Changer::User, |settings| {
            profile.put_into(settings);
            settings.fill_old_fields(&facts, today);
        })?;
        let banner = self.pensum.banner();
        self.pensum.know_settings();
        self.follow_banner(banner);
        self.save_facts(Changer::User, |all| match (known, &mut all.own) {
            (KnownFacts::Theirs, Some(own)) => profile.put_into_facts(own, known, today),
            (_, own) => *own = Some(facts),
        })?;
        // This version has just written the settings, so they lack the mark.
        self.pensum.is_new_file = true;
        self.follow_older_version();
        Ok(())
    }

    /// Whether the facts can be used and says nothing of the user yet.
    pub(super) fn has_no_own_pensum(&self) -> bool {
        self.has_usable_facts() && self.facts_of(Person::Own).is_none()
    }

    /// The vacation days a year and the start day as they are saved, also while another file cannot
    /// be used; `None` while nobody knows them.
    fn saved_facts(&self) -> Option<(u32, Option<Date>)> {
        let facts = self.pensum.facts.as_ref().ok()?;
        let own = facts.own.clone();
        let own = own.unwrap_or_else(|| imported_user(&self.settings));
        let days = own.vacation_days_per_year.of_year(self.now.date().year());
        Some((days, own.first_work_day))
    }

    /// The saved profile as the settings form shows it.
    fn saved_profile(&self) -> ProfileTexts {
        let facts = self.saved_facts();
        let first_work_day = facts.and_then(|(_, first)| first);
        ProfileTexts {
            weekly_hours: field_text(self.settings.total_weekly_hours),
            holidays: facts.map_or_default(|(days, _)| days.to_string()),
            first_work_day: first_work_day.map_or_default(Date::swiss),
        }
    }

    /// Shows the saved profile in the settings form.
    pub(super) fn fill_profile_form(&mut self) {
        let saved = self.saved_profile();
        let form = &mut self.settings_form;
        form.weekly_hours_input = saved.weekly_hours;
        form.holidays_input = saved.holidays;
        form.first_work_day_input = saved.first_work_day;
        self.fill_unknown_work();
    }

    /// What is typed in the profile form and not saved, before another facts fills the form.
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
        let (typed, saved) = (self.unsaved_profile(), self.saved_facts());
        let saved_week = self.settings.total_weekly_hours;
        let (saved_days, saved_day) = saved.unzip();
        let week = |text: String| parse_weekly_hours(&text) != Some(saved_week);
        let days = |text: String| text.trim().parse().ok() != saved_days;
        let day = |text: String| parse_first_work_day(&text).ok() != Some(saved_day.flatten());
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
        self.fill_unknown_work();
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
    use crate::app::{Clock, Message, SettingsMsg, TeamMsg};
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
                (error, app.first_work_day(Person::Own))
            }
            Person::Member(id) => {
                app.team.first_work_day_inputs.insert(id, day.into());
                app.notices.clear();
                drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(id))));
                let start = app.first_work_day(who);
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
}
