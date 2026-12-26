//! The data folder during the setup: choosing it, and looking whether another computer has set it
//! up. A sync program may still be filling it, so it is looked at again and again, and nothing is
//! written there.

use std::path::Path;

use super::look::{Anew, FolderState, GoOn, Look, Place};
use super::{SetupMsg, SetupReason, SetupState, SetupStep};
use crate::app::data_folder::{FolderError, point_to, typed_folder};
use crate::app::pensum::FoundHistory;
use crate::app::tasks::on_blocking_pool;
use crate::app::{DAMAGED, EasyHarvest, Message, Page, PensumState, TOO_OLD, Task, TypedNumber};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::{StoreError, settings as settings_file};

pub(super) mod texts {
    //! What the pages say about the folder.

    pub(in crate::app::setup) const OUTSIDE: &str = "This folder is not in your company OneDrive. If this computer is lost, your start and end times are lost too.";
    pub(in crate::app::setup) const OTHER_COMPUTER: &str = "Do you use Easy Harvest on another computer already? Then wait until OneDrive has loaded this folder.";
    pub(in crate::app::setup) const STILL_LOADING: &str = "There are files of Easy Harvest in this folder, but no settings. OneDrive may still be loading: then wait, this page looks again by itself.";
    pub(in crate::app::setup) const GONE: &str = "The settings are not in this folder any more. OneDrive may still be loading: then wait, this page looks again by itself.";
    pub(in crate::app::setup) const NO_ANSWER: &str =
        "This folder does not answer. Check its drive or OneDrive, then try again.";
    pub(in crate::app::setup) const SET_UP: &str = "This folder is set up already.";
}

/// Said of a `settings.json` in `dir` that is not whole.
fn half_settings(dir: &Path) -> String {
    format!(
        "The file {} is not complete. OneDrive may still be loading it: then wait, this page looks again by itself. If it stays like this, rename the file.",
        dir.join("settings.json").display()
    )
}

/// Said of a chosen folder that is missing: an empty one in its place would hide the real one.
fn not_there(dir: &Path) -> String {
    format!(
        "The folder {} is not available. Connect its drive or start OneDrive, or choose another folder.",
        dir.display()
    )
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
            Some(FolderState::HalfSettings) => Some(half_settings(dir)),
            Some(FolderState::Unreadable(why)) => Some(format!(
                "This folder cannot be used now: {why}. OneDrive may still be loading it."
            )),
            Some(FolderState::NotThere) => Some(not_there(dir)),
            Some(FolderState::TooNew) => Some(TOO_OLD.to_owned()),
            Some(FolderState::DamagedNumber) => Some(format!(
                "{DAMAGED} OneDrive may still be loading it: then wait, this page looks again by itself."
            )),
            Some(FolderState::SetUp) => Some(texts::SET_UP.to_owned()),
        };
        let outside = is_outside.then(|| texts::OUTSIDE.to_owned());
        found.into_iter().chain(outside).collect()
    }

    /// Whether the folder has files of the app but no settings, so that somebody has to say whether
    /// to wait or to set it up anew.
    pub(crate) fn may_be_loading(&self) -> bool {
        self.folder == Some(FolderState::WithoutSettings)
    }

    /// A look has found this in the folder.
    pub(super) fn follow_look(&mut self, found: FolderState) {
        self.number.follow_look(found == FolderState::DamagedNumber);
        self.folder = Some(found);
    }

    /// Whether the user sets up a folder anew that has a pensum history.
    pub(super) fn knows_history(&self) -> bool {
        self.anew.as_ref().is_some_and(Anew::has_history)
    }

    /// What is wrong with the folder `dir`, for the later pages: the settings cannot be written
    /// there, or those of the other computer are gone.
    pub(super) fn folder_problem(&self, dir: &Path) -> Option<String> {
        let is_second = self.reason == SetupReason::SecondComputer;
        match self.folder {
            Some(FolderState::Empty | FolderState::WithoutSettings) => {
                is_second.then(|| texts::GONE.to_owned())
            }
            None | Some(FolderState::SetUp) => None,
            Some(
                FolderState::HalfSettings
                | FolderState::Unreadable(_)
                | FolderState::NotThere
                | FolderState::TooNew
                | FolderState::DamagedNumber,
            ) => {
                let mut notes = self.folder_notes(&dir.display().to_string());
                (!notes.is_empty()).then(|| notes.swap_remove(0))
            }
        }
    }
}

impl EasyHarvest {
    /// The folder the page is about: on page 1 the typed one, which may be no path.
    pub(super) fn place(&self) -> Option<Place> {
        let dir = if self.setup.step == Some(SetupStep::Folder) {
            typed_folder(&self.settings_form.data_dir_input).ok()?
        } else {
            self.settings.data_dir.clone()
        };
        let is_chosen = self.setup.chosen.contains(&dir);
        let uses_anyway = self.setup.number.is_to_replace(&dir);
        Some(Place {
            dir,
            is_chosen,
            uses_anyway,
        })
    }

    /// Looks into the folder again: on every clock tick, when the window is shown and after the
    /// connection. Off the window's thread, because a network drive may take minutes to answer.
    pub(in crate::app) fn look_into_folder(&mut self) -> Task<Message> {
        // One at a time: on a dead drive each would keep a thread.
        if self.setup.looks.is_waiting {
            return Task::none();
        }
        let Some(place) = self.place() else {
            self.setup.folder = None;
            return Task::none();
        };
        let number = self.setup.looks.start();
        let dir = place.dir.clone();
        let look = async move {
            let look = on_blocking_pool(move || place.look()).await;
            Box::new(look.unwrap_or_else(|e| Look::failed(dir, &e)))
        };
        Task::perform(look, move |look| {
            Message::Setup(SetupMsg::Looked(number, look))
        })
    }

    pub(super) fn on_looked(&mut self, number: u64, look: Look) -> Task<Message> {
        if !self.setup.looks.is_over(number) {
            return Task::none();
        }
        self.setup.error.take_if(|error| error == texts::NO_ANSWER);
        match self.setup.looks.goes_on.take() {
            Some(how) => self.go_on_with(look, how),
            None => self.use_look(look),
        }
    }

    /// Whether the folder has not answered yet; the page says so. A button that needs it at once
    /// would stop the whole window on a dead drive.
    pub(super) fn is_waiting_for_folder(&mut self) -> bool {
        let is_waiting = self.setup.looks.is_waiting;
        if is_waiting {
            self.setup.error = Some(texts::NO_ANSWER.to_owned());
        }
        is_waiting
    }

    /// [`Self::look_into_folder`] just before the last button writes there: nothing may come between
    /// the two.
    pub(super) fn look_into_folder_now(&mut self) -> Task<Message> {
        self.setup.looks.forget();
        let look = self.place().map(Place::look);
        look.map_or_else(Task::none, |look| self.use_look(look))
    }

    /// Settings that have arrived are used in place of what was typed. Files without settings lead
    /// back to page 1, unless the user sets up this folder anew: more may be on their way.
    fn use_look(&mut self, look: Look) -> Task<Message> {
        if self.setup.step == Some(SetupStep::Folder) {
            self.setup.follow_look(look.state);
            return Task::none();
        }
        let shown = self.shown_pensum();
        let is_loading = self.setup.reason == SetupReason::First
            && look.state == FolderState::WithoutSettings
            && !self.setup.anew.as_ref().is_some_and(|it| it.covers(&look));
        self.setup.follow_look(look.state);
        let found = look.settings;
        let connection = found.map_or_else(Task::none, |found| self.take_over_folder(found));
        self.use_history(look.history);
        self.overtime_adjustments = look.adjustments;
        self.tell_other_pensum(shown);
        if is_loading {
            self.show_folder_page();
        }
        connection
    }

    /// The path in the field has changed; a half typed one is not looked for.
    pub(in crate::app) fn forget_typed_folder(&mut self) {
        self.setup.folder = None;
        self.setup.number = TypedNumber::Fine;
        self.setup.error = None;
        self.setup.looks.forget();
    }

    /// Goes from page 1 to the next one, in the setup as soon as the folder has answered.
    pub(super) fn leave_folder_page(&mut self, how: GoOn) -> Task<Message> {
        if !self.is_setup_open() {
            let pointer = self.setup.pointer.clone();
            self.change_data_folder(pointer, |app| {
                if app.client.is_some() {
                    app.open_work_page();
                } else {
                    app.setup.step = Some(SetupStep::Connect);
                }
            });
            return Task::none();
        }
        if self.setup.step != Some(SetupStep::Folder) {
            return Task::none();
        }
        let looks = &mut self.setup.looks;
        if looks.is_waiting && looks.goes_on.is_none() {
            // This look is about the folder in the field: another path would have ended it.
            looks.goes_on = Some(how);
            return Task::none();
        }
        if self.is_waiting_for_folder() {
            return Task::none();
        }
        if let Err(e) = typed_folder(&self.settings_form.data_dir_input) {
            self.setup.error = Some(e.to_string());
            return Task::none();
        }
        self.setup.error = None;
        let look = self.look_into_folder();
        self.setup.looks.goes_on = Some(how);
        look
    }

    /// Goes on with the typed folder although its number is damaged.
    pub(in crate::app) fn use_typed_folder(&mut self) -> Task<Message> {
        // One from before the answer does not know of it.
        self.setup.looks.forget();
        self.leave_folder_page(GoOn::AsItIs)
    }

    fn go_on_with(&mut self, look: Look, how: GoOn) -> Task<Message> {
        self.setup.follow_look(look.state.clone());
        match self.choose_folder(&look, how) {
            Ok(true) => self.go_on_in(look),
            // The page says what is wrong with the folder.
            Ok(false) => Task::none(),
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

    /// Makes the folder of `look` the chosen one; false when it cannot be used. One with files but
    /// no settings can be used only [`GoOn::Anew`].
    fn choose_folder(&mut self, look: &Look, how: GoOn) -> Result<bool, FolderError> {
        let is_loading = look.state == FolderState::WithoutSettings;
        let is_empty = look.state == FolderState::Empty;
        let is_usable = match look.state {
            FolderState::Empty | FolderState::SetUp => true,
            FolderState::WithoutSettings => how == GoOn::Anew,
            FolderState::HalfSettings
            | FolderState::Unreadable(_)
            | FolderState::NotThere
            | FolderState::TooNew
            | FolderState::DamagedNumber => false,
        };
        if is_usable {
            point_to(&look.dir, is_empty, &self.setup.pointer)?;
            self.setup.chosen.insert(look.dir.clone());
            self.setup.anew = is_loading.then(|| Anew::of(look));
        }
        Ok(is_usable)
    }

    /// Goes on with the folder of `look`; what was in use before stays where it is.
    fn go_on_in(&mut self, look: Look) -> Task<Message> {
        self.connect.start_over();
        let mut settings = Settings::new(look.dir);
        settings.autostart = self.settings.autostart;
        self.settings_seen = settings_file::seen(&settings);
        settings.mark_split_since(self.now.date());
        let account = self.account_id_in_use().to_owned();
        self.settings = settings;
        self.settings.account_id = account;
        self.replace_pensum(PensumState::before_setup());
        self.setup.schema.forget_way_back();
        self.setup.reason = SetupReason::First;
        self.setup.starts_new_history = false;
        self.setup.folder_account.clear();
        self.setup.step = Some(SetupStep::Work);
        self.fill_work();
        let taken_over = look.settings.map(|found| self.take_over_folder(found));
        self.use_history(look.history);
        self.overtime_adjustments = look.adjustments;
        if self.setup.reason == SetupReason::First {
            self.open_work_page();
        }
        if self.client.is_some() || self.connect.connecting {
            return Task::batch(taken_over);
        }
        self.connect_with_stored_token()
    }

    /// Back to page 1, also from a folder that was set up already.
    pub(super) fn back_to_folder(&mut self) -> Task<Message> {
        self.show_folder_page();
        if self.is_setup_open() {
            self.look_into_folder()
        } else {
            Task::none()
        }
    }

    /// Page 1 of the setup in place of all other pages, to choose another folder.
    pub(in crate::app) fn open_folder_page(&mut self) -> Task<Message> {
        self.page = Page::Settings;
        self.setup.reason = SetupReason::First;
        self.fill_work();
        self.show_folder_page();
        self.look_into_folder()
    }

    /// Page 1 with the folder in use.
    fn show_folder_page(&mut self) {
        self.connect.start_over();
        self.setup.looks.forget();
        self.setup.step = Some(SetupStep::Folder);
        self.setup.error = None;
        self.settings_form.data_dir_input = self.settings.data_dir.display().to_string();
        if !self.setup.number.is_to_replace(&self.settings.data_dir) {
            self.setup.number = TypedNumber::Fine;
        }
    }

    /// Uses the settings another computer has written. With another account than the one in use the
    /// account is looked for again: the token may have both.
    fn take_over_folder(&mut self, mut found: Settings) -> Task<Message> {
        let is_new = self.setup.reason != SetupReason::SecondComputer;
        self.setup.reason = SetupReason::SecondComputer;
        self.settings_seen = settings_file::seen_in_file(&found);
        found.autostart = self.settings.autostart;
        self.setup.folder_account.clone_from(&found.account_id);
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
        if self.client.is_none() {
            return self.look_for_folder_account();
        }
        if !is_other {
            return Task::none();
        }
        self.forget_loaded();
        self.client = None;
        self.connect.connected_as = None;
        self.connect_with_stored_token()
    }

    /// Asks for the accounts again while the user chooses one or while one is tried: they did not
    /// know of the settings.
    fn look_for_folder_account(&mut self) -> Task<Message> {
        let is_choosing = self.connect.connecting || !self.connect.choices.is_empty();
        if !is_choosing || self.setup.folder_account.is_empty() {
            return Task::none();
        }
        self.connect.start_over();
        self.connect.needs_account_id = false;
        self.look_up_accounts()
    }

    /// What the last page says when the account in use is not that of the settings in the folder.
    pub(crate) fn other_account_notice(&self) -> Option<String> {
        let known = &self.setup.folder_account;
        let in_use = self.account_id_in_use();
        let is_told = self.setup.reason == SetupReason::SecondComputer
            && self.client.is_some()
            && !known.is_empty()
            && known != in_use;
        let name = self.connect.account_name.as_deref();
        let name = name.map_or_else(|| format!("account {in_use}"), str::to_owned);
        is_told.then(|| {
            format!(
                "This folder was set up with another Harvest account. Start uses {name} from now on, on all your computers."
            )
        })
    }

    fn use_history(&mut self, found: FoundHistory) {
        let is_expected = self.settings.pensum_history_since.is_some();
        let starts_new = self.setup.starts_new_history;
        self.pensum.use_found(found, is_expected, starts_new);
    }

    /// The two ways out of a history that cannot be used. With `starts_new` the last button of the
    /// setup writes a new one; until then the file stays as it is.
    pub(in crate::app) fn look_at_history_again(&mut self, starts_new: bool) -> Task<Message> {
        self.setup.starts_new_history |= starts_new;
        self.look_into_folder()
    }

    /// Before the first save into a folder with a history but no settings: its pensum stays, and
    /// with a copy of the file so do the years a later first work day takes out.
    ///
    /// # Errors
    ///
    /// - A [`StoreError`] when there is no copy.
    pub(super) fn keep_found_history(&mut self) -> Result<(), StoreError> {
        if self.has_no_own_pensum() {
            return Ok(());
        }
        self.follow_found_history();
        if let Some(copy) = easy_harvest_store::pensum_history::back_up(&self.settings.data_dir)? {
            tracing::info!(copy = %copy.display(), "kept the pensum history of before the setup");
        }
        Ok(())
    }

    /// Finds the account of the stored token, as after a restart in the middle of the setup. The
    /// page for the token opens when there is none or when that fails.
    pub(in crate::app) fn connect_with_stored_token(&mut self) -> Task<Message> {
        // The page stays as it is until the store has answered.
        self.connect.connecting = true;
        self.with_stored_token(|app, token| {
            app.connect.connecting = false;
            let Some(token) = token else {
                app.setup.step = Some(SetupStep::Connect);
                return Task::none();
            };
            app.connect.start_over();
            app.connect.needs_account_id = false;
            app.connect.token_input = token;
            app.look_up_accounts()
        });
        Task::none()
    }
}
