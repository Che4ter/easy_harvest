//! Loading the pensum history and making entries from the fields of older versions.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::super::pensum_follow_up::{BookedParts, FollowUp};
use super::super::person::Person;
use super::HISTORY_UNUSABLE;
use super::form::{ListEntry, PensumEdit};
use super::marks::basis;
use super::old_fields::OldFieldsChanged;
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::pensum_history::{
    ComputedCarryover, ComputedFor, PensumHistory, PersonPensum,
};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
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
    /// The banner said that the file is missing or cannot be used now, and it still is so.
    pub(super) is_loss_told: bool,
    /// The settings were read from a file or entered by the user. Defaults in place of a file
    /// that is missing or unusable say nothing about anybody and are never taken over.
    pub(super) settings_known: bool,
    /// Which files do not have the changes of the old fields yet.
    pub(super) unsaved: OldFieldsChanged,
    /// The user's entry from the folder used before, when their settings went along to one
    /// without: taken over in place of an entry made from the old fields.
    pub(super) own_before: Option<PersonPensum>,
    /// Members who left the team while the app ran and whose entry could not be removed yet.
    pub(in crate::app) gone: BTreeSet<i64>,
    /// The form that is open on a list of the settings or of the vacation page. Goes with the
    /// history it changes.
    pub(in crate::app) edit: Option<PensumEdit>,
    /// The entry of such a list or of the overtime page that is deleted once the user confirms
    /// it. Beside `edit`, so that asking closes no form.
    pub(in crate::app) question: Option<(Person, ListEntry)>,
    /// What was found after the last change of each person. Goes with the history that changed.
    pub(in crate::app) follow_ups: HashMap<Person, FollowUp>,
    /// Which part of a day the bookings are that the user had corrected. Not stored.
    pub(in crate::app) booked_parts: BookedParts,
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
            is_loss_told: false,
            settings_known,
            unsaved: OldFieldsChanged::default(),
            own_before: None,
            gone: BTreeSet::new(),
            edit: None,
            question: None,
            follow_ups: HashMap::new(),
            booked_parts: BookedParts::new(),
        }
    }

    /// Closes what is open on the lists: their page, its year or the account is left.
    pub(in crate::app) fn close_lists(&mut self) {
        self.edit = None;
        self.question = None;
    }

    pub(in crate::app) fn is_list_busy(&self) -> bool {
        self.edit.is_some() || self.question.is_some()
    }

    /// Has the next look at a history file that cannot be used told again: the banner is about to
    /// be cleared.
    pub(in crate::app) fn tell_loss_again(&mut self) {
        self.is_loss_told = false;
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
        extra_vacation: ExtraVacationDays::default(),
    }
}

/// The entry of a person of whom only the old fields are known. Typed carryovers stay there. The
/// `days_per_year` of this moment are noted: no file says later which number the years had.
fn adopted(
    share: f64,
    carryover: &BTreeMap<i32, YearCarryover>,
    days_per_year: u32,
    computed_for: ComputedFor,
) -> PersonPensum {
    let person = constant(old_percentage(share));
    let hours = WorkHours {
        weekly: computed_for.weekly_hours,
        pensum: person.pensum.clone(),
    };
    let carryover: BTreeMap<_, _> = carryover
        .iter()
        .filter(|(_, entry)| !entry.is_user_defined)
        .map(|(&year, entry)| {
            let computed = ComputedCarryover {
                vacation_days: entry.vacation_days(year, &hours),
                overtime_hours: entry.overtime_hours,
                adopted: true,
                vacation_days_per_year: Some(days_per_year),
                calculated_with: None,
            };
            (year, computed)
        })
        .collect();
    PersonPensum {
        computed_for: (!carryover.is_empty()).then_some(computed_for),
        carryover,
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
            let days_per_year = settings.total_holiday_days_per_year;
            let (share, old) = (settings.work_percentage, &settings.carryover);
            adopted(share, old, days_per_year, current)
        })
    });
    for member in &team.members {
        let entry = history.members.entry(member.harvest_user_id);
        entry.or_insert_with(|| {
            let current = basis(settings, member.first_work_day);
            let days_per_year = member.total_holiday_days_per_year;
            let (share, old) = (member.work_percentage, &member.carryover);
            adopted(share, old, days_per_year, current)
        });
    }
}
