//! Which computed carryovers have to be calculated again, and from which year on: after a change
//! of the pensum, the extra vacation days, the first work day or the full-time week, and when the
//! user asks for it.

use std::collections::{BTreeMap, BTreeSet};

use super::{Person, entry_mut, is_same};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Difference, Pensum};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::pensum_history::{ComputedFor, PensumHistory, PersonPensum};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::Date;

/// What years are calculated with.
#[derive(Debug)]
pub(in crate::app) struct Basis {
    pub(in crate::app) pensum: Pensum,
    pub(in crate::app) computed_for: ComputedFor,
    /// The carryovers the user typed: the years after them build on them.
    pub(in crate::app) typed: OldCarryover,
    pub(in crate::app) extra_vacation: ExtraVacationDays,
}

/// The old carryover field of a person.
type OldCarryover = BTreeMap<i32, YearCarryover>;

/// What a carryover calculated now belongs to, for someone who started on `first_work_day`.
pub(super) fn basis(settings: &Settings, first_work_day: Option<Date>) -> ComputedFor {
    ComputedFor {
        first_work_day,
        weekly_hours: settings.total_weekly_hours,
    }
}

/// What a carryover of `who` calculated now belongs to, and their old carryover field; `None` for
/// someone who is not in the team.
pub(in crate::app) fn old_carryover<'a>(
    who: Person,
    settings: &'a Settings,
    team: &'a TeamSettings,
) -> Option<(ComputedFor, &'a OldCarryover)> {
    let (first_work_day, carryover) = match who {
        Person::Own => (settings.first_work_day, &settings.carryover),
        Person::Member(id) => {
            let member = team.member(id)?;
            (member.first_work_day, &member.carryover)
        }
    };
    Some((basis(settings, first_work_day), carryover))
}

fn typed_entries(old: &OldCarryover) -> impl Iterator<Item = (&i32, &YearCarryover)> {
    old.iter().filter(|(_, entry)| entry.is_user_defined)
}

/// The years whose carryover the user typed.
pub(in crate::app) fn typed_years(old: &OldCarryover) -> BTreeSet<i32> {
    typed_entries(old).map(|(&year, _)| year).collect()
}

impl Basis {
    pub(in crate::app) fn new(
        person: &PersonPensum,
        computed_for: ComputedFor,
        old: &OldCarryover,
    ) -> Self {
        Self {
            pensum: person.pensum.clone(),
            computed_for,
            typed: typed_entries(old)
                .map(|(&year, entry)| (year, entry.clone()))
                .collect(),
            extra_vacation: person.extra_vacation.clone(),
        }
    }

    /// The first year with another typed carryover in `old`, or with none there any more.
    fn first_other_typed(&self, old: &OldCarryover) -> Option<i32> {
        let now: BTreeMap<_, _> = typed_entries(old).collect();
        let years = self.typed.keys().chain(now.keys().copied());
        years
            .filter(|year| self.typed.get(year) != now.get(year).copied())
            .min()
            .copied()
    }
}

/// Marks the years from `year` on; an earlier mark stays.
pub(in crate::app) fn mark_from(person: &mut PersonPensum, year: Option<i32>) {
    person.recalculate_from = year.into_iter().chain(person.recalculate_from).min();
}

/// Marks every year from the first known carryover on; the first work year is known too, because
/// nothing is carried into it.
fn mark_all_years(person: &mut PersonPensum, first_work_day: Option<Date>, old: &OldCarryover) {
    let known = person.carryover.keys().copied().chain(typed_years(old));
    let first = known.chain(first_work_day.map(Date::year)).min();
    mark_from(person, first);
}

/// Marks every year and removes what was carried into the first work year or an earlier one: no
/// calculation replaces that.
fn start_over(person: &mut PersonPensum, first_work_day: Option<Date>, old: &OldCarryover) {
    mark_all_years(person, first_work_day, old);
    if let Some(first) = first_work_day {
        person.carryover.retain(|&year, _| year > first.year());
    }
    if person.carryover.is_empty() {
        person.computed_for = None;
    }
}

/// Whether the computed carryovers of `person` are noted to belong to something else than
/// `current`.
pub(in crate::app) fn is_outdated(person: &PersonPensum, current: ComputedFor) -> bool {
    person.computed_for.is_some_and(|then| {
        then.first_work_day != current.first_work_day
            || !is_same(then.weekly_hours, current.weekly_hours)
    })
}

/// Marks the years that were calculated with `then` when it is something else than `current`.
fn mark_other_settings(
    person: &mut PersonPensum,
    then: ComputedFor,
    current: ComputedFor,
    old: &OldCarryover,
) {
    if then.first_work_day != current.first_work_day {
        start_over(person, current.first_work_day, old);
    } else if !is_same(then.weekly_hours, current.weekly_hours) {
        mark_all_years(person, current.first_work_day, old);
    }
}

/// Marks the years in which the pensum differs from `before`.
pub(super) fn mark_changed_pensum(
    person: &mut PersonPensum,
    before: &Pensum,
    first_work_day: Option<Date>,
    old: &OldCarryover,
) {
    match person.pensum.first_difference(before) {
        None => {}
        Some(Difference::FromStart) => mark_all_years(person, first_work_day, old),
        Some(Difference::From(date)) => mark_from(person, Some(date.year())),
    }
}

/// Marks the first past year whose result was calculated with other extra vacation days than the
/// ones in the list now, or that has days and no result yet. Compared with the result and not
/// with the list of before, so that days another computer entered are found however they came in.
///
/// Only a year a job replaces is marked, so a mark never comes back after its job.
pub(super) fn mark_other_extra_days(
    person: &mut PersonPensum,
    first_work_day: Option<Date>,
    old: &OldCarryover,
    current_year: i32,
) {
    let (typed, list) = (typed_years(old), &person.extra_vacation);
    let is_replaced = |&year: &i32| {
        year < current_year
            && first_work_day.is_none_or(|first| first.year() <= year)
            && !typed.contains(&(year + 1))
    };
    let is_other = |&year: &i32| {
        let result = person.carryover.get(&(year + 1));
        let used = result.and_then(|result| result.extra_days).unwrap_or(0.0);
        // Without a first work day a missing result is never calculated.
        (result.is_some() || first_work_day.is_some()) && !is_same(used, list.total(year))
    };
    let known = person.carryover.keys().map(|into| into - 1);
    let years = known.chain(list.years.keys().copied());
    let first = years.filter(is_replaced).filter(is_other).min();
    mark_from(person, first);
}

/// Marks the computed carryovers of `who` when they belong to another first work day or full-time
/// week than the one in `settings` and `team`. Without a note they count as calculated with
/// these.
pub(in crate::app) fn mark_outdated(
    history: &mut PensumHistory,
    who: Person,
    settings: &Settings,
    team: &TeamSettings,
) {
    if let (Some(person), Some((current, old))) =
        (entry_mut(history, who), old_carryover(who, settings, team))
        && !person.carryover.is_empty()
    {
        let then = *person.computed_for.get_or_insert(current);
        mark_other_settings(person, then, current, old);
    }
}

/// Marks the years of `who`, just calculated with `used`, that something else applies to now,
/// because another computer changed it while they were calculated.
pub(in crate::app) fn mark_superseded(
    history: &mut PensumHistory,
    who: Person,
    used: &Basis,
    settings: &Settings,
    team: &TeamSettings,
    current_year: i32,
) {
    if let (Some(person), Some((current, old))) =
        (entry_mut(history, who), old_carryover(who, settings, team))
    {
        mark_changed_pensum(person, &used.pensum, current.first_work_day, old);
        mark_from(person, used.first_other_typed(old));
        let other_days = person.extra_vacation.first_difference(&used.extra_vacation);
        mark_from(person, other_days.filter(|&year| year < current_year));
        mark_other_settings(person, used.computed_for, current, old);
    }
    // The other computer may also have left its note here.
    mark_outdated(history, who, settings, team);
}

/// Marks all years of `who`, for a calculation from scratch: with the vacation days per year in
/// the settings, not the ones each year was calculated with.
pub(in crate::app) fn mark_everything(
    history: &mut PensumHistory,
    who: Person,
    settings: &Settings,
    team: &TeamSettings,
) {
    if let (Some(person), Some((current, old))) =
        (entry_mut(history, who), old_carryover(who, settings, team))
    {
        start_over(person, current.first_work_day, old);
        for result in person.carryover.values_mut() {
            result.vacation_days_per_year = None;
        }
    }
}
