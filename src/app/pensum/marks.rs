//! Which computed carryovers have to be calculated again, and from which year on: after a change
//! of what they are calculated from, on this computer or another one, and when the user asks for it.

use std::collections::{BTreeMap, BTreeSet};

use super::super::person::vacation_tasks;
use super::{Person, entry_mut, is_same};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Difference, Pensum, WorkHours};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::{
    CalculatedWith, Carried, ComputedCarryover, ComputedFor, PensumHistory, PersonPensum,
};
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
    /// What each year starts with, typed or calculated.
    carried: BTreeMap<i32, Carried>,
    pub(in crate::app) extra_vacation: ExtraVacationDays,
    pub(in crate::app) adjustments: OvertimeAdjustmentStore,
    pub(in crate::app) vacation_task_ids: BTreeSet<i64>,
}

/// The files besides the history that carryovers are calculated from, as they are in memory.
#[derive(Debug)]
pub(in crate::app) struct OtherFiles {
    pub(in crate::app) settings: Settings,
    pub(in crate::app) team: TeamSettings,
    /// Those of the user; a member has their own in the team.
    pub(in crate::app) adjustments: OvertimeAdjustmentStore,
}

/// What is known of the file with the user's adjustments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) enum AdjustmentsFile {
    Read,
    /// It is still missing after so long that there never was one.
    NeverThere,
    /// It is missing or cannot be used, maybe because it is still being synced.
    #[default]
    Unknown,
}

/// Which of these files were just read. What is in memory of another one may be older than the
/// results, so they are not compared with it.
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct JustRead {
    pub(in crate::app) settings: bool,
    pub(in crate::app) team: bool,
    pub(in crate::app) adjustments: AdjustmentsFile,
}

impl JustRead {
    pub(super) const NOTHING: Self = Self {
        settings: false,
        team: false,
        adjustments: AdjustmentsFile::Unknown,
    };

    /// A member without own tasks has those in the settings.
    fn has_tasks_of(self, who: Person) -> bool {
        match who {
            Person::Own => self.settings,
            Person::Member(_) => self.settings && self.team,
        }
    }

    fn has_typed_of(self, who: Person) -> bool {
        match who {
            Person::Own => self.settings,
            Person::Member(_) => self.team,
        }
    }

    fn adjustments_of(self, who: Person) -> AdjustmentsFile {
        match who {
            Person::Own => self.adjustments,
            Person::Member(_) if self.team => AdjustmentsFile::Read,
            Person::Member(_) => AdjustmentsFile::Unknown,
        }
    }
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

/// [`typed_years`], with those that only the history of `person` still has (see [`restore_typed`]):
/// no calculation replaces their carryover either.
pub(in crate::app) fn typed_years_of(
    person: &PersonPensum,
    first_work_day: Option<Date>,
    old: &OldCarryover,
) -> BTreeSet<i32> {
    typed_years(old)
        .into_iter()
        .chain(kept_years(person, first_work_day))
        .collect()
}

fn kept_years(person: &PersonPensum, first_work_day: Option<Date>) -> impl Iterator<Item = i32> {
    let typed = person.typed_vacation.iter();
    typed
        .filter(move |(_, typed)| first_work_day.is_none() && typed.overtime_hours.is_some())
        .map(|(&year, _)| year)
}

impl Basis {
    /// What applies to `who` now; `None` for someone who is not in the team.
    pub(in crate::app) fn new(
        person: &PersonPensum,
        who: Person,
        files: &OtherFiles,
    ) -> Option<Self> {
        let (computed_for, old) = old_carryover(who, &files.settings, &files.team)?;
        let adjustments = match who {
            Person::Own => &files.adjustments,
            Person::Member(id) => &files.team.member(id)?.overtime_adjustments,
        };
        let tasks = vacation_tasks(who, &files.settings, &files.team)?;
        let hours = WorkHours {
            weekly: computed_for.weekly_hours,
            pensum: person.pensum.clone(),
        };
        let computed = person.carryover.iter();
        let typed = typed_entries(old).map(|(&year, entry)| {
            let carried = Carried {
                vacation_days: person.vacation_days_into(year, entry, &hours),
                overtime_hours: entry.overtime_hours,
            };
            (year, carried)
        });
        let carried = computed.map(|(&year, result)| (year, result.into()));
        Some(Self {
            carried: carried.chain(typed).collect(),
            pensum: person.pensum.clone(),
            computed_for,
            typed: typed_entries(old)
                .map(|(&year, entry)| (year, entry.clone()))
                .collect(),
            extra_vacation: person.extra_vacation.clone(),
            adjustments: adjustments.clone(),
            vacation_task_ids: tasks.iter().copied().collect(),
        })
    }

    /// What `year` is calculated with.
    pub(in crate::app) fn of_year(&self, year: i32) -> CalculatedWith {
        CalculatedWith {
            pensum: self.pensum.of_year(year),
            // The sum of nothing is -0.
            extra_days: self.extra_vacation.total(year) + 0.0,
            computed_for: Some(self.computed_for),
            adjustments: Some(self.adjustments.adjustments_total(year) + 0.0),
            vacation_task_ids: Some(self.vacation_task_ids.clone()),
            carried: Some(self.carried_into(year)),
        }
    }

    fn carried_into(&self, year: i32) -> Carried {
        const NOTHING: Carried = Carried {
            vacation_days: 0.0,
            overtime_hours: 0.0,
        };
        self.carried.get(&year).copied().unwrap_or(NOTHING)
    }

    fn replaced_years(
        &self,
        person: &PersonPensum,
        current_year: i32,
    ) -> impl Iterator<Item = i32> {
        let start = self.computed_for.first_work_day;
        replaced_years(person, start, &self.typed, current_year)
    }

    /// Whether the result of `year` was built on something else than what the year starts with now.
    fn is_built_on_other(&self, person: &PersonPensum, year: i32) -> bool {
        let result = person.carryover.get(&(year + 1));
        let note = result.and_then(|result| result.calculated_with.as_ref());
        let now = self.carried_into(year);
        note.and_then(|note| note.carried).is_some_and(|then| {
            !is_same(then.vacation_days, now.vacation_days)
                || !is_same(then.overtime_hours, now.overtime_hours)
        })
    }

    /// The first year to calculate again because of another typed carryover in `old`. In place of
    /// one that is gone the result of the year before counts, which the job left out.
    fn first_other_typed(&self, old: &OldCarryover) -> Option<i32> {
        let now: BTreeMap<_, _> = typed_entries(old).collect();
        let gone = self.typed.keys().filter(|&year| !now.contains_key(year));
        let others = now
            .iter()
            .filter(|&(year, &entry)| self.typed.get(year) != Some(entry));
        gone.map(|year| year - 1)
            .chain(others.map(|(&&year, _)| year))
            .min()
    }
}

/// Marks the years from `year` on; an earlier mark stays.
fn mark_from(person: &mut PersonPensum, year: Option<i32>) {
    person.recalculate_from = year.into_iter().chain(person.recalculate_from).min();
}

/// Has every result calculated again that the years from `year` on led to, also one that was taken
/// over: for a change that their notes do not tell.
pub(in crate::app) fn stale_from(person: &mut PersonPensum, year: Option<i32>) {
    mark_from(person, year);
    if let Some(year) = year {
        let results = person.carryover.iter_mut();
        for (_, result) in results.filter(|(into, _)| **into > year) {
            result.stale = true;
        }
    }
}

/// [`stale_from`] for `who`, if the history has them.
pub(in crate::app) fn stale_years_of(history: &mut PensumHistory, who: Person, year: Option<i32>) {
    if let Some(person) = entry_mut(history, who) {
        stale_from(person, year);
    }
}

/// The first year with a known carryover; the first work year is known too, because nothing is
/// carried into it.
fn first_known_year(
    person: &PersonPensum,
    first_work_day: Option<Date>,
    old: &OldCarryover,
) -> Option<i32> {
    let known = person.carryover.keys().copied().chain(typed_years(old));
    known.chain(first_work_day.map(Date::year)).min()
}

/// Removes what was calculated into the first work year or an earlier one: nothing is carried there,
/// and no calculation replaces it. The job of a computer that did not know the first work day
/// yet can bring it back. What was taken over with this first work day stays.
fn remove_before_start(person: &mut PersonPensum, first_work_day: Option<Date>) {
    let Some(first) = first_work_day else {
        return;
    };
    person.carryover.retain(|&year, result| {
        let note = result.calculated_with.as_ref();
        let then = note.and_then(|note| note.computed_for);
        let is_of_this_start = then.is_none_or(|then| then.first_work_day == first_work_day);
        year > first.year() || (result.adopted && is_of_this_start)
    });
}

/// Gives `who` back what they typed for a year when neither the entry nor a start day is in the
/// settings any more: this version empties no start day, so an older one on another computer has
/// written the settings it had in memory. The figure is kept as one that was taken over, because
/// nothing can calculate it again.
pub(super) fn restore_typed(history: &mut PensumHistory, who: Person, files: &OtherFiles) {
    let Some(person) = entry_mut(history, who) else {
        return;
    };
    let Some((current, old)) = old_carryover(who, &files.settings, &files.team) else {
        return;
    };
    let typed = typed_years(old);
    if current.first_work_day.is_some() {
        return;
    }
    let lost = person
        .typed_vacation
        .iter()
        .filter_map(|(&year, vacation)| {
            let carried = Carried {
                vacation_days: vacation.vacation_days,
                overtime_hours: vacation.overtime_hours?,
            };
            let is_there = typed.contains(&year)
                || person.carryover.get(&year).map(Carried::from) == Some(carried);
            (!is_there).then_some((year, carried))
        });
    let lost: Vec<_> = lost.collect();
    // The start day that is gone, as the other results still have it: with the same one again the
    // figure stays, with another one it goes.
    let mut results = person.carryover.values().rev();
    let before = results.find_map(|result| result.calculated_with.as_ref()?.computed_for);
    for (year, carried) in lost {
        let basis = Basis::new(person, who, files);
        let result = ComputedCarryover {
            vacation_days: carried.vacation_days,
            overtime_hours: carried.overtime_hours,
            adopted: true,
            vacation_days_per_year: None,
            stale: false,
            calculated_with: basis.map(|basis| CalculatedWith {
                computed_for: before.or(Some(current)),
                adjustments: None,
                carried: None,
                ..basis.of_year(year - 1)
            }),
        };
        person.carryover.insert(year, result);
    }
}

/// Removes everything that was carried into the first work year or an earlier one: no calculation
/// replaces that.
fn remove_until_start(person: &mut PersonPensum, first_work_day: Option<Date>) {
    if let Some(first) = first_work_day {
        person.carryover.retain(|&year, _| year > first.year());
    }
}

/// Marks the years that were calculated with `then` when it is something else than `current`.
fn mark_other_settings(
    person: &mut PersonPensum,
    then: ComputedFor,
    current: ComputedFor,
    old: &OldCarryover,
) {
    let start = current.first_work_day;
    let is_other_start = then.first_work_day != start;
    if is_other_start || !is_same(then.weekly_hours, current.weekly_hours) {
        mark_from(person, first_known_year(person, start, old));
    }
    if is_other_start {
        remove_until_start(person, start);
    }
}

/// Has the years calculated again since the pensum differs from `before`, also after a year without a
/// result.
pub(super) fn mark_changed_pensum(
    person: &mut PersonPensum,
    before: &Pensum,
    first_work_day: Option<Date>,
    old: &OldCarryover,
) {
    match person.pensum.first_difference(before) {
        None => {}
        Some(Difference::FromStart) => {
            stale_from(person, first_known_year(person, first_work_day, old));
        }
        Some(Difference::From(date)) => stale_from(person, Some(date.year())),
    }
}

/// Whether a year that starts with the same gives the same result with both, as far as it is
/// known. A sum depends on the order of its parts. The first work day and the full-time week are
/// compared by [`mark_outdated`].
fn is_same_input(a: &CalculatedWith, b: &CalculatedWith) -> bool {
    let adjustments = a.adjustments.zip(b.adjustments);
    let tasks = a
        .vacation_task_ids
        .as_ref()
        .zip(b.vacation_task_ids.as_ref());
    a.pensum == b.pensum
        && is_same(a.extra_days, b.extra_days)
        && adjustments.is_none_or(|(a, b)| is_same(a, b))
        && tasks.is_none_or(|(a, b)| a == b)
}

/// The past years whose result a job replaces when they are marked. A mark for any other year
/// would come back after each job.
fn replaced_years(
    person: &PersonPensum,
    first_work_day: Option<Date>,
    old: &OldCarryover,
    current_year: i32,
) -> impl Iterator<Item = i32> {
    let first = first_work_day.map(Date::year);
    let first_known = person.carryover.keys().next().map(|into| into - 1);
    let start = first.or(first_known).unwrap_or(current_year);
    let typed = typed_years_of(person, first_work_day, old);
    (start..current_year).filter(move |year| {
        let into = year + 1;
        let is_typed = typed.contains(&into);
        // Without a first work day a missing result is never calculated.
        !is_typed && (first.is_some() || person.carryover.contains_key(&into))
    })
}

/// What a result without a note counts as calculated with, when `now` applies to its year: the extra
/// days are known to be missing, because they are always noted. What it was built on is not known.
fn without_note(now: CalculatedWith) -> CalculatedWith {
    CalculatedWith {
        extra_days: 0.0,
        carried: None,
        ..now
    }
}

/// Whether the result of `year` was calculated with something else than `now`, or `year` has extra
/// days and no result yet.
fn is_other_input(
    person: &PersonPensum,
    who: Person,
    now: &Basis,
    year: i32,
    just_read: JustRead,
) -> bool {
    let applies = now.of_year(year);
    let result = person.carryover.get(&(year + 1));
    let note = result.and_then(|result| result.calculated_with.clone());
    let mut used = note.unwrap_or_else(|| without_note(applies.clone()));
    if just_read.adjustments_of(who) != AdjustmentsFile::Read {
        used.adjustments = None;
    }
    if !just_read.has_tasks_of(who) {
        used.vacation_task_ids = None;
    }
    !is_same_input(&used, &applies)
        || (just_read.has_typed_of(who) && now.is_built_on_other(person, year))
}

/// Marks the first past year whose result was calculated with something else than `now`. Compared
/// with the note in the result and not with what was known before, so that a change by another
/// computer is found however it came in.
pub(in crate::app) fn mark_other_input(
    history: &mut PensumHistory,
    who: Person,
    files: &OtherFiles,
    just_read: JustRead,
    current_year: i32,
) {
    if let Some(person) = entry_mut(history, who)
        && let Some(now) = Basis::new(person, who, files)
    {
        let first = now
            .replaced_years(person, current_year)
            .find(|&year| is_other_input(person, who, &now, year, just_read));
        mark_from(person, first);
    }
}

/// Adds the note to each result without one, so that a later change is found, and to a note the parts
/// that are not known. Only what was read now is noted: a file that comes later would look like a
/// change. Only for a history that was just read too: a result another computer replaced
/// meanwhile would be written back.
pub(super) fn add_missing_notes(
    history: &mut PensumHistory,
    who: Person,
    files: &OtherFiles,
    just_read: JustRead,
) {
    let Some(person) = entry_mut(history, who) else {
        return;
    };
    let Some(now) = Basis::new(person, who, files) else {
        return;
    };
    for (into, result) in &mut person.carryover {
        let now = now.of_year(into - 1);
        let note = result
            .calculated_with
            .get_or_insert_with(|| CalculatedWith {
                computed_for: None,
                adjustments: None,
                vacation_task_ids: None,
                ..without_note(now.clone())
            });
        if just_read.has_tasks_of(who) {
            note.computed_for = note.computed_for.or(now.computed_for);
            note.vacation_task_ids = note.vacation_task_ids.take().or(now.vacation_task_ids);
        }
        if just_read.adjustments_of(who) != AdjustmentsFile::Unknown {
            note.adjustments = note.adjustments.or(now.adjustments);
        }
    }
}

/// Marks the computed carryovers of `who` when one belongs to another first work day or full-time
/// week than the one in `settings` and `team`. Without a note it counts as calculated with these.
pub(in crate::app) fn mark_outdated(
    history: &mut PensumHistory,
    who: Person,
    settings: &Settings,
    team: &TeamSettings,
    current_year: i32,
) {
    if let (Some(person), Some((current, old))) =
        (entry_mut(history, who), old_carryover(who, settings, team))
    {
        let start = current.first_work_day;
        // Without a start day nothing calculates the first known carryover again.
        let first_known = first_known_year(person, start, old);
        let others: Vec<_> = replaced_years(person, start, old, current_year)
            .map(|year| year + 1)
            .filter(|into| start.is_some() || first_known != Some(*into))
            .filter_map(|into| {
                person
                    .carryover
                    .get(&into)?
                    .calculated_with
                    .as_ref()?
                    .computed_for
            })
            .collect();
        for then in others {
            mark_other_settings(person, then, current, old);
        }
        remove_before_start(person, start);
    }
}

/// Marks the years of `who`, just calculated with `used`, that something else applies to now,
/// because another computer changed it while they were calculated.
///
/// The notes alone do not tell: the ones that stand now may be those of the other computer.
pub(in crate::app) fn mark_superseded(
    history: &mut PensumHistory,
    who: Person,
    used: &Basis,
    files: &OtherFiles,
    current_year: i32,
) {
    // The other computer may also have left its note here.
    mark_outdated(history, who, &files.settings, &files.team, current_year);
    if let (Some(person), Some((current, old))) = (
        entry_mut(history, who),
        old_carryover(who, &files.settings, &files.team),
    ) && let Some(now) = Basis::new(person, who, files)
    {
        let first = now.replaced_years(person, current_year).find(|&year| {
            !is_same_input(&used.of_year(year), &now.of_year(year))
                || now.is_built_on_other(person, year)
        });
        mark_from(person, first);
        mark_from(person, used.first_other_typed(old));
        mark_other_settings(person, used.computed_for, current, old);
    }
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
        let start = current.first_work_day;
        stale_from(person, first_known_year(person, start, old));
        remove_until_start(person, start);
        for result in person.carryover.values_mut() {
            result.vacation_days_per_year = None;
        }
    }
}
