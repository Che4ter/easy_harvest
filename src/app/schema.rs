//! An app that is too old for the files in its data folder, or cannot tell: `schema.json` there says
//! which version they are for. One page takes the place of all others then. Nothing is read or
//! written in the folder, and Harvest is asked for nothing, because an answer can lead to a save.
//! What is typed stays in memory until the folder can be used again.

use std::path::Path;

use easy_harvest_harvest::client::HarvestClient;
use easy_harvest_store::schema::{self, FolderSchema};
use easy_harvest_store::{StoreError, bootstrap::BootstrapConfig};
use easy_harvest_update::release::releases_page;

use super::account::Wait;
use super::pensum::Changer;
use super::startup::StartupStores;
use super::tasks::{REPOSITORY, on_blocking_pool};
use super::{
    ConnectForm, EasyHarvest, Message, Notices, Task, Topic, WorkDayMsg, load_start, report,
};

mod gate;
#[cfg(test)]
mod tests;
mod typed;

pub(crate) use typed::TypedNumber;

/// The title of the page of an app that is too old.
pub(crate) const TOO_OLD_TITLE: &str = "Update Easy Harvest first";
/// What it says. Also said of such a folder where another one is chosen.
pub(crate) const TOO_OLD: &str = "A newer version on another computer has changed the files in this folder. Update the app on this computer, then go on.";
/// Said of a number that nobody can tell.
pub(crate) const DAMAGED: &str =
    "The file schema.json in this folder says which version the files are for, but it is damaged.";
/// Said when a save was refused.
const NOT_SAVED: &str = "Your last change was not saved.";
/// The same to somebody who wanted to quit.
const NOT_SAVED_QUIT: &str = "Your last change was not saved. Quit again to close the app.";

/// Why the app does nothing in its data folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FolderProblem {
    /// A newer version has changed the files.
    TooOld,
    /// The number cannot be read, for this reason.
    Unreadable(String),
    /// There is no number in its file.
    Damaged,
}

impl FolderProblem {
    /// The problem that `error` is about; `None` when it is about another file than the number.
    pub(super) fn of(error: &StoreError) -> Option<Self> {
        let is_number = |path: &Path| path.file_name().is_some_and(|it| it == schema::FILE_NAME);
        match error {
            StoreError::NewerFolder { .. } => Some(Self::TooOld),
            StoreError::NotUnderstood { path } if is_number(path) => Some(Self::Damaged),
            StoreError::Read { path, source } if is_number(path) => {
                Some(Self::Unreadable(source.to_string()))
            }
            _ => None,
        }
    }

    /// The problem of `dir`, read now; `None` when this version can use the folder.
    pub(super) fn in_folder(dir: &Path) -> Option<Self> {
        match schema::read(dir) {
            Ok(FolderSchema::Newer(_)) => Some(Self::TooOld),
            Ok(FolderSchema::Current | FolderSchema::Older(_) | FolderSchema::Missing) => None,
            Err(e) => Self::of(&e),
        }
    }

    /// Whether only the page can help. A file that is locked for a moment is told by the save that
    /// failed, which can be tried again.
    pub(super) const fn needs_page(&self) -> bool {
        matches!(self, Self::TooOld | Self::Damaged)
    }
}

/// Gives the folder `dir`, which is in use from now on, the number of this version in place of a lower
/// one, before anything else is written there. When that fails the folder is used all the same. One
/// without a number gets it with the facts.
pub(super) fn begin_folder(dir: &Path, notices: &mut Notices) {
    let begun = schema::raise(dir).map_err(|e| {
        notices.note_refusal(&e, Changer::App);
        report(&e)
    });
    notices.outcome(Topic::FolderNumber, "Failed to save schema.json", &begun);
}

/// What is behind the page.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Behind {
    /// Everything of the folder, with the forms that are open.
    #[default]
    Everything,
    /// Nothing of the folder was read: the page was there from the start.
    Nothing,
    /// The user has left the page for the first one of the setup and can come back.
    Setup,
}

/// Whether a change of the user was refused.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Refused {
    #[default]
    Nothing,
    /// The page has said so.
    Seen,
    /// The window was closed.
    Unseen,
    /// Who wanted to quit has to see it first.
    HeldQuit,
}

/// The state of the page. Without a problem the page is not shown.
#[derive(Debug, Default)]
pub(crate) struct SchemaState {
    problem: Option<FolderProblem>,
    behind: Behind,
    /// The question before a damaged number is replaced is open.
    is_asking: bool,
    /// Why it was not replaced.
    error: Option<String>,
    refused: Refused,
    /// A look at the number is on its way. One at a time: on a dead drive each would keep a thread.
    is_looking: bool,
    /// Kept here, so that nothing can ask Harvest meanwhile.
    client: Option<HarvestClient>,
}

impl SchemaState {
    pub(crate) const fn problem(&self) -> Option<&FolderProblem> {
        self.problem.as_ref()
    }

    /// Whether the user is asked before a damaged number is replaced.
    pub(crate) const fn is_asking(&self) -> bool {
        self.is_asking
    }

    /// Whether the folder has not answered yet.
    pub(crate) const fn is_looking(&self) -> bool {
        self.is_looking
    }

    /// Why a damaged number was not replaced.
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// What became of a change that the user made last.
    pub(crate) const fn refused_text(&self) -> Option<&'static str> {
        match self.refused {
            Refused::Nothing => None,
            Refused::Seen | Refused::Unseen => Some(NOT_SAVED),
            Refused::HeldQuit => Some(NOT_SAVED_QUIT),
        }
    }

    /// Whether the first page of the setup was opened from this page.
    pub(crate) fn has_way_back(&self) -> bool {
        self.behind == Behind::Setup
    }

    /// Another folder was chosen.
    pub(super) fn forget_way_back(&mut self) {
        self.behind = Behind::Everything;
    }

    const fn refuse(&mut self, is_seen: bool) {
        self.refused = if is_seen {
            Refused::Seen
        } else {
            Refused::Unseen
        };
    }
}

#[derive(Debug, Clone)]
pub(crate) enum SchemaMsg {
    /// Read the number again.
    TryAgain,
    /// What was found, `None` when the folder can be used.
    Looked(Option<FolderProblem>),
    /// Open the page with all releases in the browser.
    OpenReleases,
    /// Go to the first page of the setup.
    ChooseFolder,
    /// Ask before the damaged number is replaced.
    AskToUse,
    CancelUse,
    /// Replace it.
    Use,
}

impl EasyHarvest {
    /// Whether the app is too old for its data folder.
    pub(crate) fn is_too_old(&self) -> bool {
        self.setup.schema.problem == Some(FolderProblem::TooOld)
    }

    /// Whether the page about the folder takes the place of all others. Looks at the number before
    /// a `message` that looks into the folder: a sync program may have brought a higher one.
    pub(super) fn is_folder_closed(&mut self, message: &Message) -> bool {
        if self.looks_into_folder(message) {
            self.look_at_schema();
        }
        self.setup.schema.problem.is_some()
    }

    /// Whether `message` leads to a look into the folder: every page and every day does, whose month
    /// can be another file, the window when it comes back, and a new day.
    fn looks_into_folder(&self, message: &Message) -> bool {
        let is_new_day = || self.clock.read().2.date() != self.now.date();
        let is_shown = matches!(message, Message::Nav(msg) if msg.shows_page_or_day());
        is_shown || matches!(message, Message::TrayToggle) || is_new_day()
    }

    /// Reads the number of the folder in use and shows the page when it needs one. The setup looks
    /// itself, and so does the start. Returns whether the page is shown.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as the look at the files after it.
    pub(super) fn look_at_schema(&mut self) -> bool {
        let is_open = self.setup.schema.problem.is_none() && !self.is_setup_open();
        if is_open && !self.off_thread.is_starting() {
            let found = FolderProblem::in_folder(&self.settings.data_dir);
            if let Some(problem) = found.filter(FolderProblem::needs_page) {
                self.close_folder(problem, Behind::Everything);
            }
        }
        self.setup.schema.problem.is_some()
    }

    /// Nothing of the folder was read at the start because of `problem`.
    pub(super) fn close_folder_at_start(&mut self, problem: FolderProblem) {
        self.close_folder(problem, Behind::Nothing);
    }

    fn close_folder(&mut self, problem: FolderProblem, behind: Behind) {
        tracing::warn!(?problem, "nothing is written in the data folder");
        // A connection on its way would save the account.
        self.connect.start_over();
        // Its answer would be dropped. The last page of the setup asks again when the folder is open.
        self.forget_preview();
        self.setup.schema = SchemaState {
            problem: Some(problem),
            behind,
            client: self.client.take(),
            ..SchemaState::default()
        };
    }

    /// After each message: a save in it that the folder has refused leads to the page. When it was a
    /// change of the user the window comes to say so. What the app saves by itself is not told.
    /// The setup says it on its own pages.
    pub(super) fn follow_refused_save(&mut self) -> Task<Message> {
        let Some((problem, whose)) = self.notices.take_refusal() else {
            return Task::none();
        };
        if self.is_setup_open() {
            return Task::none();
        }
        if self.setup.schema.problem.is_none() {
            self.close_folder(problem, Behind::Everything);
        }
        if whose == Changer::App {
            return Task::none();
        }
        self.tell_change_was_refused()
    }

    /// The page says that a change of the user was not saved. A downloaded version waits for the user
    /// then: the restart would take that away.
    fn tell_change_was_refused(&mut self) -> Task<Message> {
        self.setup.schema.refuse(self.window.visible);
        self.leaving.is_update_left_to_user = true;
        self.show_window()
    }

    /// Who wants to quit without having seen that a change was not saved sees it first; returns
    /// whether that is so. The second try quits.
    pub(super) fn holds_quit_to_tell(&mut self) -> bool {
        let state = &mut self.setup.schema;
        let is_held = state.problem.is_some() && state.refused == Refused::Unseen;
        if is_held {
            state.refused = Refused::HeldQuit;
        }
        is_held
    }

    /// Handles `message` while the page is shown.
    pub(super) fn update_on_schema_page(&mut self, message: Message) -> Task<Message> {
        // Without what belongs to a new day: that saves, and comes when the folder can be used.
        (self.now_stamp, self.zone, self.now) = self.clock.read();
        let task = match message {
            Message::Schema(msg) => self.update_schema(msg),
            Message::WorkDay(WorkDayMsg::Tick) => {
                let look = self.look_at_schema_again();
                Task::batch([look, self.check_for_update_when_due()])
            }
            Message::TrayToggle => {
                let look = self.look_at_schema_again();
                Task::batch([self.show_window(), look])
            }
            Message::WorkDay(msg) if msg.is_in_tray_menu() => self.tell_change_was_refused(),
            message if message.is_for_schema_page() => self.dispatch(message),
            _ => Task::none(),
        };
        if self.setup.schema.problem.is_some() {
            // An answer can have brought another one.
            let client = self.client.take();
            self.setup.schema.client = client.or_else(|| self.setup.schema.client.take());
        }
        task
    }

    pub(super) fn update_schema(&mut self, msg: SchemaMsg) -> Task<Message> {
        if self.setup.schema.problem.is_none() {
            return self.update_typed_folder(&msg);
        }
        match msg {
            SchemaMsg::TryAgain => return self.look_at_schema_again(),
            SchemaMsg::Looked(found) => return self.on_schema_read(found),
            SchemaMsg::OpenReleases => {
                if let Err(e) = open::that_detached(releases_page(REPOSITORY)) {
                    tracing::warn!(error = %e, "could not open the page of the releases");
                }
            }
            SchemaMsg::ChooseFolder => return self.choose_another_folder(),
            SchemaMsg::AskToUse => {
                self.setup.schema.error = None;
                self.setup.schema.is_asking = true;
            }
            SchemaMsg::CancelUse => self.setup.schema.is_asking = false,
            SchemaMsg::Use => return self.use_damaged_folder(),
        }
        Task::none()
    }

    /// Reads the number again, off the thread of the window: a network drive may take minutes to
    /// answer.
    fn look_at_schema_again(&mut self) -> Task<Message> {
        if std::mem::replace(&mut self.setup.schema.is_looking, true) {
            return Task::none();
        }
        let dir = self.settings.data_dir.clone();
        let look = on_blocking_pool(move || FolderProblem::in_folder(&dir));
        Task::perform(look, |found| {
            let found = found.unwrap_or_else(|e| Some(FolderProblem::Unreadable(e.to_string())));
            Message::Schema(SchemaMsg::Looked(found))
        })
    }

    fn on_schema_read(&mut self, found: Option<FolderProblem>) -> Task<Message> {
        let state = &mut self.setup.schema;
        if !std::mem::take(&mut state.is_looking) {
            return Task::none();
        }
        let Some(found) = found else {
            return self.open_folder_again();
        };
        // Locked for a moment: what is known of the number holds until it can be read.
        let is_known = state
            .problem
            .as_ref()
            .is_some_and(FolderProblem::needs_page);
        if found.needs_page() || !is_known {
            state.is_asking &= found == FolderProblem::Damaged;
            state.problem = Some(found);
        }
        Task::none()
    }

    /// The user says that this version may write in the folder.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every save of a changed store.
    fn use_damaged_folder(&mut self) -> Task<Message> {
        let state = &mut self.setup.schema;
        if !std::mem::take(&mut state.is_asking) {
            return Task::none();
        }
        let Err(e) = schema::replace_damaged(&self.settings.data_dir) else {
            return self.open_folder_again();
        };
        state.error = Some(format!("Could not save in this folder: {}", report(&e)));
        if let Some(found) = FolderProblem::of(&e).filter(FolderProblem::needs_page) {
            state.problem = Some(found);
        }
        Task::none()
    }

    /// The folder can be used: goes on where the page came in between, or starts with it.
    fn open_folder_again(&mut self) -> Task<Message> {
        self.tell_refused();
        let state = std::mem::take(&mut self.setup.schema);
        if state.behind == Behind::Everything {
            self.client = state.client;
            self.catch_up()
        } else {
            self.start_again()
        }
    }

    /// The page goes away, and with it what it said about the last change.
    fn tell_refused(&mut self) {
        if self.setup.schema.refused != Refused::Nothing {
            self.notices.tell(Topic::Refused, NOT_SAVED);
        }
    }

    /// What was missed while the page was shown: a new day, the files of other computers and what
    /// Harvest has for the page.
    fn catch_up(&mut self) -> Task<Message> {
        begin_folder(&self.settings.data_dir, &mut self.notices);
        let day = self.update_by_clock(Message::TrayMenuRefreshed);
        let arrived = self.follow_other_computers_on_page();
        let load = if self.harvest_user_id.is_some() {
            self.load_for_user()
        } else {
            self.load_profile(Wait::Quiet)
        };
        Task::batch([day, arrived, load])
    }

    /// Starts anew with the folder in use, as the app does.
    pub(super) fn start_again(&mut self) -> Task<Message> {
        self.setup.schema = SchemaState::default();
        let bootstrap = BootstrapConfig {
            data_dir: self.settings.data_dir.clone(),
        };
        let is_chosen = self.setup.pointer.exists();
        let at = (self.now_stamp, &self.zone);
        let (stores, start) = load_start(&bootstrap, None, at, self.settings.autostart, is_chosen);
        self.use_stores(stores);
        self.connect = ConnectForm::new(&self.settings.account_id);
        // Asked again, which loads the rest.
        self.harvest_user_id = None;
        self.setup.step = None;
        self.mark_figures_stale();
        self.begin_with_token(start);
        Task::none()
    }

    /// Goes to the first page of the setup, which refuses a folder that is too new. What the app
    /// holds of this folder does not go along, but the open forms do.
    fn choose_another_folder(&mut self) -> Task<Message> {
        self.tell_refused();
        let state = std::mem::take(&mut self.setup.schema);
        self.client = state.client;
        self.setup.schema.behind = Behind::Setup;
        let (dir, today) = (&self.settings.data_dir, self.now.date());
        let empty = StartupStores::before_setup(dir, today, self.settings.autostart);
        self.use_stores(empty);
        self.open_folder_page()
    }
}
