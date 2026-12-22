//! Loading the pensum history, making entries from the fields of older versions, and noticing
//! that computed carryovers belong to other settings than today's.

use std::collections::BTreeMap;

use super::{HISTORY_UNUSABLE, is_same};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::pensum_history::{
    ComputedCarryover, ComputedFor, PensumHistory, PersonPensum,
};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::Date;
use easy_harvest_store::io::{CorruptFile, LoadProblem};
use easy_harvest_store::pensum_history::HistoryFile;
use easy_harvest_store::{StoreError, Tracked};

/// Why the history cannot be used. `Display` is the text the settings show.
#[derive(Debug, thiserror::Error)]
pub(super) enum HistoryProblem {
    #[error(
        "The file pensum_history.json is missing. If your data folder is synced, wait until the file is there."
    )]
    Missing,
    #[error("The file pensum_history.json is damaged. Backup: {0}")]
    Damaged(CorruptFile),
    #[error("The file pensum_history.json could not be read: {0}")]
    Unreadable(#[source] StoreError),
}

/// The pensum history and what is known about the files around it.
#[derive(Debug)]
pub struct PensumState {
    /// In place of a history that cannot be used there is only the reason, so no save can write
    /// it. Changed and saved only by `EasyHarvest::change_history`.
    pub(super) history: Result<Tracked<PensumHistory>, HistoryProblem>,
    /// The history was found in its file or written to it.
    pub(super) in_file: bool,
    /// The settings were read from a file or entered by the user. Defaults in place of a file
    /// that is missing or unusable say nothing about anybody and are never taken over.
    pub(super) settings_known: bool,
    /// Which files do not have the changes of the old fields yet.
    pub(super) unsaved: OldFieldsChanged,
    /// The user's entry from the folder used before, when their settings went along to one
    /// without: taken over in place of an entry made from the old fields.
    pub(super) own_before: Option<PersonPensum>,
}

impl PensumState {
    /// Reads the history from the data folder of `settings`.
    pub(in crate::app) fn load(settings: &Settings, settings_known: bool) -> Self {
        let (history, file) = easy_harvest_store::pensum_history::load(&settings.data_dir);
        let in_file = matches!(file, HistoryFile::Found);
        let problem = match file {
            HistoryFile::Found => None,
            HistoryFile::Missing => settings
                .pensum_history_since
                .map(|_| HistoryProblem::Missing),
            HistoryFile::Unusable(LoadProblem::Corrupt(corrupt)) => {
                Some(HistoryProblem::Damaged(corrupt))
            }
            HistoryFile::Unusable(LoadProblem::Unreadable(e)) => {
                Some(HistoryProblem::Unreadable(e))
            }
        };
        Self {
            history: problem.map_or(Ok(history), Err),
            in_file,
            settings_known,
            unsaved: OldFieldsChanged::default(),
            own_before: None,
        }
    }

    /// Says whether the settings are real; returns what was known before.
    pub(in crate::app) fn set_settings_known(&mut self, is_known: bool) -> bool {
        std::mem::replace(&mut self.settings_known, is_known)
    }

    /// The banner line while the history cannot be used.
    pub(super) fn banner(&self) -> Option<String> {
        self.history.is_err().then(|| HISTORY_UNUSABLE.to_owned())
    }
}

/// Which of the files that hold the old fields have to be saved.
#[derive(Debug, Default)]
pub(in crate::app) struct OldFieldsChanged {
    pub(in crate::app) settings: bool,
    pub(in crate::app) team: bool,
}

/// An old percentage field as a pensum; 0 and values out of range count as 100 %.
pub(in crate::app) fn old_percentage(share: f64) -> Percentage {
    Percentage::new(share).unwrap_or(Percentage::FULL)
}

/// A person whose pensum never changed and who has no computed carryover.
pub(super) fn constant(percentage: Percentage) -> PersonPensum {
    PersonPensum {
        pensum: Pensum::constant(percentage),
        mirrored: percentage,
        carryover: BTreeMap::new(),
        recalculate_from: None,
        computed_for: None,
    }
}

/// The entry of a person of whom only the old fields are known. Typed carryovers stay there.
fn adopted(
    share: f64,
    carryover: &BTreeMap<i32, YearCarryover>,
    computed_for: ComputedFor,
) -> PersonPensum {
    let person = constant(old_percentage(share));
    let hours = WorkHours {
        weekly: computed_for.weekly_hours,
        pensum: person.pensum.clone(),
    };
    let carryover = carryover
        .iter()
        .filter(|(_, entry)| !entry.is_user_defined)
        .map(|(&year, entry)| {
            let computed = ComputedCarryover {
                vacation_days: entry.vacation_days(year, &hours),
                overtime_hours: entry.overtime_hours,
                adopted: true,
            };
            (year, computed)
        })
        .collect();
    PersonPensum {
        carryover,
        computed_for: Some(computed_for),
        ..person
    }
}

/// Adds an entry for everyone who has none; for the user it is `own_before` when there is one.
pub(super) fn adopt_missing(
    history: &mut PensumHistory,
    own_before: Option<&PersonPensum>,
    settings: &Settings,
    team: &TeamSettings,
) {
    history.own.get_or_insert_with(|| {
        own_before.cloned().unwrap_or_else(|| {
            let current = basis(settings, settings.first_work_day);
            adopted(settings.work_percentage, &settings.carryover, current)
        })
    });
    for member in &team.members {
        let entry = history.members.entry(member.harvest_user_id);
        entry.or_insert_with(|| {
            let current = basis(settings, member.first_work_day);
            adopted(member.work_percentage, &member.carryover, current)
        });
    }
}

/// What a carryover calculated now belongs to, for someone who started on `first_work_day`.
fn basis(settings: &Settings, first_work_day: Option<Date>) -> ComputedFor {
    ComputedFor {
        first_work_day,
        weekly_hours: settings.total_weekly_hours,
    }
}

/// Everyone with an entry, with the settings their carryovers have to belong to and the old
/// carryover field.
fn everyone_mut<'a>(
    history: &'a mut PensumHistory,
    settings: &'a Settings,
    team: &'a TeamSettings,
) -> impl Iterator<
    Item = (
        &'a mut PersonPensum,
        ComputedFor,
        &'a BTreeMap<i32, YearCarryover>,
    ),
> {
    let own = history.own.iter_mut().map(|person| {
        let current = basis(settings, settings.first_work_day);
        (person, current, &settings.carryover)
    });
    let members = history.members.iter_mut().filter_map(|(&id, person)| {
        let member = team.member(id)?;
        let current = basis(settings, member.first_work_day);
        Some((person, current, &member.carryover))
    });
    own.chain(members)
}

/// Whether the computed carryovers belong to other settings than `current`.
fn is_outdated(person: &PersonPensum, current: ComputedFor) -> bool {
    !person.carryover.is_empty()
        && person.computed_for.is_some_and(|then| {
            then.first_work_day != current.first_work_day
                || !is_same(then.weekly_hours, current.weekly_hours)
        })
}

/// Whether [`mark_outdated`] would mark anyone.
pub(super) fn has_outdated(
    history: &mut PensumHistory,
    settings: &Settings,
    team: &TeamSettings,
) -> bool {
    everyone_mut(history, settings, team).any(|(person, current, _)| is_outdated(person, current))
}

/// Marks the computed carryovers of everyone whose first work day or full-time week was changed
/// by an older version or on another computer: they are calculated again from the first year on.
/// Notes the current values where nothing computed belongs to others.
pub(super) fn mark_outdated(history: &mut PensumHistory, settings: &Settings, team: &TeamSettings) {
    for (person, current, old) in everyone_mut(history, settings, team) {
        if !is_outdated(person, current) {
            if person.carryover.is_empty() || person.computed_for.is_none() {
                person.computed_for = Some(current);
            }
            continue;
        }
        let typed = old.iter().filter(|(_, entry)| entry.is_user_defined);
        // Nothing is carried into the first work year, so it is known too.
        let first = current.first_work_day.map(Date::year);
        let known = person.carryover.keys().chain(typed.map(|(year, _)| year));
        person.recalculate_from = known
            .copied()
            .chain(first)
            .chain(person.recalculate_from)
            .min();
    }
}
