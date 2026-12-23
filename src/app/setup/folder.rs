//! The data folder during the setup: choosing it, and looking whether another computer has set it
//! up. A sync program may still be filling it, so it is looked at again and again, and nothing is
//! written there.

use std::path::{Path, PathBuf};

use super::{SetupReason, SetupState, SetupStep};
use crate::app::data_folder::{FolderError, point_to, typed_folder};
use crate::app::startup::folder_not_there;
use crate::app::{EasyHarvest, Message, PensumState, Task};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::{NotTakenOver, migrate, settings as settings_file};

/// What is in a data folder, as far as the setup has to know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderState {
    /// Nothing of this app; it may not exist yet.
    Empty,
    /// Files of this app, but no settings.
    WithoutSettings,
    /// `settings.json` is not whole.
    HalfSettings,
    /// `settings.json` or the folder cannot be read, for this reason.
    Unreadable(String),
    /// The chosen folder is missing.
    NotThere,
    /// Somebody has finished the setup here.
    SetUp,
}

pub(super) mod texts {
    //! What page 1 says about the folder.

    pub(in crate::app::setup) const OUTSIDE: &str = "This folder is not in your company OneDrive. If this computer is lost, your start and end times are lost too.";
    pub(in crate::app::setup) const OTHER_COMPUTER: &str = "Do you use Easy Harvest on another computer already? Then wait until OneDrive has loaded this folder.";
    pub(in crate::app::setup) const STILL_LOADING: &str =
        "OneDrive may still be loading. Wait until it is done and start the app again.";
    pub(in crate::app::setup) const HALF: &str = "The file settings.json in this folder is not complete. OneDrive may still be loading it. Wait until it is done and try again. If it stays like this, rename the file.";
    pub(in crate::app::setup) const SET_UP: &str = "This folder is set up already.";
}

/// What is in `dir`, with the settings when they are there. Writes nothing, also when a file is
/// damaged.
fn look(dir: &Path) -> (FolderState, Option<Settings>) {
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

/// What is in the folder of the start in place of settings; `None` when there are some, or when
/// they cannot be read. `is_known` is false when the user may have chosen another folder.
pub(in crate::app) fn unfinished(dir: &Path, is_known: bool) -> Option<FolderState> {
    if is_known && !dir.is_dir() {
        return Some(FolderState::NotThere);
    }
    match look(dir).0 {
        FolderState::SetUp | FolderState::Unreadable(_) => None,
        found => Some(found),
    }
}

/// Whether a OneDrive program keeps `dir` in sync: that of the company, or by the name it gives its
/// folders.
fn is_in_onedrive(dir: &Path, company: Option<&Path>) -> bool {
    let is_named = |part: std::path::Component<'_>| {
        let name = part.as_os_str().to_string_lossy();
        name == "OneDrive" || name.starts_with("OneDrive - ")
    };
    company.is_some_and(|company| dir.starts_with(company)) || dir.components().any(is_named)
}

impl SetupState {
    /// What page 1 says about the folder `typed` in its field.
    pub(crate) fn folder_notes(&self, typed: &str) -> Vec<String> {
        let dir = Path::new(typed.trim());
        if !dir.is_absolute() {
            return Vec::new();
        }
        let company = self.company.as_deref();
        let is_outside = company.is_some_and(|company| !dir.starts_with(company))
            && self.folder != Some(FolderState::NotThere);
        let found = match &self.folder {
            Some(FolderState::Empty) if is_in_onedrive(dir, company) => {
                Some(texts::OTHER_COMPUTER.to_owned())
            }
            Some(FolderState::Empty) | None => None,
            Some(FolderState::WithoutSettings) => Some(texts::STILL_LOADING.to_owned()),
            Some(FolderState::HalfSettings) => Some(texts::HALF.to_owned()),
            Some(FolderState::Unreadable(why)) => Some(format!(
                "This folder cannot be used now: {why}. OneDrive may still be loading it."
            )),
            Some(FolderState::NotThere) => Some(folder_not_there(dir)),
            Some(FolderState::SetUp) => Some(texts::SET_UP.to_owned()),
        };
        let outside = is_outside.then(|| texts::OUTSIDE.to_owned());
        found.into_iter().chain(outside).collect()
    }

    /// What is wrong with the folder, for the later pages: the settings cannot be written there.
    pub(super) fn folder_problem(&self, dir: &Path) -> Option<String> {
        let is_ready = matches!(
            self.folder,
            None | Some(FolderState::Empty | FolderState::SetUp)
        );
        let mut notes = self.folder_notes(&dir.display().to_string());
        (!is_ready && !notes.is_empty()).then(|| notes.swap_remove(0))
    }
}

impl EasyHarvest {
    /// [`look`]; a chosen folder that was missing at the start stays missing as long as it is.
    fn look_at(&self, dir: &Path) -> (FolderState, Option<Settings>) {
        let was_missing = self.setup.not_there.as_deref() == Some(dir);
        if was_missing && !dir.is_dir() {
            return (FolderState::NotThere, None);
        }
        look(dir)
    }

    /// Looks at the folder in the field of page 1, for what the page says about it.
    pub(in crate::app) fn look_at_typed_folder(&mut self) {
        let dir = typed_folder(&self.settings_form.data_dir_input).ok();
        self.setup.folder = dir.as_deref().map(|dir| self.look_at(dir).0);
        self.setup.told = dir;
    }

    /// The path in the field has changed; a half typed one is not looked for.
    pub(in crate::app) fn forget_typed_folder(&mut self) {
        self.setup.folder = None;
        self.setup.told = None;
        self.setup.error = None;
    }

    /// Goes from page 1 to the next one.
    pub(super) fn leave_folder_page(&mut self) -> Task<Message> {
        if !self.is_setup_open() {
            let pointer = self.setup.pointer.clone();
            let Some(task) = self.change_data_folder(&pointer) else {
                return Task::none();
            };
            if self.client.is_some() {
                self.open_work_page();
            } else {
                self.setup.step = Some(SetupStep::Connect);
            }
            return task;
        }
        match self.choose_typed_folder() {
            Ok(Some((dir, found))) => self.go_on_in(dir, found),
            // The page says what is wrong with the folder.
            Ok(None) => Task::none(),
            Err(e) => {
                tracing::warn!(error = %e, "the data folder was not chosen");
                if let FolderError::NotWritable(cause) = &e {
                    crate::app::report(cause);
                }
                self.setup.error = Some(e.to_string());
                Task::none()
            }
        }
    }

    /// Makes the typed folder the chosen one. `None` when the user has to read first what is wrong
    /// with it: a folder without settings can be chosen all the same then.
    fn choose_typed_folder(&mut self) -> Result<Option<(PathBuf, Option<Settings>)>, FolderError> {
        self.setup.error = None;
        let dir = typed_folder(&self.settings_form.data_dir_input)?;
        let is_told = self.setup.told.as_ref() == Some(&dir)
            && self.setup.folder == Some(FolderState::WithoutSettings);
        let (state, found) = self.look_at(&dir);
        let is_usable = match state {
            FolderState::Empty | FolderState::SetUp => true,
            FolderState::WithoutSettings => is_told,
            FolderState::HalfSettings | FolderState::Unreadable(_) | FolderState::NotThere => false,
        };
        let is_empty = state == FolderState::Empty;
        self.setup.folder = Some(state);
        self.setup.told = Some(dir.clone());
        if !is_usable {
            return Ok(None);
        }
        point_to(&dir, is_empty, &self.setup.pointer)?;
        Ok(Some((dir, found)))
    }

    /// Goes on with the folder `dir`, whose settings are `found`; what was in use before stays
    /// where it is.
    fn go_on_in(&mut self, dir: PathBuf, found: Option<Settings>) -> Task<Message> {
        self.connect.start_over();
        let mut settings = Settings::new(dir);
        settings.autostart = self.settings.autostart;
        self.settings_seen = settings_file::seen(&settings);
        settings.mark_split_since(self.now.date());
        let account = self.account_id_in_use().to_owned();
        self.settings = settings;
        self.settings.account_id = account;
        self.pensum = PensumState::before_setup();
        self.setup.reason = SetupReason::First;
        self.setup.starts_new_history = false;
        self.setup.step = Some(SetupStep::Work);
        self.fill_work();
        let taken_over = found.map(|found| self.take_over_folder(found));
        self.look_at_history();
        if self.setup.reason == SetupReason::First {
            self.open_work_page();
        }
        if self.client.is_some() || self.connect.connecting {
            return Task::batch(taken_over);
        }
        self.connect_with_stored_token()
    }

    /// Back to page 1, also from a folder that was set up already.
    pub(super) fn back_to_folder(&mut self) {
        self.connect.start_over();
        self.setup.step = Some(SetupStep::Folder);
        self.setup.error = None;
        self.settings_form.data_dir_input = self.settings.data_dir.display().to_string();
        if self.is_setup_open() {
            self.look_at_typed_folder();
        }
    }

    /// Looks into the folder again: on every clock tick, when the window is shown and before the
    /// last button. Settings that have arrived are used in place of what was typed.
    pub(in crate::app) fn look_into_folder(&mut self) -> Task<Message> {
        if self.setup.step == Some(SetupStep::Folder) {
            let told = self.setup.told.take();
            self.look_at_typed_folder();
            // Not shown for this folder before.
            if told != self.setup.told {
                self.setup.told = told;
            }
            return Task::none();
        }
        let shown = self.shown_pensum();
        let (state, found) = self.look_at(&self.settings.data_dir.clone());
        self.setup.folder = Some(state);
        let connection = found.map_or_else(Task::none, |found| self.take_over_folder(found));
        self.look_at_history();
        self.tell_other_pensum(shown);
        connection
    }

    /// Uses the settings another computer has written. With another account than the one in use the
    /// account is looked for again: the token may have both.
    fn take_over_folder(&mut self, mut found: Settings) -> Task<Message> {
        let is_new = self.setup.reason != SetupReason::SecondComputer;
        self.setup.reason = SetupReason::SecondComputer;
        self.settings_seen = settings_file::seen(&found);
        found.autostart = self.settings.autostart;
        self.settings = found;
        self.pensum.set_settings_known(true);
        if !is_new {
            return Task::none();
        }
        self.setup.error = None;
        self.setup.is_changing = false;
        self.setup.starts_new_history = false;
        if self.setup.step.is_some_and(SetupStep::is_after_connection) {
            self.setup.step = Some(SetupStep::Check);
        }
        let account = self.settings.account_id.clone();
        let is_other = !account.is_empty() && account != self.account_id_in_use();
        self.connect.account_input = account;
        if !is_other || self.client.is_none() {
            return Task::none();
        }
        self.forget_loaded();
        self.client = None;
        self.connect.connected_as = None;
        self.connect_with_stored_token()
    }

    /// Reads the pensum history again, without writing it.
    pub(in crate::app) fn look_at_history(&mut self) {
        let starts_new = self.setup.starts_new_history;
        self.pensum.look(&self.settings, starts_new);
    }

    /// The two ways out of a history that cannot be used. With `starts_new` the last button of the
    /// setup writes a new one; until then the file stays as it is.
    pub(in crate::app) fn look_at_history_again(&mut self, starts_new: bool) {
        let shown = self.shown_pensum();
        self.setup.starts_new_history |= starts_new;
        self.look_at_history();
        self.tell_other_pensum(shown);
    }

    /// Finds the account of the stored token, as after a restart in the middle of the setup. The
    /// page for the token opens when there is none or when that fails.
    pub(in crate::app) fn connect_with_stored_token(&mut self) -> Task<Message> {
        let Some(token) = self.stored_token() else {
            self.setup.step = Some(SetupStep::Connect);
            return Task::none();
        };
        self.connect.start_over();
        self.connect.needs_account_id = false;
        self.connect.token_input = token;
        self.look_up_accounts()
    }
}
