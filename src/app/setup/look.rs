//! What is in a data folder during the setup. A look writes nothing there.

use std::path::{Path, PathBuf};

use crate::app::FolderProblem;
use crate::app::pensum::FoundHistory;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::{NotTakenOver, Tracked, migrate, settings as settings_file};

/// What is in a data folder, as far as the setup has to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderState {
    /// Nothing of this app; it may not exist yet.
    Empty,
    /// Files of this app, but no settings.
    WithoutSettings,
    /// `settings.json` is not whole.
    HalfSettings,
    /// `settings.json`, `schema.json` or the folder cannot be read, for this reason.
    Unreadable(String),
    /// The chosen folder is missing.
    NotThere,
    /// A newer version has changed the files.
    TooNew,
    /// Nobody can tell which version the files are for.
    DamagedNumber,
    /// Somebody has finished the setup here.
    SetUp,
}

/// What is in `dir`, whose number has this `problem`, with the settings when they are there. Writes
/// nothing, also when a file is damaged.
fn state_of(dir: &Path, problem: Option<FolderProblem>) -> (FolderState, Option<Settings>) {
    match problem {
        None => {}
        Some(FolderProblem::Damaged) => return (FolderState::DamagedNumber, None),
        Some(FolderProblem::TooOld) => return (FolderState::TooNew, None),
        Some(FolderProblem::Unreadable(why)) => return (FolderState::Unreadable(why), None),
    }
    let state = match settings_file::read(dir) {
        Ok(settings) => return (FolderState::SetUp, Some(settings)),
        Err(NotTakenOver::Damaged(_)) => FolderState::HalfSettings,
        Err(NotTakenOver::Unreadable(e)) => FolderState::Unreadable(e.to_string()),
        Err(NotTakenOver::Missing) if !dir.exists() => FolderState::Empty,
        Err(NotTakenOver::Missing) => match migrate::was_used(dir) {
            Ok(true) => FolderState::WithoutSettings,
            Ok(false) => FolderState::Empty,
            Err(e) => FolderState::Unreadable(e.to_string()),
        },
    };
    (state, None)
}

/// A folder to look into.
pub(super) struct Place {
    pub dir: PathBuf,
    /// The user has chosen it before, so it has to be there.
    pub is_chosen: bool,
    /// They use it although its number is damaged.
    pub uses_anyway: bool,
}

impl Place {
    /// Reads what is there and writes nothing.
    pub(super) fn look(self) -> Look {
        let is_gone = self.is_chosen && !self.dir.is_dir();
        let problem = FolderProblem::in_folder(&self.dir).filter(|_| !is_gone);
        let is_number_damaged = problem == Some(FolderProblem::Damaged);
        let (state, settings) = if is_gone {
            (FolderState::NotThere, None)
        } else {
            // A damaged number does not count then.
            let is_fine = is_number_damaged && self.uses_anyway;
            state_of(&self.dir, problem.filter(|_| !is_fine))
        };
        Look {
            state,
            is_number_damaged,
            settings,
            history: FoundHistory::read(&self.dir),
            adjustments: Tracked::load(&self.dir).0,
            dir: self.dir,
        }
    }
}

/// What a look into a folder has found.
#[derive(Clone)]
pub(crate) struct Look {
    pub(super) dir: PathBuf,
    pub(super) state: FolderState,
    /// Also when the user uses the folder anyway.
    pub(super) is_number_damaged: bool,
    pub(super) settings: Option<Settings>,
    pub(super) history: FoundHistory,
    /// None when the file is missing or cannot be used.
    pub(super) adjustments: Tracked<OvertimeAdjustmentStore>,
}

impl Look {
    pub(super) fn failed(dir: PathBuf, why: &tokio::task::JoinError) -> Self {
        tracing::warn!(error = %why, "the data folder was not looked at");
        Self {
            state: FolderState::Unreadable(why.to_string()),
            is_number_damaged: false,
            settings: None,
            history: FoundHistory::missing(),
            adjustments: Tracked::default(),
            dir,
        }
    }
}

/// Leaves out what the files say.
impl std::fmt::Debug for Look {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Look")
            .field("state", &self.state)
            .finish_non_exhaustive()
    }
}

/// How the user goes on with the folder on page 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum GoOn {
    /// It is empty or set up already.
    AsItIs,
    /// Its settings are gone for good.
    Anew,
}

/// The looks on their way. Only the last one counts.
#[derive(Debug, Default)]
pub(super) struct Looks {
    last: u64,
    pub is_waiting: bool,
    /// The user has pressed a button of page 1 and goes on when the folder answers.
    pub goes_on: Option<GoOn>,
}

impl Looks {
    pub(super) fn start(&mut self) -> u64 {
        self.last += 1;
        self.is_waiting = true;
        self.last
    }

    /// The answer of the last one is not wanted any more.
    pub(super) fn forget(&mut self) {
        self.is_waiting = false;
        self.goes_on = None;
    }

    /// Whether the answer `number` is the one that is waited for; now it is there.
    pub(super) fn is_over(&mut self, number: u64) -> bool {
        self.is_waiting && number == self.last && std::mem::take(&mut self.is_waiting)
    }
}

/// A folder without settings that the user sets up anew.
#[derive(Debug)]
pub(super) struct Anew {
    dir: PathBuf,
    /// It had a pensum history then.
    has_history: bool,
}

impl Anew {
    pub(super) fn of(look: &Look) -> Self {
        Self {
            dir: look.dir.clone(),
            has_history: look.history.is_there(),
        }
    }

    /// The app has written the first file in `dir` itself.
    pub(super) const fn without_history(dir: PathBuf) -> Self {
        Self {
            dir,
            has_history: false,
        }
    }

    /// The history in `dir` is known.
    pub(super) const fn with_history(dir: PathBuf) -> Self {
        Self {
            dir,
            has_history: true,
        }
    }

    /// Whether the folder had a pensum history the user knew of.
    pub(super) const fn has_history(&self) -> bool {
        self.has_history
    }

    /// Whether `look` found the same folder, and no history the user did not know of.
    pub(super) fn covers(&self, look: &Look) -> bool {
        self.dir == look.dir && (self.has_history || !look.history.is_there())
    }
}

/// What is in the folder of the start in place of settings; `None` when there are some, or when
/// they cannot be read. `is_known` is false when the user may have chosen another folder.
pub(in crate::app) fn unfinished(dir: &Path, is_known: bool) -> Option<FolderState> {
    if is_known && !dir.is_dir() {
        return Some(FolderState::NotThere);
    }
    match state_of(dir, FolderProblem::in_folder(dir)).0 {
        // The page about the folder says the last one.
        FolderState::SetUp | FolderState::Unreadable(_) | FolderState::DamagedNumber => None,
        found => Some(found),
    }
}
