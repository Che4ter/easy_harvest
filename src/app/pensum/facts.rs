//! The facts of the user and the members in memory, and why there may be none to use.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use super::super::pensum_follow_up::{BookedParts, FollowUp};
use super::super::person::Person;
use super::form::{ListEntry, PensumEdit};
use super::import::{has_number, import_missing};
use super::{FACTS_MISSING, FACTS_MISSING_HERE, FACTS_UNUSABLE, FACTS_UNUSABLE_HERE};
use easy_harvest_core::state::employment::{Employment, Employments};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_store::employment::EmploymentFile;
use easy_harvest_store::io::{CorruptFile, LoadProblem};
use easy_harvest_store::{NotTakenOver, StoreError, Tracked};

/// Why the facts cannot be used. `Display` is the text the settings show.
#[derive(Debug, Clone, thiserror::Error)]
pub(in crate::app) enum FactsProblem {
    /// The folder says that there is one.
    #[error(
        "The file employment.json is missing. The app looks for it again whenever you open a page."
    )]
    Missing,
    #[error("The file employment.json is damaged. Backup: {0}")]
    Damaged(CorruptFile),
    /// The setup looks at it without a trace, so there is no backup.
    #[error(
        "The file employment.json is not complete. OneDrive may still be loading it. The app looks again by itself."
    )]
    Half,
    #[error("The file employment.json could not be read: {0}")]
    Unreadable(#[source] Arc<StoreError>),
    /// Another file that the balance needs. The facts are not to blame, so no new ones help.
    #[error(transparent)]
    Beside(BesideProblem),
}

/// A file beside `employment.json` that is there and cannot be used.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{text}")]
pub(in crate::app) struct BesideProblem {
    file: Beside,
    text: String,
}

/// The files beside `employment.json` without which nothing is right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Beside {
    Settings,
    Team,
    Adjustments,
}

impl Beside {
    /// What is shown in place of a balance.
    const fn notice(self) -> &'static str {
        match self {
            Self::Settings => "Your settings could not be read, so no balance is shown.",
            Self::Team => {
                "The file team_settings.json could not be read, so no balance is shown. See Settings \u{2192} Pensum."
            }
            Self::Adjustments => {
                "The file overtime_adjustments.json could not be read, so no balance is shown. See Settings \u{2192} Pensum."
            }
        }
    }

    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Settings => "settings.json",
            Self::Team => "team_settings.json",
            Self::Adjustments => "overtime_adjustments.json",
        }
    }
}

impl BesideProblem {
    pub(in crate::app) fn new(file: Beside, why: &LoadProblem) -> Self {
        let name = file.name();
        let text = match why {
            LoadProblem::Corrupt(corrupt) if file == Beside::Settings => {
                format!(
                    "The file {name} is damaged. Backup: {corrupt}. Save your work profile again."
                )
            }
            LoadProblem::Unreadable(e) if file == Beside::Settings => format!(
                "The file {name} could not be read: {e}. Restart the app once it is available."
            ),
            LoadProblem::Corrupt(corrupt) => format!(
                "The file {name} is damaged. Backup: {corrupt}. Repair the file, or remove it and restart the app."
            ),
            // It is there; its text says to update the app.
            LoadProblem::Unreadable(e @ StoreError::NotUnderstood { .. }) => {
                format!("The file {name} could not be read: {e}")
            }
            // Shown on the overtime page too, which has no such button.
            LoadProblem::Unreadable(e) => format!(
                "The file {name} could not be read: {e}. Once it is available, press \"Try again\" in Settings \u{2192} Pensum."
            ),
        };
        Self { file, text }
    }
}

impl BesideProblem {
    /// The setup looks at `file` without a trace.
    pub(in crate::app) fn found(file: Beside, why: &NotTakenOver) -> Self {
        let name = file.name();
        let text = match why {
            NotTakenOver::Damaged(_) => format!(
                "The file {name} is not complete. OneDrive may still be loading it. The app looks again by itself."
            ),
            NotTakenOver::Missing | NotTakenOver::Unreadable(_) => {
                format!("The file {name} could not be read: {why}")
            }
        };
        Self { file, text }
    }
}

impl FactsProblem {
    /// What is shown in place of a balance.
    pub(in crate::app) fn notice(&self) -> &'static str {
        match self {
            Self::Missing => FACTS_MISSING,
            Self::Damaged(_) | Self::Half | Self::Unreadable(_) => FACTS_UNUSABLE,
            Self::Beside(problem) => problem.file.notice(),
        }
    }

    /// The same where the way out stands right below.
    pub(super) fn notice_here(&self) -> &'static str {
        match self {
            Self::Missing => FACTS_MISSING_HERE,
            Self::Damaged(_) | Self::Half | Self::Unreadable(_) => FACTS_UNUSABLE_HERE,
            Self::Beside(problem) => problem.file.notice(),
        }
    }
}

impl From<LoadProblem> for FactsProblem {
    fn from(problem: LoadProblem) -> Self {
        match problem {
            LoadProblem::Corrupt(corrupt) => Self::Damaged(corrupt),
            LoadProblem::Unreadable(e) => Self::Unreadable(Arc::new(e)),
        }
    }
}

/// The facts as the setup finds them in a data folder.
#[derive(Debug, Clone)]
pub(in crate::app) struct FoundFacts {
    facts: Result<Tracked<Employments>, FactsProblem>,
    /// The folder has a number, which is written together with the file.
    has_number: bool,
}

impl FoundFacts {
    /// Reads the facts in `data_dir`, without writing anything.
    pub(in crate::app) fn read(data_dir: &Path) -> Self {
        let mut facts = Tracked::<Employments>::default();
        let read = facts.take_over(data_dir);
        Self {
            facts: match read {
                Ok(()) => Ok(facts),
                Err(NotTakenOver::Missing) => Err(FactsProblem::Missing),
                Err(NotTakenOver::Unreadable(e)) => Err(FactsProblem::Unreadable(Arc::new(e))),
                Err(NotTakenOver::Damaged(_)) => Err(FactsProblem::Half),
            },
            has_number: has_number(data_dir),
        }
    }

    pub(in crate::app) const fn missing() -> Self {
        Self {
            facts: Err(FactsProblem::Missing),
            has_number: false,
        }
    }

    /// Whether the file is there, in whatever state.
    pub(in crate::app) fn is_there(&self) -> bool {
        !matches!(self.facts, Err(FactsProblem::Missing))
    }
}

/// Who makes a change that is saved.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Changer {
    #[default]
    App,
    User,
}

/// Where the facts in memory are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stored {
    Nowhere,
    /// Found in their file or written to it.
    InFile,
    /// The file has something else that cannot be used, and the setup replaces it.
    NotInTheirFile,
}

impl Stored {
    const fn of(is_in_file: bool) -> Self {
        if is_in_file {
            Self::InFile
        } else {
            Self::Nowhere
        }
    }
}

/// What says that a missing `employment.json` was there before.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trace {
    #[default]
    NumberOrMark,
    /// The number is of a first save here that has failed.
    Mark,
    /// The setup has asked, or saw that the folder is not used by this version yet.
    Nothing,
}

/// What this run knows of the data folder and no file says. It outlives "Try again".
#[derive(Debug, Default)]
pub(super) struct OfFolder {
    pub(super) trace: Trace,
    /// Members who had an entry in this history. One without it now was removed.
    pub(super) had_entry: BTreeSet<i64>,
    /// Members removed here. Added again they begin anew, also when another computer has written
    /// their entry back.
    pub(super) removed_here: BTreeSet<i64>,
    /// Entries saved for members whom the team did not get yet.
    pub(super) half_added: BTreeMap<i64, Employment>,
}

/// The facts and what is known about the files around them.
#[derive(Debug)]
pub(crate) struct PensumState {
    /// In place of facts that cannot be used there is only the reason, so no save can write
    /// them. Changed and saved only by `EasyHarvest::save_facts`.
    pub(in crate::app) facts: Result<Tracked<Employments>, FactsProblem>,
    /// The files beside them that cannot be used.
    pub(in crate::app) beside: Vec<BesideProblem>,
    pub(super) stored: Stored,
    /// This run has written `employment.json` or `settings.json` where there was none, so a missing
    /// mark says nothing about an older version.
    pub(in crate::app) is_new_file: bool,
    /// The files of which the banner said that they cannot be read now, and it still is so.
    pub(super) told_losses: BTreeSet<&'static str>,
    /// The settings were read from a file or entered by the user. Defaults in place of a file
    /// that is missing or unusable say nothing about anybody and are never taken over.
    pub(in crate::app) settings_known: bool,
    /// Members removed here whose entry could not be deleted yet.
    pub(in crate::app) removed: BTreeSet<i64>,
    pub(super) of_folder: OfFolder,
    /// The form that is open on a list of the settings or of the vacation page. Goes with the
    /// facts it changes.
    pub(in crate::app) edit: Option<PensumEdit>,
    /// The entry of such a list or of the overtime page that is deleted once the user confirms
    /// it. Beside `edit`, so that asking closes no form.
    pub(in crate::app) question: Option<(Person, ListEntry)>,
    /// What the entry of the last question said when it was asked. It stays when the question
    /// closes: the second click of a double click, and the first one of a new day, arrive after
    /// that and are compared too.
    pub(in crate::app) asked: Option<(Person, ListEntry, Option<String>)>,
    /// What was found after the last change of each person. Goes with the facts that changed.
    pub(in crate::app) follow_ups: HashMap<Person, FollowUp>,
    /// Which part of a day the bookings are that the user had corrected. Not stored.
    pub(in crate::app) booked_parts: BookedParts,
}

impl PensumState {
    /// Reads the facts from the data folder of `settings`, whose `team` was read before.
    pub(in crate::app) fn load(
        settings: &Settings,
        team: &TeamSettings,
        settings_known: bool,
    ) -> Self {
        Self::load_of(OfFolder::default(), settings, team, settings_known)
    }

    /// [`Self::load`] with what this run knows of the folder.
    pub(super) fn load_of(
        of_folder: OfFolder,
        settings: &Settings,
        team: &TeamSettings,
        settings_known: bool,
    ) -> Self {
        let dir = &settings.data_dir;
        let (facts, file) = easy_harvest_store::employment::load(dir);
        let stored = Stored::of(matches!(file, EmploymentFile::Found));
        let problem = match file {
            EmploymentFile::Found => None,
            EmploymentFile::Missing => {
                let is_expected = of_folder.expects_file(settings, team);
                is_expected.then_some(FactsProblem::Missing)
            }
            EmploymentFile::Unusable(problem) => Some(problem.into()),
        };
        Self {
            stored,
            settings_known,
            of_folder,
            ..Self::of(problem.map_or(Ok(facts), Err))
        }
    }

    fn of(facts: Result<Tracked<Employments>, FactsProblem>) -> Self {
        Self {
            facts,
            beside: Vec::new(),
            stored: Stored::Nowhere,
            is_new_file: false,
            told_losses: BTreeSet::new(),
            settings_known: false,
            removed: BTreeSet::new(),
            of_folder: OfFolder::default(),
            edit: None,
            question: None,
            asked: None,
            follow_ups: HashMap::new(),
            booked_parts: BookedParts::new(),
        }
    }

    /// Nothing is known before the setup is finished.
    pub(in crate::app) fn before_setup() -> Self {
        Self::of(Ok(Tracked::default()))
    }

    /// The facts, or why they cannot be used.
    pub(super) fn usable(&self) -> Result<&Tracked<Employments>, FactsProblem> {
        match (&self.facts, self.beside.first()) {
            (Err(problem), _) => Err(problem.clone()),
            (Ok(_), Some(problem)) => Err(FactsProblem::Beside(problem.clone())),
            (Ok(facts), None) => Ok(facts),
        }
    }

    /// Uses the facts the setup has found beside `settings`. With `starts_new` none are in the place
    /// of a file that cannot be used; one that is missing counts as such when a folder with
    /// settings should have it. Who has no entry is known as the import will make them.
    pub(in crate::app) fn use_found(
        &mut self,
        found: FoundFacts,
        settings: &Settings,
        starts_new: bool,
    ) {
        let is_expected =
            self.settings_known && (found.has_number || settings.employment_since.is_some());
        self.stored = if found.facts.is_ok() {
            Stored::InFile
        } else if starts_new && found.is_there() {
            Stored::NotInTheirFile
        } else {
            Stored::Nowhere
        };
        self.facts = match found.facts {
            Err(_) if starts_new => Ok(Tracked::default()),
            Err(FactsProblem::Missing) if !is_expected => Ok(Tracked::default()),
            found => found,
        };
        self.of_folder.trace = if self.facts.is_ok() {
            Trace::Nothing
        } else {
            Trace::NumberOrMark
        };
        if self.settings_known
            && let Ok(facts) = &mut self.facts
        {
            import_missing(facts, settings, &TeamSettings::default());
        }
    }

    /// Reads facts that could not be used so far once more: they may have arrived. The file is
    /// not written, and there are no new facts when it is missing.
    pub(super) fn read_again(&mut self, data_dir: &Path) {
        let Err(before) = &self.facts else {
            return;
        };
        let mut facts = Tracked::<Employments>::default();
        let found = match facts.take_over(data_dir) {
            Ok(()) => Ok(facts),
            Err(NotTakenOver::Missing) => Err(FactsProblem::Missing),
            Err(NotTakenOver::Unreadable(e)) => Err(FactsProblem::Unreadable(Arc::new(e))),
            // There is a backup already, and maybe the rest of the file is still on its way.
            Err(NotTakenOver::Damaged(_)) if matches!(before, FactsProblem::Damaged(_)) => return,
            Err(NotTakenOver::Damaged(_)) => match easy_harvest_store::employment::load(data_dir) {
                (facts, EmploymentFile::Found) => Ok(facts),
                (_, EmploymentFile::Missing) => Err(FactsProblem::Missing),
                (_, EmploymentFile::Unusable(problem)) => Err(problem.into()),
            },
        };
        self.stored = Stored::of(found.is_ok());
        self.facts = found;
    }

    /// Keeps in mind who has an entry now.
    pub(super) fn note_entries(&mut self) {
        if let Ok(facts) = &self.facts {
            self.of_folder.had_entry.extend(facts.members.keys());
        }
    }

    /// Whether the facts can be used and are in their file.
    pub(in crate::app) fn has_facts_in_file(&self) -> bool {
        self.stored == Stored::InFile && self.usable().is_ok()
    }

    /// Why `file` cannot be used.
    pub(in crate::app) fn problem_of(&self, file: Beside) -> Option<BesideProblem> {
        let mut problems = self.beside.iter();
        problems.find(|problem| problem.file == file).cloned()
    }

    /// From now on `file` is right again.
    pub(in crate::app) fn is_well(&mut self, file: Beside) {
        self.beside.retain(|problem| problem.file != file);
    }

    /// Says that `problems` are those of the files beside, except that of the settings, which stays.
    pub(in crate::app) fn set_beside(&mut self, problems: impl IntoIterator<Item = BesideProblem>) {
        self.beside
            .retain(|problem| problem.file == Beside::Settings);
        self.beside.extend(problems);
    }

    /// The settings are real from now on.
    pub(in crate::app) fn know_settings(&mut self) {
        self.settings_known = true;
        self.is_well(Beside::Settings);
    }

    /// Closes what is open on the lists: their page, its year or the account is left.
    pub(in crate::app) fn close_lists(&mut self) {
        self.edit = None;
        self.question = None;
    }

    pub(in crate::app) fn is_list_busy(&self) -> bool {
        self.edit.is_some() || self.question.is_some()
    }

    /// Has the next look at a file that cannot be used told again: the banner is about to
    /// be cleared.
    pub(in crate::app) fn tell_loss_again(&mut self) {
        self.told_losses.clear();
    }

    /// The banner line while the facts cannot be used.
    pub(in crate::app) fn banner(&self) -> Option<&'static str> {
        self.usable().err().map(|problem| problem.notice())
    }
}
