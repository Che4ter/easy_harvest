//! The facts of a person as `pensum_history.json` and the fields of older versions hold them, and
//! the way back. A file of its own for the facts takes the place of all this.

use super::{Changer, EasyHarvest, Person, entry_mut, is_same, old_share};
use crate::app::profile::{PLAUSIBLE_YEARS, ProfileSaveError};
use crate::app::settings_save::{SettingsSaveError, SettingsWrites};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::state::employment::{
    CarriedVacation, DaysPerYear, Employment, Figure, FigureOrigin, OldPerson,
};
use easy_harvest_core::state::pensum_history::{
    Carried, ComputedCarryover, PensumHistory, PersonPensum, TypedVacation,
};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::time::Date;
use std::collections::BTreeMap;

impl EasyHarvest {
    /// What is known of `who`: the pensum, the vacation days and the figures, typed or taken over
    /// from an older version. `None` while the history cannot be used and for a member who is not in
    /// the team. A view for as long as the facts have no file of their own.
    pub(in crate::app) fn employment_of(&self, who: Person) -> Option<Employment> {
        if !self.has_usable_history() {
            return None;
        }
        let weekly_hours = self.settings.total_weekly_hours;
        let (old_person, old) = match who {
            Person::Own => (OldPerson::user(&self.settings), &self.settings.carryover),
            Person::Member(id) => {
                let member = self.team_settings.member(id)?;
                (OldPerson::member(member, weekly_hours), &member.carryover)
            }
        };
        let mut known = Employment::imported(&old_person);
        // Of a person without an entry in the history every entry of the old field counts.
        let Some(person) = self.person_pensum(who) else {
            return Some(known);
        };
        known.pensum = person.pensum.clone();
        known.extra_vacation = person.extra_vacation.clone();
        known.vacation_days_per_year = days_per_year(person, &known, self.now.date().year());
        // The history has the others.
        known.figures.retain(|_, f| f.origin == FigureOrigin::Typed);
        for (year, figure) in &mut known.figures {
            if let Some(days) = typed_days(person, *year, old) {
                figure.vacation = CarriedVacation::Days(days);
            }
        }
        // An older version writes the settings it has in memory, maybe without the entry.
        for (&year, typed) in &person.typed_vacation {
            if let Some(figure) = kept_figure(typed) {
                known.figures.entry(year).or_insert(figure);
            }
        }
        for (&year, result) in person.carryover.range(PLAUSIBLE_YEARS) {
            let is_zero = result.vacation_days == 0.0 && result.overtime_hours == 0.0;
            // Versions before 1.14 stored a zero for a year whose request failed. A right one is
            // calculated as zero again.
            if result.adopted && !(is_zero && known.first_work_day.is_some()) {
                known.figures.entry(year).or_insert(imported(result));
            }
        }
        Some(known)
    }

    /// The way back of [`Self::employment_of`], for the user or a member of the team. Returns whether
    /// both files were saved; else the banner says why, and nothing has changed.
    pub(in crate::app) fn store_employment(&mut self, who: Person, known: &Employment) -> bool {
        match who {
            Person::Own => match self.store_own_facts(known, |_| {}) {
                Ok(()) => true,
                Err(ProfileSaveError::History(e)) => {
                    self.warn_history_not_saved::<()>(Err(e));
                    false
                }
                Err(ProfileSaveError::Settings(e) | ProfileSaveError::Half { source: e, .. }) => {
                    self.warn_settings_not_saved(&e);
                    false
                }
            },
            Person::Member(id) => self.store_member_facts(id, known),
        }
    }

    /// Saves the facts of the user together with what `also` changes in the settings.
    ///
    /// # Errors
    ///
    /// Nothing has changed then:
    ///
    /// - [`ProfileSaveError::History`] when the history cannot be used or saved.
    /// - [`ProfileSaveError::Settings`] when the settings cannot be saved.
    pub(in crate::app) fn store_own_facts(
        &mut self,
        known: &Employment,
        also: impl Fn(&mut Settings),
    ) -> Result<(), ProfileSaveError> {
        match self.save_own_facts(known, also) {
            Err(ProfileSaveError::Half { source, before }) => {
                self.take_back(before);
                Err(source.into())
            }
            saved => saved,
        }
    }

    /// [`Self::store_own_facts`] whose caller takes the history back.
    ///
    /// # Errors
    ///
    /// As [`Self::store_own_facts`], and [`ProfileSaveError::Half`] when the settings cannot be
    /// saved: the history has the change then.
    pub(in crate::app) fn save_own_facts(
        &mut self,
        known: &Employment,
        also: impl Fn(&mut Settings),
    ) -> Result<(), ProfileSaveError> {
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return Err(SettingsSaveError::Blocked.into());
        }
        let known_before = self.employment_of(Person::Own);
        let settings_before = self.settings.clone();
        let mut next = settings_before.clone();
        also(&mut next);
        let hours = hours_with(known, next.total_weekly_hours);
        let was_known = self.pensum.set_settings_known(true);
        let saved = self.by_user().change_history(put_own(known, &hours));
        let before = match saved {
            Ok(before) => before,
            Err(e) => {
                self.pensum.set_settings_known(was_known);
                return Err(e.into());
            }
        };
        let unsaved = self.update_old_fields();
        let days = known.vacation_days_per_year.of_year(self.now.date().year());
        let facts = (known_before.as_ref(), known);
        let entries = self.old_entries(Person::Own, &self.settings.carryover, facts, &hours);
        let saved = self.change_settings(Changer::User, |settings| {
            also(settings);
            settings.first_work_day = known.first_work_day;
            settings.total_holiday_days_per_year = days;
            settings.carryover.clone_from(&entries);
        });
        if let Err(source) = saved {
            self.settings = settings_before;
            self.pensum.set_settings_known(was_known);
            return Err(ProfileSaveError::Half { source, before });
        }
        if unsaved.team {
            self.save_team_or_warn();
        }
        Ok(())
    }

    fn store_member_facts(&mut self, id: i64, known: &Employment) -> bool {
        let who = Person::Member(id);
        let known_before = self.employment_of(who);
        let Some(share) = old_share(who, &mut self.settings, &mut self.team_settings) else {
            return false;
        };
        let share_before = *share;
        let hours = hours_with(known, self.settings.total_weekly_hours);
        let saved = self.by_user().change_history(|history| {
            if let Some(person) = entry_mut(history, who) {
                put_into(person, known, &hours);
            }
        });
        let Some(before) = self.warn_history_not_saved(saved) else {
            return false;
        };
        let days = known.vacation_days_per_year.of_year(self.now.date().year());
        let old = self.team_settings.member(id).map(|m| m.carryover.clone());
        let facts = (known_before.as_ref(), known);
        let entries = self.old_entries(who, &old.unwrap_or_default(), facts, &hours);
        let is_saved = self.change_member(id, |member| {
            member.first_work_day = known.first_work_day;
            member.total_holiday_days_per_year = days;
            member.carryover.clone_from(&entries);
        });
        if !is_saved {
            // The first save has put today's percentage there.
            if let Some(share) = old_share(who, &mut self.settings, &mut self.team_settings) {
                *share = share_before;
            }
            self.take_back(before);
        }
        is_saved
    }

    /// The figures of `known` for the old field, which has `old` now, once the history is saved. One
    /// that is as in `before` stays as it is there, also missing: another computer can have changed
    /// or deleted it meanwhile.
    fn old_entries(
        &self,
        who: Person,
        old: &BTreeMap<i32, YearCarryover>,
        (before, known): (Option<&Employment>, &Employment),
        hours: &WorkHours,
    ) -> BTreeMap<i32, YearCarryover> {
        let in_history = self.person_pensum(who).map(|person| &person.typed_vacation);
        let entry = |year: i32, figure: &Figure| {
            let is_known = before.is_some_and(|before| before.figures.get(&year) == Some(figure));
            if is_known {
                return old.get(&year).cloned();
            }
            let mut entry = old_entry(year, figure, hours);
            if figure.origin == FigureOrigin::Typed
                && matches!(figure.vacation, CarriedVacation::Days(_))
            {
                entry.holiday_hours = in_history?.get(&year)?.holiday_hours;
            }
            Some(entry)
        };
        let figures = known.figures.iter();
        figures
            .filter_map(|(&year, figure)| Some((year, entry(year, figure)?)))
            .collect()
    }

    /// The history that [`Self::save_own_facts`] writes into a folder without one, at `weekly` hours.
    pub(in crate::app) fn first_history(
        &mut self,
        known: &Employment,
        weekly: f64,
    ) -> Option<PensumHistory> {
        let hours = hours_with(known, weekly);
        let (history, _) = self.changed_history(put_own(known, &hours)).ok()?;
        Some((*history).clone())
    }
}

fn hours_with(known: &Employment, weekly: f64) -> WorkHours {
    WorkHours {
        weekly,
        pensum: known.pensum.clone(),
    }
}

fn put_own(known: &Employment, hours: &WorkHours) -> impl FnOnce(&mut PensumHistory) {
    |history| {
        if let Some(own) = entry_mut(history, Person::Own) {
            put_into(own, known, hours);
        }
    }
}

/// The days the user typed for the start of `year`, while the entry in `old` has the hours written
/// with them.
fn typed_days(person: &PersonPensum, year: i32, old: &BTreeMap<i32, YearCarryover>) -> Option<f64> {
    let (typed, entry) = (person.typed_vacation.get(&year)?, old.get(&year)?);
    is_same(typed.holiday_hours, entry.holiday_hours).then_some(typed.vacation_days)
}

/// The figure of which the history has both parts.
fn kept_figure(typed: &TypedVacation) -> Option<Figure> {
    Some(Figure {
        origin: FigureOrigin::Typed,
        vacation: CarriedVacation::Days(typed.vacation_days),
        overtime_hours: typed.overtime_hours?,
    })
}

const fn imported(result: &ComputedCarryover) -> Figure {
    Figure {
        origin: FigureOrigin::Imported,
        vacation: CarriedVacation::Days(result.vacation_days),
        overtime_hours: result.overtime_hours,
    }
}

/// The vacation days per year. The number of the old field, which `known` has, is the one of this
/// year: another version may have changed it.
fn days_per_year(person: &PersonPensum, known: &Employment, this_year: i32) -> DaysPerYear {
    let current = &known.vacation_days_per_year;
    let mut days = person
        .vacation_days_per_year
        .as_ref()
        .unwrap_or(current)
        .clone();
    let of_this_year = current.of_year(this_year);
    if days.of_year(this_year) != of_this_year {
        days.enter(
            this_year,
            of_this_year,
            known.first_work_day.map(Date::year),
        );
    }
    days
}

/// Puts into the entry of the history what the old fields have no place for. A figure that is as
/// before keeps the hours written for it: otherwise another full-time week would change each of
/// them and win over what another computer has typed meanwhile.
pub(super) fn put_into(person: &mut PersonPensum, known: &Employment, hours: &WorkHours) {
    person.pensum = known.pensum.clone();
    person.extra_vacation = known.extra_vacation.clone();
    person.vacation_days_per_year = Some(known.vacation_days_per_year.clone());
    let mut typed = BTreeMap::new();
    for (&year, figure) in &known.figures {
        if figure.origin != FigureOrigin::Typed {
            continue;
        }
        let before = person.typed_vacation.get(&year).copied();
        let entry = match figure.vacation {
            // Typed in hours in an older version since then: the entry counts for nothing. Whoever
            // removed it could remove a newer one of another computer.
            CarriedVacation::Hours(_) => before,
            CarriedVacation::Days(vacation_days) => {
                let before = before.filter(|before| is_same(before.vacation_days, vacation_days));
                let hours = before.map_or_else(
                    || old_entry(year, figure, hours).holiday_hours,
                    |before| before.holiday_hours,
                );
                Some(TypedVacation {
                    vacation_days,
                    holiday_hours: hours,
                    overtime_hours: Some(figure.overtime_hours),
                })
            }
        };
        if let Some(entry) = entry {
            typed.insert(year, entry);
        }
    }
    person.typed_vacation = typed;
    // Any other year is from a damaged file and stays as it is.
    person
        .carryover
        .retain(|year, _| !PLAUSIBLE_YEARS.contains(year));
    let figures = known.figures.range(PLAUSIBLE_YEARS);
    let imported = figures.filter(|(_, figure)| figure.origin == FigureOrigin::Imported);
    person.carryover.extend(imported.map(|(&year, figure)| {
        let adopted = ComputedCarryover {
            vacation_days: vacation_days(year, figure, hours),
            overtime_hours: figure.overtime_hours,
            adopted: true,
        };
        (year, adopted)
    }));
}

fn old_entry(year: i32, figure: &Figure, hours: &WorkHours) -> YearCarryover {
    let carried = Carried {
        vacation_days: vacation_days(year, figure, hours),
        overtime_hours: figure.overtime_hours,
    };
    let mut entry = YearCarryover::typed(year, carried, hours);
    entry.is_user_defined = figure.origin == FigureOrigin::Typed;
    if let CarriedVacation::Hours(hours) = figure.vacation {
        entry.holiday_hours = hours;
    }
    entry
}

fn vacation_days(year: i32, figure: &Figure, hours: &WorkHours) -> f64 {
    match figure.vacation {
        CarriedVacation::Days(days) => days,
        CarriedVacation::Hours(typed) => {
            Date::new(year, 1, 1).map_or(0.0, |start| hours.days(typed, start))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::pensum::tests::{HISTORY, d, json, old_folder, started_on};
    use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage};
    use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
    use std::path::Path;

    const WHEATLEY: Person = Person::Member(9);

    fn started(dir: &Path) -> EasyHarvest {
        started_on(dir, d(2025, 1, 15))
    }

    fn figure(origin: FigureOrigin, days: f64, overtime_hours: f64) -> Figure {
        Figure {
            origin,
            vacation: CarriedVacation::Days(days),
            overtime_hours,
        }
    }

    /// Everything a person can have, with another number of vacation days in 2024.
    fn everything() -> Employment {
        let percentage = |share| Percentage::new(share).unwrap();
        let mut pensum = Pensum::constant(percentage(1.0));
        let change = PensumChange {
            percentage: percentage(0.6),
        };
        pensum.changes.insert(d(2024, 7, 1), change);
        let mut extra_vacation = ExtraVacationDays::default();
        extra_vacation.add(2024, 1.0, "Cake".into());
        let mut days = DaysPerYear::constant(20);
        days.enter(2025, 25, Some(2024));
        Employment {
            first_work_day: Some(d(2024, 1, 1)),
            pensum,
            vacation_days_per_year: days,
            extra_vacation,
            figures: BTreeMap::from([
                (2024, figure(FigureOrigin::Typed, 3.0, -4.5)),
                (2025, figure(FigureOrigin::Imported, 7.25, 12.0)),
            ]),
        }
    }

    #[test]
    fn what_is_stored_is_there_again_also_after_a_start() {
        let dir = old_folder();
        let mut app = started(dir.path());
        let typed_in_hours = Figure {
            vacation: CarriedVacation::Hours(16.0),
            ..figure(FigureOrigin::Typed, 0.0, 2.0)
        };
        let mut in_hours = everything();
        in_hours.figures.insert(2024, typed_in_hours);
        for known in [everything(), in_hours] {
            for who in [Person::Own, WHEATLEY] {
                assert!(app.store_employment(who, &known), "{:?}", app.notices);
                assert_eq!(app.employment_of(who), Some(known.clone()), "{who:?}");
                let again = started(dir.path());
                assert_eq!(again.employment_of(who), Some(known.clone()), "{who:?}");
            }
        }
    }

    #[test]
    fn a_figure_that_is_gone_leaves_the_days_of_its_year() {
        let dir = old_folder();
        let mut app = started(dir.path());
        let mut known = everything();
        assert!(app.store_employment(Person::Own, &known));
        known.figures.clear();
        assert!(app.store_employment(Person::Own, &known));
        assert_eq!(app.employment_of(Person::Own), Some(known));
    }

    /// The figures of an app that has calculated the year before are no facts.
    #[test]
    fn a_calculated_year_is_no_figure() {
        let dir = old_folder();
        let mut app = started(dir.path());
        assert!(app.store_employment(Person::Own, &everything()));
        app.change_history(|history| {
            let person = entry_mut(history, Person::Own).unwrap();
            person.carryover.get_mut(&2025).unwrap().adopted = false;
        })
        .unwrap();
        let known = app.employment_of(Person::Own).unwrap();
        assert_eq!(known.figures.keys().copied().collect::<Vec<_>>(), [2024]);
        assert_eq!(known.vacation_days_per_year.of_year(2024), 20);
    }

    /// An older version on another computer has written settings without the day and the entry.
    #[test]
    fn a_typed_figure_that_only_the_history_still_has_is_typed() {
        let dir = old_folder();
        let mut app = started(dir.path());
        assert!(app.store_employment(Person::Own, &everything()));
        app.settings.first_work_day = None;
        app.settings.carryover.clear();
        let known = app.employment_of(Person::Own).unwrap();
        let typed = figure(FigureOrigin::Typed, 3.0, -4.5);
        assert_eq!(known.figures.get(&2024), Some(&typed));
    }

    /// Such years are only in a damaged file. They change nothing and stay as they are.
    #[test]
    fn years_that_nobody_has_worked_in_are_left_alone() {
        let dir = old_folder();
        let mut app = started(dir.path());
        assert!(app.store_employment(Person::Own, &everything()));
        let wild = [i32::MIN, -2_000_000_000, i32::MAX];
        let results = |app: &EasyHarvest| {
            let person = app.person_pensum(Person::Own).unwrap();
            wild.map(|year| person.carryover.get(&year).cloned())
        };
        app.change_history(|history| {
            let person = entry_mut(history, Person::Own).unwrap();
            let result = person.carryover[&2025].clone();
            let damaged = wild.map(|year| (year, result.clone()));
            person.carryover.extend(damaged);
        })
        .unwrap();
        let before = results(&app);
        assert_eq!(app.employment_of(Person::Own), Some(everything()));
        assert!(app.store_employment(Person::Own, &everything()));
        assert_eq!(results(&app), before);
    }

    #[test]
    fn nothing_is_known_of_a_stranger_and_without_a_history() {
        let dir = old_folder();
        let mut app = started(dir.path());
        assert!(app.employment_of(Person::Member(10)).is_none());
        assert!(!app.store_employment(Person::Member(10), &everything()));
        std::fs::write(dir.path().join(HISTORY), "cake").unwrap();
        let app = started(dir.path());
        assert!(app.employment_of(Person::Own).is_none());
    }

    #[test]
    fn what_was_not_saved_in_the_second_file_is_in_neither() {
        for (who, name) in [
            (Person::Own, "settings.json"),
            (WHEATLEY, "team_settings.json"),
        ] {
            let dir = old_folder();
            drop(started(dir.path()));
            let mut app = started(dir.path());
            let before = (app.employment_of(who), json(dir.path(), HISTORY));
            let share = app.settings.work_percentage;
            let file = dir.path().join(name);
            std::fs::remove_file(&file).unwrap();
            std::fs::create_dir(&file).unwrap();
            assert!(!app.store_employment(who, &everything()));
            assert!(app.notices.text().is_some());
            let after = (app.employment_of(who), json(dir.path(), HISTORY));
            assert_eq!(after, before, "{who:?}");
            assert_eq!(app.settings.work_percentage, share);
        }
    }
}
