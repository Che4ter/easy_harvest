//! Which computed carryovers are due. Nothing is remembered about a change: the note in each result
//! says what it was calculated with, and it is due when something else applies now, however that
//! came in. What a note cannot tell is said by [`ComputedCarryover::stale`].

use std::collections::{BTreeMap, BTreeSet};

use super::super::person::vacation_tasks;
use super::{EasyHarvest, Person, entry_mut, is_same};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Difference, Pensum, WorkHours};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::{
    CalculatedWith, Carried, ComputedCarryover, ComputedFor, PensumHistory, PersonPensum,
    TypedVacation,
};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::Date;

/// The files besides the history that carryovers are calculated from, as they are in memory.
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct OtherFiles<'a> {
    pub(in crate::app) settings: &'a Settings,
    pub(in crate::app) team: &'a TeamSettings,
    /// Those of the user; a member has their own in the team.
    pub(in crate::app) adjustments: &'a OvertimeAdjustmentStore,
    pub(in crate::app) read: JustRead,
}

/// What is known of the file with the user's adjustments.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(in crate::app) enum AdjustmentsFile {
    Read,
    /// It is still missing after so long that there is none, or none any more: nothing in it counts.
    Gone,
    /// It is missing or cannot be used, maybe because it is still being synced.
    #[default]
    Unknown,
}

/// Which of these files the last look has read. What is in memory of another one may be older than
/// the results, so they are not compared with it.
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct JustRead {
    pub(in crate::app) settings: bool,
    pub(in crate::app) team: bool,
    pub(in crate::app) adjustments: AdjustmentsFile,
}

impl JustRead {
    pub(in crate::app) const NOTHING: Self = Self {
        settings: false,
        team: false,
        adjustments: AdjustmentsFile::Unknown,
    };

    /// As if every file that may still come had been read. One that is gone stays so.
    fn or_in_memory(self) -> Self {
        Self {
            settings: true,
            team: true,
            adjustments: match self.adjustments {
                AdjustmentsFile::Unknown => AdjustmentsFile::Read,
                known => known,
            },
        }
    }

    /// A member without own tasks has those in the settings.
    fn has_tasks_of(self, who: Person) -> bool {
        match who {
            Person::Own => self.settings,
            Person::Member(_) => self.settings && self.team,
        }
    }

    /// Whether the file with the typed carryovers and the first work day of `who` was read.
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
pub(super) fn computed_for(settings: &Settings, first_work_day: Option<Date>) -> ComputedFor {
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
    Some((computed_for(settings, first_work_day), carryover))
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

/// With the start day that was lost entered again, the figure that was given back is still the one
/// that was typed: no change and no "Recalculate All" replaces it, only its delete button does.
fn kept_years(person: &PersonPensum, first_work_day: Option<Date>) -> impl Iterator<Item = i32> {
    let is_given_back = move |year: &i32, typed: Carried| {
        person.carryover.get(year).is_some_and(|result| {
            let day = belongs_to(result).and_then(|then| then.first_work_day);
            let is_same_day = day == first_work_day;
            result.adopted && is_same_day && Carried::from(result) == typed
        })
    };
    let typed = person.typed_vacation.iter();
    typed
        .filter(move |(year, vacation)| {
            let typed = typed_figure(vacation);
            typed.is_some_and(|typed| first_work_day.is_none() || is_given_back(year, typed))
        })
        .map(|(&year, _)| year)
}

/// What the user typed for a year, if the history has both parts of it.
fn typed_figure(vacation: &TypedVacation) -> Option<Carried> {
    Some(Carried {
        vacation_days: vacation.vacation_days,
        overtime_hours: vacation.overtime_hours?,
    })
}

/// What counts without a file with adjustments.
static NO_ADJUSTMENTS: OvertimeAdjustmentStore = OvertimeAdjustmentStore {
    next_id: 0,
    years: BTreeMap::new(),
};

/// What the carryovers of a person are calculated from.
#[derive(Debug)]
pub(in crate::app) struct Inputs<'a> {
    who: Person,
    person: &'a PersonPensum,
    read: JustRead,
    computed_for: ComputedFor,
    old: &'a OldCarryover,
    /// The years whose carryover no calculation replaces.
    typed: BTreeSet<i32>,
    adjustments: &'a OvertimeAdjustmentStore,
    vacation_task_ids: BTreeSet<i64>,
}

impl<'a> Inputs<'a> {
    /// What applies to `who` now; `None` for someone who is not in the team.
    pub(in crate::app) fn new(
        who: Person,
        person: &'a PersonPensum,
        files: OtherFiles<'a>,
    ) -> Option<Self> {
        let (computed_for, old) = old_carryover(who, files.settings, files.team)?;
        let adjustments = match who {
            // Each computer may still have others in memory, and would replace the results of the
            // other one again and again.
            Person::Own if files.read.adjustments == AdjustmentsFile::Gone => &NO_ADJUSTMENTS,
            Person::Own => files.adjustments,
            Person::Member(id) => &files.team.member(id)?.overtime_adjustments,
        };
        let tasks = vacation_tasks(who, files.settings, files.team)?;
        Some(Self {
            who,
            person,
            read: files.read,
            computed_for,
            old,
            typed: typed_years_of(person, computed_for.first_work_day, old),
            adjustments,
            vacation_task_ids: tasks.iter().copied().collect(),
        })
    }

    /// What `year` is calculated with.
    pub(in crate::app) fn of_year(&self, year: i32) -> CalculatedWith {
        CalculatedWith {
            pensum: self.person.pensum.of_year(year),
            // The sum of nothing is -0.
            extra_days: self.person.extra_vacation.total(year) + 0.0,
            computed_for: Some(self.computed_for),
            adjustments: Some(self.adjustments.adjustments_total(year) + 0.0),
            vacation_task_ids: Some(self.vacation_task_ids.clone()),
            carried: Some(self.carried_into(year)),
        }
    }

    fn carried_into(&self, year: i32) -> Carried {
        if let Some(entry) = self.old.get(&year).filter(|entry| entry.is_user_defined) {
            let hours = WorkHours {
                weekly: self.computed_for.weekly_hours,
                pensum: self.person.pensum.clone(),
            };
            return Carried {
                vacation_days: self.person.vacation_days_into(year, entry, &hours),
                overtime_hours: entry.overtime_hours,
            };
        }
        let result = self.person.carryover.get(&year);
        result.map_or_default(Carried::from)
    }

    /// The past years that lead to a result a calculation may put there: no year whose result was
    /// typed and, without a first work day, none without a result and none that began with one.
    fn past_years(&self, this_year: i32) -> impl Iterator<Item = i32> {
        let results = &self.person.carryover;
        let first = self.computed_for.first_work_day.map(Date::year);
        let first_known = results.keys().next().map(|into| into - 1);
        (first.or(first_known).unwrap_or(this_year)..this_year).filter(move |year| {
            let into = year + 1;
            !self.typed.contains(&into)
                && (first.is_some() || results.contains_key(&into))
                && !self.has_lost_start(*year)
        })
    }

    /// The first past year whose result is wrong.
    pub(in crate::app) fn outdated_from(&self, this_year: i32) -> Option<i32> {
        self.past_years(this_year)
            .find(|&year| self.is_outdated(year))
    }

    /// The past years whose result is wrong or builds on a wrong one. A typed carryover ends that:
    /// the years after it build on what was typed.
    pub(in crate::app) fn wrong_years(&self, this_year: i32) -> BTreeSet<i32> {
        let mut wrong = BTreeSet::new();
        let mut before = None;
        for year in self.past_years(this_year) {
            let builds_on_wrong = before.is_some_and(|before| {
                wrong.contains(&before) && self.typed.range(before + 1..=year).next().is_none()
            });
            if builds_on_wrong || self.is_outdated(year) {
                wrong.insert(year);
            }
            before = Some(year);
        }
        wrong
    }

    /// The first year whose carryover cannot be calculated because no start day is known: it was
    /// calculated with one that is lost, or it is removed and nothing says it may be calculated.
    pub(in crate::app) fn waiting_for_start(&self, this_year: i32) -> Option<i32> {
        if self.computed_for.first_work_day.is_some() {
            return None;
        }
        let results = &self.person.carryover;
        let first = *results.keys().next()?;
        (first..=this_year).find(|into| {
            let waits = match results.get(into) {
                Some(_) => self.has_lost_start(into - 1) && self.is_outdated(into - 1),
                None => *into < this_year,
            };
            waits && !self.typed.contains(into)
        })
    }

    /// The past years to calculate, in order; the result of a year is carried into the next one. A
    /// year is calculated when its result
    ///
    /// - is missing, if the person had started by then,
    /// - is outdated or builds on one that is, or
    /// - belongs to last year, so that late bookings count; not when it was taken over from an older
    ///   version.
    pub(in crate::app) fn years_to_compute(&self, this_year: i32) -> Vec<i32> {
        let wrong = self.wrong_years(this_year);
        self.past_years(this_year)
            .filter(|&year| {
                let result = self.person.carryover.get(&(year + 1));
                wrong.contains(&year)
                    || result.is_none_or(|result| year + 1 == this_year && !result.adopted)
            })
            .collect()
    }

    /// Whether the result of `year` is stale or was calculated with something else than what applies
    /// now, or `year` has extra days and no result yet.
    fn is_outdated(&self, year: i32) -> bool {
        let result = self.person.carryover.get(&(year + 1));
        if result.is_some_and(|result| result.stale) {
            return true;
        }
        let extra_days = self.person.extra_vacation.total(year);
        let Some(then) = result.and_then(|result| result.calculated_with.as_ref()) else {
            // Extra days are always noted.
            return !is_same(extra_days, 0.0);
        };
        let (read, who, current) = (self.read, self.who, self.computed_for);
        let tasks = then.vacation_task_ids.as_ref();
        let has_other_settings = tasks.is_some_and(|then| *then != self.vacation_task_ids)
            || then.computed_for.is_some_and(|then| {
                // One that is lost is no reason: nobody entered anything.
                let has_start = current.first_work_day.is_some();
                (has_start && then.first_work_day != current.first_work_day)
                    || !is_same(then.weekly_hours, current.weekly_hours)
            });
        let adjustments = self.adjustments.adjustments_total(year);
        let has_other_adjustments = then
            .adjustments
            .is_some_and(|then| !is_same(then, adjustments));
        let is_built_on_other = then.carried.is_some_and(|then| {
            let now = self.carried_into(year);
            !is_same(then.vacation_days, now.vacation_days)
                || !is_same(then.overtime_hours, now.overtime_hours)
        });
        then.pensum != self.person.pensum.of_year(year)
            || !is_same(then.extra_days, extra_days)
            || (read.has_tasks_of(who) && !self.is_beginning(year, then) && has_other_settings)
            || (has_other_adjustments && self.compares_adjustments(year))
            || (read.has_typed_of(who) && is_built_on_other)
    }

    /// Whether other adjustments in `year` have it calculated again. Should a file that is gone come
    /// back after all, nothing would bring back a figure that was taken over.
    fn compares_adjustments(&self, year: i32) -> bool {
        let mut later = self.person.carryover.range(year + 1..);
        match self.read.adjustments_of(self.who) {
            AdjustmentsFile::Read => true,
            AdjustmentsFile::Gone => !later.any(|(_, result)| result.adopted),
            AdjustmentsFile::Unknown => false,
        }
    }

    /// Whether the result of `year` is where the calculation begins without a first work day, and
    /// nobody knows what it was built on: calculated again, it would lose what came before.
    fn is_beginning(&self, year: i32, then: &CalculatedWith) -> bool {
        self.computed_for.first_work_day.is_none()
            && first_known_year(self.person, None, self.old) == Some(year + 1)
            && then.carried.is_none()
    }

    /// Whether the result of `year` belongs to a first work day after its 1 January that is not known
    /// any more: calculated again, the time before that day would count as missed work.
    fn has_lost_start(&self, year: i32) -> bool {
        let result = self.person.carryover.get(&(year + 1));
        let start = result.and_then(|result| belongs_to(result)?.first_work_day);
        self.computed_for.first_work_day.is_none() && start > Date::new(year, 1, 1)
    }
}

impl EasyHarvest {
    /// What the carryovers of `who` are calculated from; `None` while that is not known.
    pub(in crate::app) fn carryover_inputs(&self, who: Person) -> Option<Inputs<'_>> {
        self.inputs_with(who, self.pensum.read)
    }

    fn inputs_with(&self, who: Person, read: JustRead) -> Option<Inputs<'_>> {
        // Defaults in place of unknown settings say nothing about the carryovers.
        let person = self
            .person_pensum(who)
            .filter(|_| self.pensum.settings_known)?;
        let files = OtherFiles {
            read,
            ..self.other_files()
        };
        Inputs::new(who, person, files)
    }

    /// Whether the user typed what is carried into `year`, also when only the history still has it.
    pub(crate) fn is_typed_carryover(&self, who: Person, year: i32) -> bool {
        let inputs = self.carryover_inputs(who);
        inputs.is_some_and(|inputs| inputs.typed.contains(&year))
    }

    /// The first past year of `who` whose result is known to be wrong.
    pub(in crate::app) fn outdated_from(&self, who: Person) -> Option<i32> {
        let inputs = self.carryover_inputs(who)?;
        inputs.outdated_from(self.now.date().year())
    }

    /// The past years of `who` whose result is known to be wrong or builds on a wrong one.
    pub(in crate::app) fn wrong_years(&self, who: Person) -> BTreeSet<i32> {
        let inputs = self.carryover_inputs(who);
        inputs.map_or_default(|inputs| inputs.wrong_years(self.now.date().year()))
    }

    /// Whether a result of `who` is wrong when everything in memory counts, also what could not be
    /// read lately.
    pub(super) fn is_outdated_in_memory(&self, who: Person) -> bool {
        let inputs = self.inputs_with(who, self.pensum.read.or_in_memory());
        let this_year = self.now.date().year();
        inputs.is_some_and(|inputs| inputs.outdated_from(this_year).is_some())
    }
}

/// Has every result calculated again that the years from `year` on led to, also one that was taken
/// over: for a change that their notes do not tell.
pub(in crate::app) fn stale_from(person: &mut PersonPensum, year: Option<i32>) {
    if let Some(year) = year {
        let results = person.carryover.iter_mut();
        for (_, result) in results.filter(|(into, _)| **into > year) {
            result.stale = true;
        }
    }
}

/// [`stale_from`] for a change of `year` alone: it leads to nothing beyond the next carryover of
/// `who` that is typed. The figure below that one counts again if the typed one goes.
pub(in crate::app) fn stale_after(
    history: &mut PensumHistory,
    who: Person,
    year: i32,
    files: OtherFiles<'_>,
) {
    let (Some(person), Some((current, old))) = (
        entry_mut(history, who),
        old_carryover(who, files.settings, files.team),
    ) else {
        return;
    };
    let typed = typed_years_of(person, current.first_work_day, old);
    stale_up_to_typed(person, &typed, year);
}

/// Has the results that `year` led to calculated again, up to the next of the `typed` carryovers.
fn stale_up_to_typed(person: &mut PersonPensum, typed: &BTreeSet<i32>, year: i32) {
    let end = typed.range(year + 1..).next().copied().unwrap_or(i32::MAX);
    for (_, result) in person.carryover.range_mut(year + 1..=end) {
        result.stale = true;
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

/// Removes what was calculated into the first work year of `who` or an earlier one, once that year is
/// known: nothing is carried there, and no calculation replaces it. The job of a computer that did
/// not know the first work day yet can bring it back. What was taken over with this first work day
/// stays. The result of the first work year is one of this day from now on, so that nothing
/// calculates it from 1 January should the day be lost before a job has used it.
pub(in crate::app) fn remove_before_start(
    history: &mut PensumHistory,
    who: Person,
    files: OtherFiles<'_>,
) {
    let old = old_carryover(who, files.settings, files.team);
    let current = old.filter(|_| files.read.has_typed_of(who));
    let (Some((current, old)), Some(person)) = (current, entry_mut(history, who)) else {
        return;
    };
    let Some(day) = current.first_work_day else {
        return remove_before_lost_start(person, old);
    };
    person.carryover.retain(|&year, result| {
        let is_of_this_start =
            belongs_to(result).is_none_or(|then| then.first_work_day == Some(day));
        year > day.year() || (result.adopted && is_of_this_start)
    });
    let into = day.year() + 1;
    let typed = person.typed_vacation.get(&into).and_then(typed_figure);
    let has_entry = typed_years(old).contains(&into);
    if let Some(result) = person.carryover.get_mut(&into)
        && let Some(note) = &mut result.calculated_with
        && let Some(then) = &mut note.computed_for
        && then.first_work_day != Some(day)
    {
        then.first_work_day = Some(day);
        result.stale = true;
        // Typed for another start day, and no entry says that it counts for this one too.
        result.adopted &= has_entry || typed != Some(Carried::from(&*result));
    }
}

/// What `result` belongs to, if its note tells.
fn belongs_to(result: &ComputedCarryover) -> Option<ComputedFor> {
    result.calculated_with.as_ref()?.computed_for
}

/// Removes what a computer that never saw the lost first work day calculated from 1 January into
/// that year or an earlier one. The result of the first work year still tells the day; another one, or
/// one below a typed carryover, can have an older note.
fn remove_before_lost_start(person: &mut PersonPensum, old: &OldCarryover) {
    let typed = typed_years_of(person, None, old);
    let results = person.carryover.iter();
    let calculated = results.filter(|(into, _)| !typed.contains(into));
    let starts = calculated.filter_map(|(&into, result)| {
        let day = belongs_to(result)?.first_work_day?;
        (day.year() + 1 == into).then_some(day)
    });
    let Some(day) = starts.max() else {
        return;
    };
    person.carryover.retain(|&year, result| {
        let has_start = belongs_to(result).is_none_or(|then| then.first_work_day.is_some());
        year > day.year() || result.adopted || has_start
    });
}

/// Gives `who` back what they typed for a year when neither the entry nor a start day is in the
/// settings any more: this version empties no start day, so an older one on another computer has
/// written the settings it had in memory. The figure is kept as one that was taken over, because
/// nothing can calculate it again.
pub(super) fn restore_typed(history: &mut PensumHistory, who: Person, files: OtherFiles<'_>) {
    let Some(person) = entry_mut(history, who) else {
        return;
    };
    let Some((current, old)) = old_carryover(who, files.settings, files.team) else {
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
            let carried = typed_figure(vacation)?;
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
        let inputs = Inputs::new(who, person, files);
        let result = ComputedCarryover {
            vacation_days: carried.vacation_days,
            overtime_hours: carried.overtime_hours,
            adopted: true,
            vacation_days_per_year: None,
            stale: false,
            calculated_with: inputs.map(|inputs| CalculatedWith {
                computed_for: before.or(Some(current)),
                adjustments: None,
                carried: None,
                ..inputs.of_year(year - 1)
            }),
        };
        person.carryover.insert(year, result);
    }
}

/// Has the years calculated again in which the pensum differs from `before`, and those that build on
/// them, also after a year without a result.
pub(super) fn follow_changed_pensum(
    person: &mut PersonPensum,
    before: &Pensum,
    first_work_day: Option<Date>,
    old: &OldCarryover,
) {
    let first = match person.pensum.first_difference(before) {
        None => return,
        Some(Difference::FromStart) => first_known_year(person, first_work_day, old),
        Some(Difference::From(date)) => Some(date.year()),
    };
    // Nothing of an earlier year is in a figure: the first known one is not calculated from it.
    let start = first_work_day.map(Date::year);
    let start = start.or_else(|| Some(first_known_year(person, None, old)? - 1));
    let last = person.carryover.keys().next_back().copied();
    let (Some(first), Some(start), Some(last)) = (first, start, last) else {
        return;
    };
    let typed = typed_years_of(person, first_work_day, old);
    for year in first.max(start)..last {
        if person.pensum.of_year(year) != before.of_year(year) {
            stale_up_to_typed(person, &typed, year);
        }
    }
}

/// Gives each result of `who` without a note its note, and completes a note with the parts that are
/// not known. Only with files that were just read together with the history: a result another
/// computer replaced meanwhile would be written back. Only what was read now is noted: a file that
/// comes later would look like a change.
pub(in crate::app) fn complete_notes(
    history: &mut PensumHistory,
    who: Person,
    files: OtherFiles<'_>,
) {
    let read = files.read;
    let Some(person) = entry_mut(history, who) else {
        return;
    };
    let years = person.carryover.keys();
    let inputs = Inputs::new(who, person, files);
    let applies = inputs.map(|inputs| years.map(|into| inputs.of_year(into - 1)).collect());
    let applies: Vec<_> = applies.unwrap_or_default();
    for (result, now) in person.carryover.values_mut().zip(applies) {
        let note = result.calculated_with.get_or_insert(CalculatedWith {
            pensum: now.pensum,
            // Known to be missing, because they are always noted.
            extra_days: 0.0,
            computed_for: None,
            adjustments: None,
            vacation_task_ids: None,
            carried: None,
        });
        if read.has_tasks_of(who) {
            note.computed_for = note.computed_for.or(now.computed_for);
            note.vacation_task_ids = note.vacation_task_ids.take().or(now.vacation_task_ids);
        }
        if read.adjustments_of(who) != AdjustmentsFile::Unknown {
            note.adjustments = note.adjustments.or(now.adjustments);
        }
    }
}

/// Has every result of `who` calculated from scratch: with the vacation days per year in the
/// settings, not the ones each year was calculated with. What was carried into the first work year
/// or an earlier one goes, because no calculation replaces it, except what the user typed.
pub(in crate::app) fn start_over(history: &mut PensumHistory, who: Person, files: OtherFiles<'_>) {
    if let (Some(person), Some((current, old))) = (
        entry_mut(history, who),
        old_carryover(who, files.settings, files.team),
    ) {
        let start = current.first_work_day;
        stale_from(person, first_known_year(person, start, old));
        if let Some(first) = start {
            let kept: BTreeSet<_> = kept_years(person, start).collect();
            let results = &mut person.carryover;
            results.retain(|year, _| *year > first.year() || kept.contains(year));
        }
        for result in person.carryover.values_mut() {
            result.vacation_days_per_year = None;
        }
    }
}
