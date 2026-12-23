//! The setup: the pages from the data folder to the first balance. Whoever has settings sees
//! at most the ones after a log out.
//!
//! The data folder may be that of another computer whose files are still on their way. So nothing
//! is written there before the last button of the setup, and nothing but the settings, the pensum
//! history and, for the balance, the adjustments is read. The folder in the pointer file and the
//! token are kept at once; the rest is asked again when the app ends in the middle.

use std::collections::BTreeSet;
use std::path::PathBuf;

use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::pensum_history::Carried;
use easy_harvest_core::time::Date;
use easy_harvest_store::token::{self, TokenLoad};

use super::account::AccountRequest;
use super::pensum::AdjustmentsFile;
use super::startup::StartupStores;
use super::{
    AssignmentsLoad, BootstrapConfig, EasyHarvest, EntryMsg, Message, MidnightState, Page,
    PensumMsg, SettingsMsg, Task, UnsubmittedMsg, WorkDayMsg, append_banner, load_startup_stores,
};
use look::{GoOn, Look};
use preview::PreviewInputs;

pub(crate) use look::FolderState;
pub(super) use look::unfinished;
pub use preview::Balance;
pub(crate) use preview::Preview;
pub use start::Since;
pub(crate) use start::{StartField, StartForm};
pub(crate) use work::{VacationTask, Work};

mod finish;
mod folder;
mod look;
mod preview;
mod question;
mod start;
#[cfg(test)]
pub(super) mod tests;
mod work;

/// A page of the setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupStep {
    /// Where the data is stored.
    Folder,
    /// The token.
    Connect,
    /// The usual working hours.
    Work,
    /// Since when to count, and what was left before that.
    Start,
    /// All of it with the balance, or what was found in a folder that is set up already.
    Check,
}

impl SetupStep {
    /// Whether the page needs a connection.
    const fn is_after_connection(self) -> bool {
        matches!(self, Self::Work | Self::Start | Self::Check)
    }
}

/// Why the setup is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum SetupReason {
    /// Nobody has set up the folder yet.
    First,
    /// The settings of another computer are in the folder.
    SecondComputer,
    /// The app is set up, but nobody or somebody else is logged in. The other pages stay open.
    #[default]
    Login,
    /// Somebody who is logged in answers since when to count. The other pages stay open.
    StartDay,
}

/// Whose carryovers the app has.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum FiguresOf {
    #[default]
    User,
    /// Somebody of another Harvest account than before has connected since the start.
    AnotherAccount,
}

/// The task somebody books vacation on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TaskChoice {
    /// Not answered yet.
    #[default]
    Open,
    Task(i64),
    NotInTheList,
}

/// What the setup shows and what was typed there.
#[derive(Default)]
pub(crate) struct SetupState {
    pub step: Option<SetupStep>,
    pub reason: SetupReason,
    /// The usual values do not fit, so their fields are open.
    pub is_changing: bool,
    pub week_input: String,
    pub pensum_input: String,
    pub days_input: String,
    pub task: TaskChoice,
    pub task_search: String,
    pub start: StartForm,
    pub preview: Preview,
    /// What will count as left from before the start day: typed on page 4, or earlier in the
    /// settings.
    brought_along: Option<Carried>,
    /// What is known of the file with the adjustments of the overtime.
    adjustments: AdjustmentsFile,
    /// The number of the last request for the balance; the answer of an earlier one is not used.
    preview_gen: u64,
    /// What that request is for; `None` when there is none.
    previewed: Option<PreviewInputs>,
    preview_requests: Option<iced::task::Handle>,
    pub error: Option<String>,
    /// What was found in the folder, as far as anybody has looked.
    pub folder: Option<FolderState>,
    /// The OneDrive folder of the company.
    pub company: Option<PathBuf>,
    /// The file that names the data folder.
    pub pointer: PathBuf,
    /// The looks into the folder that are on their way.
    looks: look::Looks,
    /// The folder without settings the user sets up anew.
    anew: Option<look::Anew>,
    /// The account in the settings of another computer.
    folder_account: String,
    /// The folders the user has chosen. One of them that is missing is not created again.
    chosen: BTreeSet<PathBuf>,
    /// The user starts a new pensum history in place of one that cannot be used.
    starts_new_history: bool,
    /// The bar about a missing start day is closed until the next start.
    is_question_closed: bool,
    /// The start day that the question replaces.
    replaced_start: Option<Date>,
    figures_of: FiguresOf,
    /// The page the question was opened on.
    opened_on: Option<Page>,
}

/// Leaves out what was typed and the folders, whose paths can name a person.
impl std::fmt::Debug for SetupState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SetupState")
            .field("step", &self.step)
            .field("reason", &self.reason)
            .finish_non_exhaustive()
    }
}

impl SetupState {
    /// Nothing is shown yet; the file `pointer` names the data folder. Boxed, because the app is
    /// moved around and hardly ever needs it.
    pub(super) fn new(pointer: PathBuf, company: Option<PathBuf>) -> Box<Self> {
        Box::new(Self {
            company,
            pointer,
            ..Self::default()
        })
    }
}

/// What the start knows of the data folder.
pub(super) struct SetupStart {
    /// What is there in place of settings; `None` when there are some.
    pub unfinished: Option<FolderState>,
    /// The user has chosen the folder in the setup before.
    pub is_chosen: bool,
    /// The folder to suggest when they have not.
    pub suggested: PathBuf,
    /// Nobody has used the app on this computer yet.
    pub is_first_start: bool,
}

#[derive(Debug, Clone)]
pub enum SetupMsg {
    /// The orange button.
    Next,
    /// The settings of the folder are gone for good.
    SetUpAnew,
    /// What is in the folder, with the number of the look.
    Looked(u64, Box<Look>),
    Back,
    /// The values are right.
    FitsMe,
    /// They are not: open the fields.
    Change,
    WeekChanged(String),
    PensumChanged(String),
    DaysChanged(String),
    TaskPicked(TaskChoice),
    /// The search above the list of the tasks.
    TaskSearched(String),
    LoadTasks,
    Since(Since),
    OvertimeChanged(String),
    VacationChanged(String),
    StartDayChanged(String),
    /// The balance, with the number of the request.
    Previewed(u64, Result<Balance, String>),
    /// The balance with this number takes long.
    PreviewIsSlow(u64),
    /// Ask for the bookings again.
    TryPreview,
    /// The last button.
    Finish,
    /// Something on the last page is wrong: back to the page where it was entered.
    ChangeOn(SetupStep),
    /// Somebody else is connected.
    NotMe,
    /// The bar about a missing start day: answer now.
    AnswerStart,
    /// The bar goes away until the next start.
    CloseStartQuestion,
    /// Count from this year on, because the ones before it have no bookings.
    CountFrom(i32),
}

/// The page to begin with; `None` for somebody who is connected and has settings. A setup that is
/// not finished begins with the folder again, so that everybody sees which one it is.
pub(super) fn first_step(is_connected: bool, is_unfinished: bool) -> Option<SetupStep> {
    match (is_connected, is_unfinished) {
        (true, false) => None,
        (false, false) => Some(SetupStep::Connect),
        (_, true) => Some(SetupStep::Folder),
    }
}

/// Whether `message` counts while the setup is open. Everything else belongs to a page that is not
/// shown, to the work day in the tray menu, or is a late answer for one of them.
fn is_for_setup(message: &Message) -> bool {
    match message {
        Message::Entry(msg) => matches!(**msg, EntryMsg::AssignmentsLoaded(..)),
        Message::Settings(msg) => matches!(
            msg,
            SettingsMsg::DataDirChanged(_)
                | SettingsMsg::PickDataDir
                | SettingsMsg::DataDirPicked(_)
        ),
        Message::Pensum(msg) => matches!(msg, PensumMsg::TryAgain | PensumMsg::StartNew),
        Message::Unsubmitted(msg) => matches!(msg, UnsubmittedMsg::CompanyLoaded(_)),
        Message::Nav(_)
        | Message::WorkDay(_)
        | Message::Stats(_)
        | Message::Vacation(_)
        | Message::Billable(_)
        | Message::ProjectTracking(_)
        | Message::Bookings(_)
        | Message::Team(_)
        | Message::ExtraVacation(_)
        | Message::CarryoverComputed(..)
        | Message::TestVersionsToggled(_) => false,
        _ => true,
    }
}

impl EasyHarvest {
    /// The token of the credential store. Before the setup is finished a plaintext one in the data
    /// folder stays where it is.
    pub(super) fn stored_token(&mut self) -> Option<ApiToken> {
        let loaded = if self.is_setup_open() {
            token::load_stored(&*self.credentials)
        } else {
            token::load(&*self.credentials, &self.settings.data_dir)
        };
        self.keep_token_notices(&loaded);
        loaded.token
    }

    /// Whether the setup is open: there are no other pages, and nothing is written into the data
    /// folder.
    pub(crate) fn is_setup_open(&self) -> bool {
        let is_setup = matches!(
            self.setup.reason,
            SetupReason::First | SetupReason::SecondComputer
        );
        self.setup.step.is_some() && is_setup
    }

    /// What is wrong with the chosen folder, for the pages after the first one.
    pub(crate) fn setup_folder_problem(&self) -> Option<String> {
        let dir = &self.settings.data_dir;
        self.is_setup_open()
            .then(|| self.setup.folder_problem(dir))?
    }

    /// Whether the tasks are still on their way.
    pub(crate) fn is_loading_tasks(&self) -> bool {
        self.assignments_load == AssignmentsLoad::Waiting
    }

    /// The page of the setup in the place of the settings.
    pub(crate) fn setup_step(&self) -> Option<SetupStep> {
        let without_account = self.client.is_none().then_some(SetupStep::Connect);
        self.setup.step.or(without_account)
    }

    /// Uses what the start has read and begins with the page that follows.
    pub(super) fn begin(&mut self, start: SetupStart, loaded: TokenLoad) {
        if start.unfinished.is_none() {
            self.start_with_loaded_history();
        }
        self.apply_token_load(loaded);
        self.open_setup(start);
        #[cfg(not(target_os = "macos"))]
        self.sync_tray_phase();
    }

    fn open_setup(&mut self, start: SetupStart) {
        let has_token = self.client.is_some();
        if start.unfinished.is_none() {
            self.setup.step = first_step(has_token, false);
            return;
        }
        // Which account the token is for is in the settings, so it has to be asked for again.
        self.client = None;
        self.page = Page::Settings;
        self.setup.reason = SetupReason::First;
        self.setup.step = first_step(has_token, true);
        let dir = if start.is_chosen {
            self.settings.data_dir.clone()
        } else {
            start.suggested
        };
        if start.is_chosen {
            self.setup.chosen.insert(self.settings.data_dir.clone());
        }
        self.settings_form.data_dir_input = dir.display().to_string();
        self.fill_work();
        self.setup.folder = self.place().map(|place| place.look().state);
    }

    pub(super) fn update_setup(&mut self, msg: SetupMsg) -> Task<Message> {
        match msg {
            SetupMsg::Next => match self.setup_step() {
                Some(SetupStep::Folder) => return self.leave_folder_page(GoOn::AsItIs),
                Some(SetupStep::Start) => self.leave_start_page(),
                Some(SetupStep::Check) => return self.finish(),
                Some(SetupStep::Connect | SetupStep::Work) | None => {}
            },
            SetupMsg::SetUpAnew => return self.leave_folder_page(GoOn::Anew),
            SetupMsg::Looked(number, look) => return self.on_looked(number, *look),
            SetupMsg::Back => return self.go_back(),
            SetupMsg::FitsMe => return self.on_fits_me(),
            SetupMsg::Change => self.open_work_fields(),
            SetupMsg::WeekChanged(v) => self.type_work(|setup| setup.week_input = v),
            SetupMsg::PensumChanged(v) => self.type_work(|setup| setup.pensum_input = v),
            SetupMsg::DaysChanged(v) => self.type_work(|setup| setup.days_input = v),
            SetupMsg::TaskPicked(task) => self.type_work(|setup| setup.task = task),
            SetupMsg::TaskSearched(text) => self.setup.task_search = text,
            SetupMsg::LoadTasks => return self.load_tasks_again(),
            SetupMsg::Since(since) => self.type_start(|start| start.since = since),
            SetupMsg::OvertimeChanged(v) => self.type_start(|start| start.overtime_input = v),
            SetupMsg::VacationChanged(v) => self.type_start(|start| start.vacation_input = v),
            SetupMsg::StartDayChanged(v) => self.type_start(|start| start.day_input = v),
            SetupMsg::Previewed(number, result) => self.on_previewed(number, result),
            SetupMsg::PreviewIsSlow(number) => self.on_preview_is_slow(number),
            SetupMsg::TryPreview => self.forget_preview(),
            SetupMsg::Finish => return self.finish(),
            SetupMsg::ChangeOn(step) => self.change_on(step),
            SetupMsg::NotMe => {
                self.setup.step = Some(SetupStep::Connect);
                self.setup.error = None;
                return self.ask_for_account();
            }
            SetupMsg::AnswerStart => self.answer_start(),
            SetupMsg::CloseStartQuestion => self.setup.is_question_closed = true,
            SetupMsg::CountFrom(year) => self.count_from(year),
        }
        Task::none()
    }

    /// Handles `message` while the setup is open.
    pub(super) fn update_in_setup(&mut self, message: Message) -> Task<Message> {
        self.refresh_now();
        if matches!(message, Message::WorkDay(WorkDayMsg::Tick)) {
            let look = self.look_into_folder();
            return Task::batch([look, self.check_for_update_when_due()]);
        }
        if is_for_setup(&message) {
            self.handle(message)
        } else {
            Task::none()
        }
    }

    /// The window is shown again: the files may be there now, and a connection that was on its way
    /// ended when the window was closed.
    pub(super) fn resume_setup(&mut self) -> Task<Message> {
        let look = self.look_into_folder();
        let is_later = self.setup.step.is_some_and(SetupStep::is_after_connection);
        if is_later && self.client.is_none() && !self.connect.connecting {
            return Task::batch([look, self.connect_with_stored_token()]);
        }
        look
    }

    /// After each message: it can end a connection, bring the tasks or change what the balance is
    /// calculated from.
    pub(super) fn follow_setup(&mut self) -> Task<Message> {
        let is_later = self.setup.step.is_some_and(SetupStep::is_after_connection);
        if is_later && self.client.is_none() && !self.connect.connecting && self.window.visible {
            self.setup.step = Some(SetupStep::Connect);
        }
        self.follow_question();
        self.follow_known();
        self.preselect_task();
        self.follow_preview().unwrap_or_else(Task::none)
    }

    /// Before the settings get the account somebody connects with.
    pub(super) fn meet_account(&mut self, account: &str) {
        let known = &self.settings.account_id;
        if !known.is_empty() && known != account {
            self.setup.figures_of = FiguresOf::AnotherAccount;
        }
    }

    /// Goes to the page after the connection. Whoever `is_same_person` or `is_usual_account` has
    /// confirmed the values before.
    pub(super) fn follow_connection(
        &mut self,
        is_same_person: bool,
        is_usual_account: bool,
    ) -> Task<Message> {
        match self.setup.reason {
            SetupReason::First => {
                self.open_work_page();
                self.look_into_folder()
            }
            SetupReason::SecondComputer => {
                self.setup.step = Some(SetupStep::Check);
                self.look_into_folder()
            }
            SetupReason::Login | SetupReason::StartDay => {
                let is_asked = self.setup.step == Some(SetupStep::Connect) && is_same_person;
                if is_asked || !(is_same_person || is_usual_account) {
                    self.open_work_page();
                } else if !is_same_person {
                    self.setup.step = None;
                    self.page = Page::Day;
                }
                Task::none()
            }
        }
    }

    /// Goes on with the settings of another computer, unless they are gone again.
    fn finish_on_second_computer(&mut self) -> Task<Message> {
        if self.is_waiting_for_folder() {
            return Task::none();
        }
        let account = self.setup.folder_account.clone();
        let look = self.look_into_folder_now();
        if self.setup.folder != Some(FolderState::SetUp)
            || self.client.is_none()
            // The page says it only now.
            || self.setup.folder_account != account
        {
            return look;
        }
        self.setup.step = None;
        self.start_with_folder()
    }

    /// Ends the setup: reads the whole data folder, as a start does, and opens the day page.
    fn start_with_folder(&mut self) -> Task<Message> {
        // From now on it is as after any other start, also for a log out.
        self.setup.reason = SetupReason::Login;
        self.setup.error = None;
        self.setup.is_changing = false;
        let account = self.account_id_in_use().to_owned();
        let bootstrap = BootstrapConfig {
            data_dir: self.settings.data_dir.clone(),
        };
        let at = (self.now_stamp, &self.zone);
        let stores = load_startup_stores(&bootstrap, None, at, self.settings.autostart);
        self.use_stores(stores);
        self.start_with_loaded_history();
        // Moves a token out of the plaintext file of an older version.
        self.stored_token();
        if self.settings.account_id != account {
            if !self.settings.account_id.is_empty() {
                self.forget_web_address();
            }
            self.settings.account_id = account;
            self.save_settings_or_warn();
        }
        self.recompute_expected_hours();
        self.page = Page::Day;
        #[cfg(not(target_os = "macos"))]
        self.sync_tray_phase();
        if self.harvest_user_id.is_some() {
            self.load_for_user()
        } else {
            self.load_profile()
        }
    }

    /// Puts the stores that were just read in the place of the empty ones.
    fn use_stores(&mut self, stores: StartupStores) {
        let today = self.now.date();
        self.current_date = today;
        self.settings = stores.settings;
        self.settings_seen = stores.settings_seen;
        self.settings_writes = stores.settings_writes;
        self.work_day_store = stores.work_day_store;
        self.favorites = stores.favorites;
        self.set_templates(stores.templates);
        self.project_tracking = stores.project_tracking;
        self.overtime_adjustments = stores.overtime_adjustments;
        self.team_settings = stores.team_settings;
        self.pensum = stores.pensum;
        self.midnight = MidnightState::after_startup(today, stores.split_days);
        // The app may have been started in the year before.
        self.show_overtime_year(today.year());
        self.show_vacation_year(today.year());
        self.show_billable_year(today.year());
        self.show_projects_year(today.year());
        let address = self.settings.harvest_web_address.clone();
        self.settings_form.web_address_input = address.unwrap_or_default();
        if let Some(banner) = stores.banner {
            append_banner(&mut self.error_banner, banner);
        }
    }

    /// What the setup needs once the user is known: the tasks, and the web address, which only an
    /// administrator can look up.
    pub(super) fn load_for_setup(&mut self) -> Task<Message> {
        let company = self.load_company_task();
        let company = self.for_account(AccountRequest::Company, company);
        Task::batch([company, self.load_tasks_again()])
    }

    /// Asks for the tasks again, or first for the user.
    fn load_tasks_again(&mut self) -> Task<Message> {
        self.assignments_load = AssignmentsLoad::Waiting;
        if self.harvest_user_id.is_none() {
            return self.load_profile();
        }
        self.assignments_gen += 1;
        self.load_assignments_task()
    }
}
