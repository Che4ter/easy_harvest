use iced::widget::{button, container, row, text};
use iced::{self, Color, Element, Subscription, Task, Theme, keyboard, window};

use crate::ui::{
    ACCENT, BACKGROUND, DANGER, SUCCESS, TEXT_PRIMARY, billable_view, bookings_view, day_view,
    project_tracking_view, settings_view, stats_view, team_view, vacation_view,
};
use easy_harvest_core::models::{CreateTimeEntry, ProjectAssignment, TimeEntry, UpdateTimeEntry};
use easy_harvest_core::state::cache::ProjectCache;
use easy_harvest_core::state::favorites::{Favorites, ProjectOption};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::ComputedCarryover;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::templates::{TemplateChoice, Templates};
#[cfg(not(target_os = "macos"))]
use easy_harvest_core::state::work_day::WorkPhase;
use easy_harvest_core::stats::{HolidayStats, YearBalance};
use easy_harvest_core::time::{Date, LocalDateTime, Timestamp, Zone};
use easy_harvest_harvest::client::HarvestClient;
use easy_harvest_platform::autostart;
use easy_harvest_store::bootstrap::{BootstrapConfig, company_folder};
use easy_harvest_store::persistence::WorkDayStore;
use easy_harvest_store::{Seen, Tracked};
#[cfg(test)]
use easy_harvest_update::installation::Installation;
use easy_harvest_update::installer::{InstallError, UpdateAssets};
use easy_harvest_update::release::Channel;

mod account;
mod assignments;
mod banner;
mod billable;
mod booked_hours;
mod bookings;
mod budget_form;
mod carryover;
mod carryover_form;
mod clock;
mod connect;
mod data_folder;
#[cfg(test)]
mod drawn;
mod empty_years;
mod entries;
mod entry_save;
#[cfg(test)]
mod gallery;
#[cfg(test)]
mod harvest_stub;
mod late_booking;
mod leaving;
mod managed_budgets;
mod midnight;
mod pensum;
mod pensum_follow_up;
mod person;
mod profile;
mod project_choice;
mod project_search;
mod project_tracking;
mod report;
mod running_timer;
mod settings;
mod settings_save;
mod setup;
mod startup;
mod stats;
mod stores;
mod subscription;

pub(crate) use clock::Clock;
pub use clock::system_now;
mod tasks;
mod team;
mod unsubmitted_warning;
mod update;
mod update_check;
mod vacation;
mod vacation_booking;
mod vacation_task;
mod view;
mod web_address;
mod work_day;
mod work_day_edit;
mod work_day_save;

pub(crate) use assignments::AssignmentsLoad;
pub(crate) use billable::{BillableMsg, BillablePageState, BillableSummary};
pub(crate) use booked_hours::BookingState;
pub(crate) use bookings::{BookingsMsg, BookingsPageState, Load, Period, PersonChoice, Whose};
pub(crate) use budget_form::BudgetForm;
use connect::Hosts;
pub(crate) use connect::{ConnectForm, TOKEN_INPUT_ID};
pub(crate) use connect::{ConnectMsg, CurrentUserInfo};
pub(crate) use entries::template_choice_message;
pub(crate) use entries::{EntryForm, EntryMsg};
pub(crate) use entry_save::SaveError;
pub(crate) use leaving::{Change, LeavingMsg};
pub(crate) use managed_budgets::ManagedLoad;
pub(crate) use midnight::MidnightState;
pub(crate) use pensum::{ExtraVacationForm, ListedPensum, PensumEffect, PensumForm};
pub(crate) use pensum::{ExtraVacationMsg, ListEntry, PensumMsg, PensumState, Row as PensumRow};
pub(crate) use pensum_follow_up::{CorrectionStep, Group};
pub(crate) use person::Person;
pub(crate) use profile::percentage_text;
pub(crate) use project_choice::{Offered, project_label, project_name};
pub(crate) use project_tracking::{
    BudgetSummary, DragState, ProjectTrackingMsg, ProjectTrackingPageState, SplitState,
};
pub(crate) use project_tracking::{budget_preview, managed_card_title};
pub(crate) use report::{full_text, report, without_full_stop};
pub(crate) use running_timer::RunningSince;
pub(crate) use settings::SettingsMsg;
pub(crate) use settings::{SettingsFormState, TemplateFormState, ValidatedProfile};
pub(crate) use settings_save::SettingsWrites;
pub(crate) use setup::SetupMsg;
use setup::SetupState;
pub(crate) use setup::{FolderState, Preview, SetupStep, StartField, VacationTask, Work};
pub(crate) use setup::{Since, TaskChoice};
#[cfg(test)]
use startup::StartupStores;
pub(crate) use startup::{append_banner, append_problem_banner};
use startup::{
    initial_settings_form, join_notices, load_credentials, load_start, load_startup_stores,
};
pub(crate) use stats::{OvertimeAdjustmentForm, StatsMsg};
pub(crate) use team::{TeamMsg, TeamPageState};
pub(crate) use unsubmitted_warning::{UnsubmittedMsg, WEB_ADDRESS_INPUT_ID};
pub(crate) use update::{DatePickerState, NavMsg};
pub(crate) use update_check::{UpdateCheck, UpdateSchedule, UpdateState};
pub(crate) use vacation::{VacationForm, VacationMsg, VacationPageState, VacationSummary};
pub(crate) use vacation_task::{SETTINGS_PAGE_ID, VACATION_TASK_SEARCH_ID};
pub(crate) use work_day::WorkDayMsg;
pub(crate) use work_day_edit::WorkDayEditState;

#[cfg(test)]
mod tests;

// ── Page ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Page {
    Settings,
    Day,
    Stats,
    Vacation,
    Billable,
    ProjectTracking,
    Bookings,
    Team,
}

// ── Message ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub(crate) enum Message {
    // Navigation / Date picker
    Nav(NavMsg),

    // Tray
    TrayToggle,
    TrayReady,
    /// No icon, and none will come.
    TrayUnavailable,
    /// The desktop shows no icons at the moment.
    TrayHidden,
    TrayMenuRefreshed,
    QuitApp,
    Leaving(LeavingMsg),

    // Entries / Timer
    Entry(Box<EntryMsg>),

    // Work day
    WorkDay(WorkDayMsg),

    // Settings
    Settings(SettingsMsg),
    Connect(ConnectMsg),
    Setup(SetupMsg),

    // Stats
    Stats(StatsMsg),

    // Vacation
    Vacation(VacationMsg),

    // Billable
    Billable(BillableMsg),

    // Project Tracking
    ProjectTracking(ProjectTrackingMsg),
    Bookings(BookingsMsg),

    // Team
    Team(TeamMsg),

    // Pensum history
    Pensum(PensumMsg),
    ExtraVacation(ExtraVacationMsg),

    /// The carryovers of a person by the year they go into, with the number of the job.
    CarryoverComputed(
        Person,
        u64,
        Result<std::collections::BTreeMap<i32, ComputedCarryover>, String>,
    ),

    // Unsubmitted-weeks warning
    Unsubmitted(UnsubmittedMsg),

    // Window lifecycle
    WindowIdReceived(Option<window::Id>),
    /// The window moved to a monitor with a different DPI scale.
    WindowRescaled(window::Id),
    /// Second step of the post-rescale surface refresh: restore the real size.
    WindowSizeRestore(window::Id, iced::Size),
    WindowCloseRequested(window::Id),

    // Current user — fetched on startup so we can filter time-entry requests
    /// A load needs the user id first.
    LoadProfile,
    CurrentUserLoaded(Result<CurrentUserInfo, String>),
    /// An answer for the account with this number.
    OfAccount(u64, Box<Message>),

    // How the release check on this channel ended.
    UpdateCheckResult(Channel, UpdateCheck),
    TestVersionsToggled(bool),
    NoticeClosed(banner::Notice),
    // Open the page of the offered release on GitHub in the default browser
    OpenReleases,
    // User clicked "Update now" (valid from Available or Failed states)
    StartUpdate,
    // Download + checksum fetch finished: Ok((bytes, expected_checksum_hex))
    UpdateDownloaded(Result<Vec<u8>, String>),
    // Binary replace + relaunch finished: Ok(()) means the new process was
    // spawned and this process should now quit.
    UpdateInstalled(Result<(), InstallError>),

    /// A window was drawn, reported until the first one was.
    WindowDrawn,

    // Focus
    TabPressed {
        shift: bool,
    },
}

// ── App state ─────────────────────────────────────────────────────────────────

/// Whether the main window is shown and whether a tray icon can bring it back.
#[derive(Debug, Clone, Copy)]
pub(crate) struct WindowState {
    /// The tray icon exists, so closing the window hides it instead of quitting.
    pub tray_available: bool,
    /// The window is on screen; the clock tick runs faster while it is.
    pub visible: bool,
    /// The app may bring its window to the front. Wayland leaves that to the user: `winit`
    /// ignores it there and writes a warning, so a covered window stays covered.
    pub can_come_to_front: bool,
}

/// Decided by the same variables as in `winit`, which makes the window.
fn runs_on_wayland() -> bool {
    let is_set = |name| std::env::var_os(name).is_some_and(|value| !value.is_empty());
    cfg!(target_os = "linux")
        && ["WAYLAND_DISPLAY", "WAYLAND_SOCKET"]
            .into_iter()
            .any(is_set)
}

impl WindowState {
    /// Assumes that the tray works on Linux and Windows, until its subscription says otherwise.
    fn at_start() -> Self {
        Self {
            tray_available: cfg!(not(target_os = "macos")),
            visible: true,
            can_come_to_front: !runs_on_wayland(),
        }
    }
}

pub(crate) struct EasyHarvest {
    pub page: Page,
    /// Source of the current time; `now` and `now_stamp` are refreshed from it
    /// at the top of every `update`.
    pub clock: Clock,
    /// The local date and time as of the current message; views read this.
    pub now: LocalDateTime,
    /// The current instant as of the current message (cache stamps and TTLs).
    pub now_stamp: Timestamp,
    /// The clock's time zone as of the current message; durations and offsets use it.
    pub zone: Zone,
    pub settings: Settings,
    /// What `settings.json` held when it was last read or written; a save writes the difference.
    pub settings_seen: Seen,
    /// Whether settings saves may write `settings.json` (not after an unreadable startup load).
    pub settings_writes: SettingsWrites,
    pub client: Option<HarvestClient>,
    /// Where the Harvest API token is persisted (the OS credential store).
    pub credentials: Box<dyn easy_harvest_store::token::CredentialStore>,
    /// Harvest user-id of the authenticated account.
    /// Used to filter `/time_entries` requests so that managers only see their
    /// own entries and not those of every member on their projects.
    pub harvest_user_id: Option<i64>,
    /// Requests to stop when the user logs out or changes the account.
    account_requests: Box<account::AccountRequests>,
    /// Whether the authenticated account has Harvest Administrator access.
    /// Resolved from `/v2/users/me` on each connect; not persisted, since it
    /// depends on the live token rather than a saved preference.
    pub harvest_user_is_admin: bool,
    pub assignments: Vec<ProjectAssignment>,
    /// Whether `assignments` is what Harvest answered.
    pub assignments_load: AssignmentsLoad,
    pub favorites: Tracked<Favorites>,
    pub current_date: Date,
    pub entries: Vec<TimeEntry>,
    /// The day `entries` are the answer for; without entries the page says whether it is the shown one.
    day_loaded: Option<Date>,
    pub entry_form: Option<EntryForm>,
    /// Request numbers and the age of the running entry's hours.
    pub booking: BookingState,
    pub pending_delete: Option<i64>,
    pub work_day_store: WorkDayStore,
    pub year_balance: Option<YearBalance>,
    pub holiday_stats: Option<HolidayStats>,
    pub month_summaries: Option<Vec<easy_harvest_core::stats::MonthSummary>>,
    pub loading: bool,
    pub error_banner: Option<String>,
    /// Token storage problem (e.g. the token is only held for this session).
    /// Shown above `error_banner` and kept across page changes; cleared by a
    /// successful token save or Disconnect.
    pub token_notice: Option<String>,
    /// The advice after a plaintext file with a token was found; stays until the user closes it.
    pub old_token_notice: Option<String>,
    /// `Some(harvest_user_id)` of the `TeamMember` currently being viewed
    /// read-only via the Team tab's "Impersonate" button; `None` when the
    /// team lead is viewing their own data (the normal state).
    pub impersonating: Option<i64>,

    // Generation counters — prevent stale async results from overwriting fresh data
    pub entries_gen: u64,
    /// A Harvest timer running since an earlier day, shown on today's view.
    pub running_since: Option<RunningSince>,
    pub assignments_gen: u64,
    pub vacation_gen: u64,
    pub billable_gen: u64,
    pub stats_gen: u64,
    pub project_tracking_gen: u64,
    /// Generation for managed project budget loads; separate from
    /// `project_tracking_gen` so year switches (which reload manual entries)
    /// don't drop managed results. Lives here, not on the Projects page
    /// state, so it keeps counting when that state is rebuilt (disconnect,
    /// data folder change) and stale in-flight results can't match.
    pub managed_budgets_gen: u64,
    /// Generation for the bookings looked for after a pensum change. Here, not on the pensum
    /// state, for the same reason.
    follow_up_gen: u64,
    carryover_jobs: carryover::CarryoverJobs,

    // Sub-states
    pub settings_form: SettingsFormState,
    pub(crate) connect: ConnectForm,
    hosts: Hosts,
    pub template_form: TemplateFormState,
    pub work_day_edit: WorkDayEditState,
    /// Last-seen date and whether a midnight split is pending.
    pub midnight: MidnightState,
    pub vacation: VacationPageState,
    pub billable: BillablePageState,
    pub project_tracking: ProjectTrackingPageState,
    pub bookings: Box<BookingsPageState>,
    pub team_settings: Tracked<easy_harvest_core::state::team::TeamSettings>,
    pub team: TeamPageState,
    /// The pensum history of the user and the team members, with their computed carryover.
    pub pensum: PensumState,
    pub date_picker: DatePickerState,

    pub window_id: Option<window::Id>,
    pub window: WindowState,
    leaving: Box<leaving::Leaving>,
    pub update_state: UpdateState,
    pub update_schedule: UpdateSchedule,

    /// Past weeks with unsubmitted time, oldest first (last successful check).
    pub unsubmitted_weeks: Vec<easy_harvest_core::unsubmitted::UnsubmittedWeek>,
    /// When the last check was started — throttles window-reopen checks.
    pub unsubmitted_checked_at: Option<std::time::Instant>,
    /// × pressed this session; deliberately not persisted.
    pub unsubmitted_dismissed: bool,

    pub(crate) setup: Box<SetupState>,

    // Templates
    pub templates: Tracked<Templates>,
    /// Searchable "More" list for templates past the visible chips.  Rebuilt
    /// by `refresh_template_overflow` whenever `templates` changes.
    pub template_overflow: iced::widget::combo_box::State<TemplateChoice>,

    // Overtime tab
    pub overtime_year: i32,
    pub overtime_adjustments: Tracked<OvertimeAdjustmentStore>,
    pub overtime_adj_form: Option<OvertimeAdjustmentForm>,

    // Cached computations
    pub cached_project_options: Vec<ProjectOption>,
    pub cached_expected_hours: f64,

    // Tray phase — shared with the tray thread so the context menu is phase-aware
    #[cfg(not(target_os = "macos"))]
    pub tray_phase: std::sync::Arc<std::sync::Mutex<Option<WorkPhase>>>,
    #[cfg(not(target_os = "macos"))]
    pub tray_update_notify: std::sync::Arc<tokio::sync::Notify>,
}

// ── Theme ─────────────────────────────────────────────────────────────────────

fn app_theme() -> Theme {
    Theme::custom(
        "EasyHarvest".to_string(),
        iced::theme::Palette {
            background: BACKGROUND,
            text: TEXT_PRIMARY,
            primary: ACCENT,
            success: SUCCESS,
            warning: ACCENT,
            danger: DANGER,
        },
    )
}

// ── Run ───────────────────────────────────────────────────────────────────────

/// The Inter weights the app uses.
const FONTS: [&[u8]; 2] = [
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-Medium.ttf"),
];

fn window_settings() -> window::Settings {
    window::Settings {
        size: iced::Size::new(520.0, 720.0),
        // Narrower, the rows of the pensum list in the settings run over their card.
        min_size: Some(iced::Size::new(480.0, 480.0)),
        resizable: true,
        decorations: true,
        // Intercept close on Linux/Windows so the tray can keep the process
        // (and tray icon) alive when the window is closed.
        exit_on_close_request: cfg!(target_os = "macos"),
        icon: window_icon(),
        ..Default::default()
    }
}

fn window_icon() -> Option<window::Icon> {
    // RGBA8 128×128 — crisp on 2× Retina; the OS downscales for standard DPI.
    const DATA: &[u8] = include_bytes!("../assets/window_64.rgba8");
    window::icon::from_rgba(DATA.to_vec(), 128, 128).ok()
}

fn window_title(_state: &EasyHarvest, _window: window::Id) -> String {
    "Easy Harvest".to_string()
}

fn window_theme(_state: &EasyHarvest, _window: window::Id) -> Theme {
    app_theme()
}

/// Run the application until its last window closes. `no_guard` is why a second running copy
/// cannot be noticed, for the log.
///
/// # Errors
///
/// - Returns the [`iced::Error`] if the runtime or the window system cannot be started.
pub fn run(no_guard: Option<String>) -> iced::Result {
    // Use `daemon` instead of `application` so the process (and tray icon)
    // stays alive when the window is closed.  The initial window is opened
    // manually inside `EasyHarvest::new`.
    let [regular, medium] = FONTS;
    let boot = move || EasyHarvest::new(no_guard.as_deref());
    iced::daemon(boot, EasyHarvest::update, EasyHarvest::view)
        .title(window_title)
        .theme(window_theme)
        .font(regular)
        .font(medium)
        .default_font(crate::ui::FONT_REGULAR)
        .subscription(EasyHarvest::subscription)
        .run()
}

// ── Init ──────────────────────────────────────────────────────────────────────

/// Prints only the current page: the full state is large and holds the
/// HTTP client and form inputs.
impl std::fmt::Debug for EasyHarvest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EasyHarvest")
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

impl EasyHarvest {
    /// Re-read the clock; called at the top of every `update`. Returns the date before a forward
    /// date change.
    pub(super) fn refresh_now(&mut self) -> Option<Date> {
        let had_zone = !self.zone.is_unknown();
        (self.now_stamp, self.zone, self.now) = self.clock.read();
        if had_zone {
            startup::log_unknown_zone(&self.zone);
        }
        self.on_clock_read()
    }

    pub(crate) fn new(no_guard: Option<&str>) -> (Self, Task<Message>) {
        #[cfg(debug_assertions)]
        let t0 = std::time::Instant::now();
        let pointer = BootstrapConfig::config_path();
        let is_chosen = pointer.exists();
        let (bootstrap, boot_problem) = BootstrapConfig::load();
        let (now_stamp, zone, now) = Clock::System.read();
        let mut logging = startup::start_log(&bootstrap.data_dir, no_guard, &zone);
        let today = now.date();
        let at = (now_stamp, &zone);
        let autostart = autostart::is_enabled();
        let (stores, start) = load_start(&bootstrap, boot_problem, at, autostart, is_chosen);
        let settings = stores.settings;
        #[cfg(debug_assertions)]
        tracing::info!(elapsed = ?t0.elapsed(), "startup: JSON loads done");

        let (credentials, loaded_token) = load_credentials(&settings.data_dir, &start);
        #[cfg(debug_assertions)]
        tracing::info!(elapsed = ?t0.elapsed(), "startup: load_token (keyring) done");

        let mut state = Self {
            page: Page::Settings,
            clock: Clock::System,
            now,
            now_stamp,
            zone,
            // They borrow `settings`, so they come before it moves in.
            error_banner: join_notices(stores.banner, logging.check_data_dir(&settings.data_dir)),
            settings_form: initial_settings_form(&settings, today, &logging),
            update_schedule: UpdateSchedule::new(&settings, now_stamp),
            connect: ConnectForm::new(&settings.account_id),
            hosts: Hosts::Harvest,
            settings,
            settings_seen: stores.settings_seen,
            settings_writes: stores.settings_writes,
            client: None,
            credentials,
            harvest_user_id: None,
            account_requests: Box::default(),
            harvest_user_is_admin: false,
            assignments: Vec::new(),
            assignments_load: AssignmentsLoad::Waiting,
            favorites: stores.favorites,
            current_date: today,
            entries: Vec::new(),
            day_loaded: None,
            entry_form: None,
            booking: BookingState::new(now_stamp),
            pending_delete: None,
            work_day_store: stores.work_day_store,
            year_balance: None,
            holiday_stats: None,
            month_summaries: None,
            loading: false,
            token_notice: None,
            old_token_notice: None,
            impersonating: None,
            entries_gen: 0,
            running_since: None,
            assignments_gen: 0,
            vacation_gen: 0,
            billable_gen: 0,
            stats_gen: 0,
            project_tracking_gen: 0,
            managed_budgets_gen: 0,
            follow_up_gen: 0,
            carryover_jobs: carryover::CarryoverJobs::default(),
            template_form: TemplateFormState::default(),
            work_day_edit: WorkDayEditState::default(),
            midnight: MidnightState::after_startup(today, stores.split_days),
            vacation: VacationPageState::new(today.year()),
            date_picker: DatePickerState::new(today),
            billable: BillablePageState::new(today.year()),
            bookings: Box::default(),
            project_tracking: stores.project_tracking,
            team_settings: stores.team_settings,
            pensum: stores.pensum,
            team: TeamPageState::new(),
            window_id: None,
            leaving: Box::default(),
            update_state: UpdateState::Idle,
            unsubmitted_weeks: Vec::new(),
            unsubmitted_checked_at: None,
            unsubmitted_dismissed: false,
            window: WindowState::at_start(),
            setup: SetupState::new(pointer, company_folder()),
            overtime_year: today.year(),
            overtime_adjustments: stores.overtime_adjustments,
            overtime_adj_form: None,
            templates: stores.templates,
            template_overflow: iced::widget::combo_box::State::default(),
            cached_project_options: Vec::new(),
            cached_expected_hours: 0.0,
            #[cfg(not(target_os = "macos"))]
            tray_phase: std::sync::Arc::new(std::sync::Mutex::new(None)),
            #[cfg(not(target_os = "macos"))]
            tray_update_notify: std::sync::Arc::new(tokio::sync::Notify::new()),
        };

        state.begin(start, loaded_token);
        let task = state.open_window_and_start_load();

        #[cfg(debug_assertions)]
        tracing::info!(elapsed = ?t0.elapsed(), "startup: EasyHarvest::new done");

        (state, task)
    }

    /// Open the first window and queue the startup loads of the first page.
    fn open_window_and_start_load(&mut self) -> Task<Message> {
        self.refresh_template_overflow();
        // Open the initial window.  With `iced::daemon` windows must be opened
        // manually; the daemon does not create one automatically.
        self.recompute_expected_hours();
        let (win_id, open_task) = window::open(window_settings());
        self.window_id = Some(win_id);

        let update_task = self.check_for_update();
        if self.page == Page::Day {
            self.loading = true;
            let user_task = self.load_profile();
            Task::batch([
                user_task,
                open_task.map(|id| Message::WindowIdReceived(Some(id))),
                update_task,
            ])
        } else {
            let resume = if self.is_setup_open() {
                self.resume_setup()
            } else {
                Task::none()
            };
            Task::batch([
                open_task.map(|id| Message::WindowIdReceived(Some(id))),
                update_task,
                resume,
            ])
        }
    }

    /// Replaces the templates (load, data-folder change, disconnect) and
    /// rebuilds the overflow list.
    pub(crate) fn set_templates(&mut self, templates: Tracked<Templates>) {
        self.templates = templates;
        self.refresh_template_overflow();
    }

    /// Rebuilds the "More" list from `templates`; call after every change.
    pub(crate) fn refresh_template_overflow(&mut self) {
        self.template_overflow =
            iced::widget::combo_box::State::new(self.templates.overflow_choices());
    }

    /// The `TeamMember` currently being viewed via impersonation, if any.
    /// `None` both when not impersonating and when `self.impersonating`
    /// points at an id no longer present in the roster (defensive; the
    /// Team tab only ever dispatches `ImpersonationStart` with a live id).
    pub(crate) fn impersonated_member(
        &self,
    ) -> Option<&easy_harvest_core::state::team::TeamMember> {
        self.impersonating
            .and_then(|id| self.team_settings.member(id))
    }

    /// Whose Harvest data a user-scoped fetch targets: the impersonated
    /// member when impersonating, otherwise the signed-in user. Used by
    /// `load_entries_task` and `load_vacation_task` in `tasks.rs` (Stats
    /// resolves this independently via `impersonated_member()`, since it
    /// needs the whole `TeamMember`, not just the id). Lives here (next to
    /// `impersonated_member`) and is unit-tested directly — its call sites
    /// sit behind a `client.is_none()` early return that no unit test can
    /// get past.
    fn effective_user_id(&self) -> Option<i64> {
        self.impersonating.or(self.harvest_user_id)
    }

    /// Construct a minimal `EasyHarvest` for unit tests.
    ///
    /// All I/O-backed sub-states are loaded from `data_dir`; they return
    /// empty defaults when no files exist, which is correct for a blank temp
    /// directory.  The Harvest client is `None` so any tasks that require a
    /// live connection return `Task::none()` immediately.
    #[cfg(test)]
    pub(super) fn test_instance(data_dir: &std::path::Path) -> Self {
        let today = Date::new(2025, 1, 15).unwrap();
        let settings = Settings {
            data_dir: data_dir.to_path_buf(),
            midnight_split_since: Date::new(2025, 1, 1),
            ..Default::default()
        };
        let work_day_store = WorkDayStore::load(data_dir, today.year(), today.month()).0;
        let overtime_adjustments = easy_harvest_store::overtime_adjustments::load(data_dir).0;
        let team_settings = easy_harvest_store::team::load(data_dir).0;
        // 2025-01-15 12:00:00 UTC.
        let now_stamp = Timestamp::from_unix_seconds(1_736_942_400).unwrap();
        let clock = Clock::Fixed(now_stamp);
        let zone = clock.zone();
        let program = Installation::at(data_dir.join("program").join("easy_harvest"));
        let update_schedule = UpdateSchedule::of(Some(program), &settings, now_stamp);
        let mut state = Self {
            page: Page::Day,
            now: zone.local(now_stamp),
            clock,
            now_stamp,
            zone,
            settings_seen: easy_harvest_store::settings::seen(&settings),
            pensum: PensumState::load(&settings, true),
            settings,
            settings_writes: SettingsWrites::Allowed,
            client: None,
            credentials: Box::new(easy_harvest_store::token::fake::MemoryStore::default()),
            harvest_user_id: None,
            account_requests: Box::default(),
            harvest_user_is_admin: false,
            assignments: Vec::new(),
            assignments_load: AssignmentsLoad::Waiting,
            favorites: Tracked::default(),
            current_date: today,
            entries: Vec::new(),
            day_loaded: None,
            entry_form: None,
            booking: BookingState::new(now_stamp),
            pending_delete: None,
            work_day_store,
            year_balance: None,
            holiday_stats: None,
            month_summaries: None,
            loading: false,
            error_banner: None,
            token_notice: None,
            old_token_notice: None,
            impersonating: None,
            entries_gen: 0,
            running_since: None,
            assignments_gen: 0,
            vacation_gen: 0,
            billable_gen: 0,
            stats_gen: 0,
            project_tracking_gen: 0,
            managed_budgets_gen: 0,
            follow_up_gen: 0,
            carryover_jobs: carryover::CarryoverJobs::default(),
            settings_form: SettingsFormState::new(today.year()),
            connect: ConnectForm::default(),
            hosts: Hosts::Stub(harvest_stub::NOBODY.to_owned()),
            template_form: TemplateFormState::default(),
            work_day_edit: WorkDayEditState::default(),
            midnight: MidnightState::new(today),
            vacation: VacationPageState::new(today.year()),
            billable: BillablePageState::new(today.year()),
            bookings: Box::default(),
            project_tracking: ProjectTrackingPageState::new(data_dir, today.year(), today).0,
            team_settings,
            team: TeamPageState::new(),
            date_picker: DatePickerState::new(today),
            window_id: None,
            window: WindowState {
                tray_available: false,
                visible: false,
                can_come_to_front: true,
            },
            leaving: Box::default(),
            update_state: UpdateState::Idle,
            update_schedule,
            unsubmitted_weeks: Vec::new(),
            unsubmitted_checked_at: None,
            unsubmitted_dismissed: false,
            setup: SetupState::new(data_dir.join("config").join("bootstrap.json"), None),
            overtime_year: today.year(),
            overtime_adjustments,
            overtime_adj_form: None,
            templates: Tracked::default(),
            template_overflow: iced::widget::combo_box::State::default(),
            cached_project_options: Vec::new(),
            cached_expected_hours: 0.0,
            #[cfg(not(target_os = "macos"))]
            tray_phase: std::sync::Arc::new(std::sync::Mutex::new(Some(WorkPhase::default()))),
            #[cfg(not(target_os = "macos"))]
            tray_update_notify: std::sync::Arc::new(tokio::sync::Notify::new()),
        };
        state.recompute_expected_hours();
        state
    }
}
