//! The facts of a person as `pensum_history.json` and the fields of older versions hold them, and
//! the way back. A file of its own for the facts takes the place of all this.

use super::{EasyHarvest, Person, entry_mut, is_same, old_carryover, old_share, typed_years_of};
use crate::app::profile::PLAUSIBLE_YEARS;
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::state::employment::{
    CarriedVacation, DaysPerYear, Employment, Figure, FigureOrigin, OldPerson,
};
use easy_harvest_core::state::pensum_history::{
    Carried, ComputedCarryover, PersonPensum, TypedVacation,
};
use easy_harvest_core::time::Date;
use std::collections::BTreeMap;

type Figures = BTreeMap<i32, Figure>;

impl EasyHarvest {
    /// What is known of `who` without the calculated years: the pensum, the typed figures and those
    /// taken over from an older version. `None` while the history cannot be used and for a member
    /// who is not in the team. A view for as long as the facts have no file of their own.
    pub(in crate::app) fn employment_of(&self, who: Person) -> Option<Employment> {
        if !self.has_usable_history() {
            return None;
        }
        let weekly_hours = self.settings.total_weekly_hours;
        let old_person = match who {
            Person::Own => OldPerson::user(&self.settings),
            Person::Member(id) => OldPerson::member(self.team_settings.member(id)?, weekly_hours),
        };
        let mut known = Employment::imported(&old_person);
        // Of a person without an entry in the history every entry of the old field counts.
        let Some(person) = self.person_pensum(who) else {
            return Some(known);
        };
        let (current, old) = old_carryover(who, &self.settings, &self.team_settings)?;
        let first_work_day = current.first_work_day;
        known.pensum = person.pensum.clone();
        known.extra_vacation = person.extra_vacation.clone();
        known.vacation_days_per_year = days_per_year(person, &known, self.now.date().year());
        // The others are copies of the results.
        known.figures.retain(|_, f| f.origin == FigureOrigin::Typed);
        for (year, figure) in &mut known.figures {
            if let Some(days) = typed_days(person, *year, old) {
                figure.vacation = CarriedVacation::Days(days);
            }
        }
        for year in typed_years_of(person, first_work_day, old) {
            if let Some(figure) = person.typed_vacation.get(&year).and_then(kept_figure) {
                known.figures.entry(year).or_insert(figure);
            }
        }
        for (&year, result) in person.carryover.range(PLAUSIBLE_YEARS) {
            let is_zero = result.vacation_days == 0.0 && result.overtime_hours == 0.0;
            // A right zero is calculated as zero again.
            if result.adopted && !(is_zero && first_work_day.is_some()) {
                known.figures.entry(year).or_insert(imported(result));
            }
        }
        Some(known)
    }

    /// The way back of [`Self::employment_of`], for the user or a member of the team. Returns whether
    /// both files were saved; else the banner says why, and nothing has changed. The vacation days
    /// of a past year have a place only beside a result into the year after it.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the forms use it with the calculated balance")
    )]
    pub(in crate::app) fn store_employment(&mut self, who: Person, known: &Employment) -> bool {
        let Some(share) = old_share(who, &mut self.settings, &mut self.team_settings) else {
            return false;
        };
        let share_before = *share;
        let hours = WorkHours {
            weekly: self.settings.total_weekly_hours,
            pensum: known.pensum.clone(),
        };
        let saved = self.by_user().change_history_with_files(|history, _| {
            if let Some(person) = entry_mut(history, who) {
                put_into(person, known, &hours);
            }
        });
        let Some(before) = self.warn_history_not_saved(saved) else {
            return false;
        };
        let old = old_entries(&known.figures, &hours);
        let days = known.vacation_days_per_year.of_year(self.now.date().year());
        let first_work_day = known.first_work_day;
        let is_saved = match who {
            Person::Own => self.change_settings_or_warn(|settings| {
                settings.first_work_day = first_work_day;
                settings.total_holiday_days_per_year = days;
                settings.carryover = old;
            }),
            Person::Member(id) => self.change_member(id, |member| {
                member.first_work_day = first_work_day;
                member.total_holiday_days_per_year = days;
                member.carryover = old;
            }),
        };
        if !is_saved {
            // The first save has put today's percentage there.
            if let Some(share) = old_share(who, &mut self.settings, &mut self.team_settings) {
                *share = share_before;
            }
            self.take_back(before);
        }
        is_saved
    }
}

/// The days the user typed for the start of `year`, while the entry in `old` has the hours written
/// with them.
fn typed_days(person: &PersonPensum, year: i32, old: &BTreeMap<i32, YearCarryover>) -> Option<f64> {
    let (typed, entry) = (person.typed_vacation.get(&year)?, old.get(&year)?);
    is_same(typed.holiday_hours, entry.holiday_hours).then_some(typed.vacation_days)
}

/// The figure of which only the history still has both parts.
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

/// The vacation days per year: a result has those of the year before it. The other years have the
/// number of the old field, which is the one of `known`.
fn days_per_year(person: &PersonPensum, known: &Employment, this_year: i32) -> DaysPerYear {
    let first_year = known.first_work_day.map(Date::year);
    let current = known.vacation_days_per_year.of_year(this_year);
    // Any other year is from a damaged file, and to walk there would take for ever.
    let noted = person.carryover.range(PLAUSIBLE_YEARS);
    let noted: BTreeMap<_, _> = noted
        .filter_map(|(into, result)| Some((into - 1, result.vacation_days_per_year?)))
        .filter(|(year, _)| *year < this_year)
        .collect();
    let mut days = DaysPerYear::constant(current);
    let Some(&first) = noted.keys().next() else {
        return days;
    };
    for year in first..=this_year {
        let of_year = noted.get(&year).copied().unwrap_or(current);
        days.enter(year, of_year, first_year);
    }
    days
}

/// Puts into the entry of the history what the old fields have no place for.
fn put_into(person: &mut PersonPensum, known: &Employment, hours: &WorkHours) {
    person.pensum = known.pensum.clone();
    person.extra_vacation = known.extra_vacation.clone();
    let typed = known.figures.iter().filter_map(|(&year, figure)| {
        let CarriedVacation::Days(vacation_days) = figure.vacation else {
            return None;
        };
        let typed = TypedVacation {
            vacation_days,
            holiday_hours: old_entry(year, figure, hours).holiday_hours,
            overtime_hours: Some(figure.overtime_hours),
        };
        (figure.origin == FigureOrigin::Typed).then_some((year, typed))
    });
    person.typed_vacation = typed.collect();
    let is_imported = |figure: &Figure| figure.origin == FigureOrigin::Imported;
    for (into, result) in person.carryover.range_mut(PLAUSIBLE_YEARS) {
        result.vacation_days_per_year = Some(known.vacation_days_per_year.of_year(into - 1));
        if result.adopted && !known.figures.get(into).is_some_and(is_imported) {
            // No figure any more: the year before is calculated.
            result.adopted = false;
            result.stale = true;
        }
    }
    let figures = known.figures.range(PLAUSIBLE_YEARS);
    for (&year, figure) in figures.filter(|(_, figure)| is_imported(figure)) {
        let result = person.carryover.get(&year);
        if !result.is_some_and(|result| result.adopted && imported(result) == *figure) {
            let days = known.vacation_days_per_year.of_year(year - 1);
            let adopted = ComputedCarryover {
                vacation_days: vacation_days(year, figure, hours),
                overtime_hours: figure.overtime_hours,
                adopted: true,
                vacation_days_per_year: Some(days),
                stale: false,
                calculated_with: None,
            };
            person.carryover.insert(year, adopted);
        }
    }
}

fn old_entries(figures: &Figures, hours: &WorkHours) -> BTreeMap<i32, YearCarryover> {
    let figures = figures.iter();
    figures
        .map(|(&year, figure)| (year, old_entry(year, figure, hours)))
        .collect()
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
    fn a_figure_that_is_gone_is_calculated_and_the_days_of_its_year_stay() {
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
