//! Loading the pensum history and making entries from the fields of older versions.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use super::super::pensum_follow_up::{BookedParts, FollowUp};
use super::super::person::Person;
use super::due::{JustRead, computed_for};
use super::form::{ListEntry, PensumEdit};
use super::old_fields::OldFieldsChanged;
use super::{HISTORY_MISSING, HISTORY_MISSING_HERE, HISTORY_UNUSABLE, HISTORY_UNUSABLE_HERE};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::pensum_history::{
    CalculatedWith, ComputedCarryover, ComputedFor, PensumHistory, PersonPensum,
};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_store::io::{CorruptFile, LoadProblem};
use easy_harvest_store::pensum_history::HistoryFile;
use easy_harvest_store::{NotTakenOver, StoreError, Tracked};

/// Why the history cannot be used. `Display` is the text the settings show.
#[derive(Debug, Clone, thiserror::Error)]
pub(super) enum HistoryProblem {
    /// The settings say that there is one.
    #[error(
        "The file pensum_history.json is missing. The app looks for it again whenever you open a page."
    )]
    Missing,
    #[error("The file pensum_history.json is damaged. Backup: {0}")]
    Damaged(CorruptFile),
    /// The setup looks at it without a trace, so there is no backup.
    #[error(
        "The file pensum_history.json is not complete. OneDrive may still be loading it. The app looks again by itself."
    )]
    Half,
    #[error("The file pensum_history.json could not be read: {0}")]
    Unreadable(#[source] Arc<StoreError>),
}

impl HistoryProblem {
    /// What is shown in place of a balance.
    pub(super) fn notice(&self) -> &'static str {
        match self {
            Self::Missing => HISTORY_MISSING,
            Self::Damaged(_) | Self::Half | Self::Unreadable(_) => HISTORY_UNUSABLE,
        }
    }

    /// [`Self::notice`] where the way out stands right below.
    pub(super) fn notice_here(&self) -> &'static str {
        match self {
            Self::Missing => HISTORY_MISSING_HERE,
            Self::Damaged(_) | Self::Half | Self::Unreadable(_) => HISTORY_UNUSABLE_HERE,
        }
    }
}

impl From<LoadProblem> for HistoryProblem {
    fn from(problem: LoadProblem) -> Self {
        match problem {
            LoadProblem::Corrupt(corrupt) => Self::Damaged(corrupt),
            LoadProblem::Unreadable(e) => Self::Unreadable(Arc::new(e)),
        }
    }
}

/// The history as the setup finds it in a data folder.
#[derive(Debug, Clone)]
pub(in crate::app) struct FoundHistory(Result<Tracked<PensumHistory>, HistoryProblem>);

impl FoundHistory {
    /// Reads the history in `data_dir`, without writing anything.
    pub(in crate::app) fn read(data_dir: &Path) -> Self {
        let mut history = Tracked::<PensumHistory>::default();
        Self(match history.take_over(data_dir) {
            Ok(()) => Ok(history),
            Err(NotTakenOver::Missing) => Err(HistoryProblem::Missing),
            Err(NotTakenOver::Unreadable(e)) => Err(HistoryProblem::Unreadable(Arc::new(e))),
            Err(NotTakenOver::Damaged(_)) => Err(HistoryProblem::Half),
        })
    }

    pub(in crate::app) const fn missing() -> Self {
        Self(Err(HistoryProblem::Missing))
    }

    /// Whether the file is there, in whatever state.
    pub(in crate::app) fn is_there(&self) -> bool {
        !matches!(self.0, Err(HistoryProblem::Missing))
    }
}

/// Who makes a change of the history.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Changer {
    #[default]
    App,
    User,
}

/// The pensum history and what is known about the files around it.
#[derive(Debug)]
pub(crate) struct PensumState {
    /// In place of a history that cannot be used there is only the reason, so no save can write
    /// it. Changed and saved only by `EasyHarvest::change_history`.
    pub(super) history: Result<Tracked<PensumHistory>, HistoryProblem>,
    /// The history was found in its file or written to it.
    pub(super) in_file: bool,
    /// The banner said that the file is missing or cannot be used now, and it still is so.
    pub(super) is_loss_told: bool,
    /// Set by `by_user` for the next change.
    pub(super) next_change: Changer,
    /// Whose the last change was, for what is told about it.
    pub(super) last_change: Changer,
    /// The settings were read from a file or entered by the user. Defaults in place of a file
    /// that is missing or unusable say nothing about anybody and are never taken over.
    pub(in crate::app) settings_known: bool,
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
    /// What the entry of the last question said when it was asked. It stays when the question
    /// closes: the second click of a double click, and the first one of a new day, arrive after
    /// that and are compared too.
    pub(in crate::app) asked: Option<(Person, ListEntry, Option<String>)>,
    /// What was found after the last change of each person. Goes with the history that changed.
    pub(in crate::app) follow_ups: HashMap<Person, FollowUp>,
    /// Which part of a day the bookings are that the user had corrected. Not stored.
    pub(in crate::app) booked_parts: BookedParts,
    /// The past years with bookings that a correction changes, until a job counts them: a job of
    /// another computer may have counted half of them. Not stored.
    pub(in crate::app) corrected_years: BTreeSet<i32>,
    /// The files that were read together with the history or since.
    pub(in crate::app) read: JustRead,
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
            HistoryFile::Unusable(problem) => Some(problem.into()),
        };
        Self {
            in_file,
            settings_known,
            ..Self::of(problem.map_or(Ok(history), Err))
        }
    }

    fn of(history: Result<Tracked<PensumHistory>, HistoryProblem>) -> Self {
        Self {
            history,
            in_file: false,
            is_loss_told: false,
            next_change: Changer::default(),
            last_change: Changer::default(),
            settings_known: false,
            unsaved: OldFieldsChanged::default(),
            own_before: None,
            gone: BTreeSet::new(),
            edit: None,
            question: None,
            asked: None,
            follow_ups: HashMap::new(),
            booked_parts: BookedParts::new(),
            corrected_years: BTreeSet::new(),
            read: JustRead::NOTHING,
        }
    }

    /// Nothing is known before the setup is finished.
    pub(in crate::app) fn before_setup() -> Self {
        Self::of(Ok(Tracked::default()))
    }

    /// Uses the history the setup has found. With `starts_new` an empty one is in the place of one
    /// that cannot be used; one that is missing counts as such when it `is_expected`.
    pub(in crate::app) fn use_found(
        &mut self,
        found: FoundHistory,
        is_expected: bool,
        starts_new: bool,
    ) {
        self.history = match found.0 {
            Err(_) if starts_new => Ok(Tracked::default()),
            Err(HistoryProblem::Missing) if !is_expected => Ok(Tracked::default()),
            found => found,
        };
    }

    /// Reads a history that could not be used so far once more: it may have arrived. The file is
    /// not written, and there is no new history when it is missing.
    pub(super) fn read_again(&mut self, data_dir: &Path) {
        let Err(before) = &self.history else {
            return;
        };
        let mut history = Tracked::<PensumHistory>::default();
        let found = match history.take_over(data_dir) {
            Ok(()) => Ok(history),
            Err(NotTakenOver::Missing) => Err(HistoryProblem::Missing),
            Err(NotTakenOver::Unreadable(e)) => Err(HistoryProblem::Unreadable(Arc::new(e))),
            // There is a backup already, and maybe the rest of the file is still on its way.
            Err(NotTakenOver::Damaged(_)) if matches!(before, HistoryProblem::Damaged(_)) => return,
            Err(NotTakenOver::Damaged(_)) => {
                match easy_harvest_store::pensum_history::load(data_dir) {
                    (history, HistoryFile::Found) => Ok(history),
                    (_, HistoryFile::Missing) => Err(HistoryProblem::Missing),
                    (_, HistoryFile::Unusable(problem)) => Err(problem.into()),
                }
            }
        };
        self.in_file = found.is_ok();
        self.history = found;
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
    pub(super) fn banner(&self) -> Option<&'static str> {
        self.history.as_ref().err().map(HistoryProblem::notice)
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
        extra_vacation: ExtraVacationDays::default(),
        typed_vacation: BTreeMap::new(),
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
                stale: false,
                calculated_with: Some(CalculatedWith {
                    pensum: person.pensum.clone(),
                    extra_days: 0.0,
                    computed_for: Some(computed_for),
                    adjustments: None,
                    vacation_task_ids: None,
                    carried: None,
                }),
            };
            (year, computed)
        })
        .collect();
    PersonPensum {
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
            let current = computed_for(settings, settings.first_work_day);
            let days_per_year = settings.total_holiday_days_per_year;
            let (share, old) = (settings.work_percentage, &settings.carryover);
            adopted(share, old, days_per_year, current)
        })
    });
    for member in &team.members {
        let entry = history.members.entry(member.harvest_user_id);
        entry.or_insert_with(|| {
            let current = computed_for(settings, member.first_work_day);
            let days_per_year = member.total_holiday_days_per_year;
            let (share, old) = (member.work_percentage, &member.carryover);
            adopted(share, old, days_per_year, current)
        });
    }
}
