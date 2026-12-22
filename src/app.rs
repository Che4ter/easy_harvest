use iced::widget::{Space, button, container, row, text};
use iced::{self, Color, Element, Subscription, Task, Theme, font, keyboard, window};

use crate::ui::{
    ACCENT, BACKGROUND, DANGER, SUCCESS, TEXT_PRIMARY, billable_view, day_view,
    project_tracking_view, settings_view, stats_view, team_view, vacation_view,
};
use easy_harvest_core::models::{CreateTimeEntry, ProjectAssignment, TimeEntry, UpdateTimeEntry};
use easy_harvest_core::state::cache::ProjectCache;
use easy_harvest_core::state::favorites::{Favorites, ProjectOption};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::settings::{Settings, UpdateChannel};
use easy_harvest_core::state::templates::{TemplateChoice, Templates};
#[cfg(not(target_os = "macos"))]
use easy_harvest_core::state::work_day::WorkPhase;
use easy_harvest_core::stats::{HolidayStats, YearBalance};
use easy_harvest_core::time::{Date, LocalDateTime, Timestamp, Zone};
use easy_harvest_harvest::client::HarvestClient;
use easy_harvest_platform::autostart;
use easy_harvest_store::bootstrap::BootstrapConfig;
use easy_harvest_store::persistence::WorkDayStore;
use easy_harvest_store::settings::SettingsFile;
use easy_harvest_update::installer::{InstallError, UpdateAssets};
use easy_harvest_update::release::Channel;

/// Log an error and return the text to show the user.
///
/// Logs with `%e` only: `Display` already holds the cause, so the source chain
/// would write it twice. A `StoreError` adds the file it was working on as the
/// `path` field, which `Display` leaves out. Never pass a value that holds a
/// secret or a response body.
pub(crate) fn report(e: &(dyn std::error::Error + 'static)) -> String {
    let path = e
        .downcast_ref::<easy_harvest_store::StoreError>()
        .and_then(easy_harvest_store::StoreError::path);
    if let Some(path) = path {
        tracing::error!(error = %e, path = %path.display(), "operation failed");
    } else {
        tracing::error!(error = %e, "operation failed");
    }
    e.to_string()
}

mod assignments;
mod billable;
mod booked_hours;
mod budget_form;
mod clock;
mod entries;
mod entry_save;
#[cfg(test)]
mod harvest_stub;
mod midnight;
mod project_tracking;
mod running_timer;
mod settings;
mod settings_save;
mod stats;
mod subscription;

pub use clock::{Clock, system_now};
mod tasks;
mod team;
mod unsubmitted_warning;
mod update;
mod update_check;
mod vacation;
mod vacation_booking;
mod view;
mod work_day;
mod work_day_edit;
mod work_day_save;

pub use billable::{BillableMsg, BillablePageState, BillableSummary};
pub use booked_hours::BookingState;
pub(crate) use entries::template_choice_message;
pub use entries::{EntryForm, EntryMsg};
pub use entry_save::{CreatedEntry, SaveError, SaveRequest};
pub use midnight::MidnightState;
pub use project_tracking::{
    BudgetForm, BudgetSummary, DragState, ProjectTrackingMsg, ProjectTrackingPageState, SplitState,
};
pub(crate) use project_tracking::{budget_preview, managed_card_title, visible_and_hidden_cards};
pub use running_timer::RunningSince;
pub use settings::SettingsMsg;
pub use settings::{
    SavedNotices, SettingsFormState, TemplateFormState, ValidatedCarryover, ValidatedProfile,
};
pub use settings_save::SettingsWrites;
pub use stats::{OvertimeAdjustmentForm, StatsMsg};
pub use team::{TeamMemberForm, TeamMemberStats, TeamMsg, TeamPageState};
pub use unsubmitted_warning::{UnsubmittedMsg, WEB_ADDRESS_INPUT_ID};
pub use update::{DatePickerState, NavMsg};
pub use vacation::{VacationForm, VacationMsg, VacationPageState, VacationSummary};
pub use vacation_booking::VacationBookingError;
pub use work_day::WorkDayMsg;
pub use work_day_edit::WorkDayEditState;

#[cfg(test)]
mod tests;

// ── Page ─────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Settings,
    Day,
    Stats,
    Vacation,
    Billable,
    ProjectTracking,
    Team,
}

// ── Update state ─────────────────────────────────────────────────────────────

#[derive(Debug)]
pub enum UpdateState {
    /// No known-newer version (either not checked yet, or check found none).
    Idle,
    /// A newer version is available. `assets` is `None` on platforms without
    /// a self-update binary (macOS) — banner shows the manual link only.
    Available {
        tag: String,
        assets: Option<UpdateAssets>,
    },
    Downloading {
        assets: UpdateAssets,
    },
    Installing {
        assets: UpdateAssets,
    },
    /// Download, verification, or install failed before the binary was
    /// replaced. The "Update now" button stays live to retry.
    Failed {
        reason: String,
        assets: UpdateAssets,
    },
    /// The binary was replaced successfully, but relaunching the new
    /// process failed. No retry — the download is already done and the
    /// binary is already updated; the user just needs to start it by hand.
    InstalledNeedsManualRestart(String),
}

// ── Sub-state structs ────────────────────────────────────────────────────────
// Moved to their domain modules:
//   EntryForm          → entries.rs
//   VacationForm etc.  → vacation.rs
//   BillablePageState  → billable.rs
//   SettingsFormState   → settings.rs
//   WorkDayEditState   → work_day_edit.rs
//   DatePickerState    → update.rs

// ── Message ───────────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub enum Message {
    // Font loading
    FontLoaded(Result<(), font::Error>),

    // Navigation / Date picker
    Nav(NavMsg),

    // Tray
    TrayToggle,
    TrayReady,
    TrayUnavailable,
    TrayMenuRefreshed,
    QuitApp,

    // Entries / Timer
    Entry(Box<EntryMsg>),

    // Work day
    WorkDay(WorkDayMsg),

    // Settings
    Settings(SettingsMsg),

    // Stats
    Stats(StatsMsg),

    // Vacation
    Vacation(VacationMsg),

    // Billable
    Billable(BillableMsg),

    // Project Tracking
    ProjectTracking(ProjectTrackingMsg),

    // Team
    Team(TeamMsg),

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
    CurrentUserLoaded(Result<CurrentUserInfo, String>),

    // Update check — Some((tag, assets)); assets is None on platforms
    // without a self-update binary (macOS).
    UpdateCheckResult(Channel, Option<(String, Option<UpdateAssets>)>),
    TestVersionsToggled(bool),
    // Open the GitHub releases page in the default browser
    OpenReleases,
    // User clicked "Update now" (valid from Available or Failed states)
    StartUpdate,
    // Download + checksum fetch finished: Ok((bytes, expected_checksum_hex))
    UpdateDownloaded(Result<Vec<u8>, String>),
    // Binary replace + relaunch finished: Ok(()) means the new process was
    // spawned and this process should now quit.
    UpdateInstalled(Result<(), InstallError>),

    // Focus
    TabPressed {
        shift: bool,
    },
}

/// Result of resolving `/v2/users/me` — just the fields the app acts on.
#[derive(Debug, Clone)]
pub struct CurrentUserInfo {
    pub id: i64,
    pub is_admin: bool,
}

// ── App state ─────────────────────────────────────────────────────────────────

/// Whether the main window is shown and whether a tray icon can bring it back.
#[derive(Debug, Clone, Copy)]
pub struct WindowState {
    /// The tray icon exists, so closing the window hides it instead of quitting.
    pub tray_available: bool,
    /// The window is on screen; the clock tick runs faster while it is.
    pub visible: bool,
}

pub struct EasyHarvest {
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
    /// Whether settings saves may write `settings.json` (not after an unreadable startup load).
    pub settings_writes: SettingsWrites,
    pub client: Option<HarvestClient>,
    /// Where the Harvest API token is persisted (the OS credential store).
    pub credentials: Box<dyn easy_harvest_store::token::CredentialStore>,
    /// Harvest user-id of the authenticated account.
    /// Used to filter `/time_entries` requests so that managers only see their
    /// own entries and not those of every member on their projects.
    pub harvest_user_id: Option<i64>,
    /// Whether the authenticated account has Harvest Administrator access.
    /// Resolved from `/v2/users/me` on each connect; not persisted, since it
    /// depends on the live token rather than a saved preference.
    pub harvest_user_is_admin: bool,
    pub assignments: Vec<ProjectAssignment>,
    pub favorites: Favorites,
    pub current_date: Date,
    pub entries: Vec<TimeEntry>,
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
    /// Bumped whenever the personal carryover-sync chain is restarted from
    /// scratch (`CarryoverReset`/`SaveProfile` with a changed first work
    /// day). A stale `CarryoverSyncLoaded` from an earlier, superseded chain
    /// carries the gen it was launched with and is discarded on mismatch —
    /// otherwise it can silently reinsert a value the newer chain already
    /// purged, and the chain never revisits that year again.
    pub carryover_sync_gen: u64,

    // Sub-states
    pub settings_form: SettingsFormState,
    pub template_form: TemplateFormState,
    pub work_day_edit: WorkDayEditState,
    /// Last-seen date and whether a midnight split is pending.
    pub midnight: MidnightState,
    pub vacation: VacationPageState,
    pub billable: BillablePageState,
    pub project_tracking: ProjectTrackingPageState,
    pub team_settings: easy_harvest_core::state::team::TeamSettings,
    pub team: TeamPageState,
    pub date_picker: DatePickerState,

    pub window_id: Option<window::Id>,
    pub window: WindowState,
    pub update_state: UpdateState,

    /// Past weeks with unsubmitted time, oldest first (last successful check).
    pub unsubmitted_weeks: Vec<easy_harvest_core::unsubmitted::UnsubmittedWeek>,
    /// When the last check was started — throttles window-reopen checks.
    pub unsubmitted_checked_at: Option<std::time::Instant>,
    /// ✕ pressed this session; deliberately not persisted.
    pub unsubmitted_dismissed: bool,

    /// 0 = data-folder step, 1 = credentials step (first-run wizard only).
    pub wizard_step: u8,

    // Templates
    pub templates: Templates,
    /// Searchable "More" list for templates past the visible chips.  Rebuilt
    /// by `refresh_template_overflow` whenever `templates` changes.
    pub template_overflow: iced::widget::combo_box::State<TemplateChoice>,

    // Overtime tab
    pub overtime_year: i32,
    pub overtime_adjustments: OvertimeAdjustmentStore,
    pub overtime_adj_form: Option<OvertimeAdjustmentForm>,

    // Cached computations
    pub cached_project_options: Vec<ProjectOption>,
    pub cached_expected_hours: f64,

    // Tray phase — shared with the tray thread so the context menu is phase-aware
    #[cfg(not(target_os = "macos"))]
    pub tray_phase: std::sync::Arc<std::sync::Mutex<WorkPhase>>,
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

fn window_settings() -> window::Settings {
    window::Settings {
        size: iced::Size::new(520.0, 720.0),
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

/// Run the application until its last window closes.
///
/// # Errors
///
/// - Returns the [`iced::Error`] if the runtime or the window system cannot be started.
pub fn run() -> iced::Result {
    // Use `daemon` instead of `application` so the process (and tray icon)
    // stays alive when the window is closed.  The initial window is opened
    // manually inside `EasyHarvest::new`.
    iced::daemon(EasyHarvest::new, EasyHarvest::update, EasyHarvest::view)
        .title(window_title)
        .theme(window_theme)
        .font(include_bytes!("../assets/fonts/Inter-Regular.ttf").as_slice())
        .font(include_bytes!("../assets/fonts/Inter-Medium.ttf").as_slice())
        .subscription(EasyHarvest::subscription)
        .run()
}

/// Re-registers the autostart entry with the current executable path, so the registry key stays
/// correct if the binary is ever renamed or moved.
/// A no-op on other platforms.
fn refresh_autostart_entry() {
    #[cfg(target_os = "windows")]
    if autostart::is_enabled()
        && let Err(e) = autostart::enable()
    {
        tracing::warn!(error = %e, "could not refresh the autostart entry");
    }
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

/// The stores read from the data directory at start-up, with the one banner
/// naming the backups of every corrupt file found.
struct StartupStores {
    settings: Settings,
    settings_writes: SettingsWrites,
    work_day_store: WorkDayStore,
    favorites: Favorites,
    templates: Templates,
    project_tracking: ProjectTrackingPageState,
    overtime_adjustments: OvertimeAdjustmentStore,
    team_settings: easy_harvest_core::state::team::TeamSettings,
    banner: Option<String>,
}

/// Add `banner` to the error banner on a new line, keeping what is there.
pub(crate) fn append_banner(slot: &mut Option<String>, banner: String) {
    *slot = Some(match slot.take() {
        Some(earlier) => format!("{earlier}\n{banner}"),
        None => banner,
    });
}

/// Append the corrupt-file report for `corrupt` to the error banner, if any.
pub(crate) fn append_corrupt_banner(
    slot: &mut Option<String>,
    corrupt: impl IntoIterator<Item = easy_harvest_store::io::CorruptFile>,
) {
    let corrupt: Vec<_> = corrupt.into_iter().collect();
    if let Some(banner) = easy_harvest_store::io::corrupt_banner(&corrupt) {
        append_banner(slot, banner);
    }
}

/// Load every start-up store below the bootstrap's data directory, record
/// today as the first day of splitting, then run the midnight split on the
/// loaded work days at `now` in `zone`. The first day of splitting is saved
/// only when `settings.json` was read; a missing file gets it with the
/// wizard's save, and an unreadable or corrupt file is never written here.
/// `bootstrap_corrupt` is the report of the bootstrap load, which happens
/// before this (it reads the OS config directory, not the data directory).
/// `autostart_enabled` is the OS autostart state the settings page shows.
fn load_startup_stores(
    bootstrap: &BootstrapConfig,
    bootstrap_corrupt: Option<easy_harvest_store::io::CorruptFile>,
    (now, zone): (Timestamp, &Zone),
    autostart_enabled: bool,
) -> StartupStores {
    let today = zone.local(now).date();
    let mut corrupt = Vec::new();
    corrupt.extend(bootstrap_corrupt);
    let (mut settings, file) = easy_harvest_store::settings::load_checked(&bootstrap.data_dir);
    settings.autostart = autostart_enabled;
    let found = matches!(file, SettingsFile::Found);
    let settings_writes = SettingsWrites::after(&file);
    let mut notices = None;
    match file {
        SettingsFile::Found | SettingsFile::Missing => {}
        SettingsFile::Corrupt(c) => corrupt.push(c),
        SettingsFile::Unreadable(e) => {
            append_banner(&mut notices, format!("Failed to read settings: {e}"));
        }
    }
    if settings.mark_split_since(today)
        && found
        && let Err(e) = easy_harvest_store::settings::save(&settings)
    {
        append_banner(&mut notices, format!("Failed to save settings: {e}"));
    }
    let (mut work_day_store, c) =
        WorkDayStore::load(&settings.data_dir, today.year(), today.month());
    corrupt.extend(c);
    let (favorites, c) = easy_harvest_store::favorites::load(&settings.data_dir);
    corrupt.extend(c);
    let (templates, c) = easy_harvest_store::templates::load(&settings.data_dir);
    corrupt.extend(c);
    let (project_tracking, c) =
        ProjectTrackingPageState::new(&settings.data_dir, today.year(), today);
    corrupt.extend(c);
    let (overtime_adjustments, c) =
        easy_harvest_store::overtime_adjustments::load(&settings.data_dir);
    corrupt.extend(c);
    let (team_settings, c) = easy_harvest_store::team::load(&settings.data_dir);
    corrupt.extend(c);
    let split = midnight::split_at_startup(&settings, &mut work_day_store, now, zone, &mut corrupt);
    let mut banner = easy_harvest_store::io::corrupt_banner(&corrupt);
    for notice in [notices, split].into_iter().flatten() {
        append_banner(&mut banner, notice);
    }
    StartupStores {
        settings,
        settings_writes,
        work_day_store,
        favorites,
        templates,
        project_tracking,
        overtime_adjustments,
        team_settings,
        banner,
    }
}

/// The OS credential store and the token loaded from it. Migrates a legacy
/// plaintext token file; the load is applied by `apply_token_load` (with no
/// token the Settings page opens).
fn load_credentials(
    data_dir: &std::path::Path,
) -> (
    Box<dyn easy_harvest_store::token::CredentialStore>,
    easy_harvest_store::token::TokenLoad,
) {
    let credentials: Box<dyn easy_harvest_store::token::CredentialStore> =
        Box::new(easy_harvest_store::token::OsKeyring);
    let loaded = easy_harvest_store::token::load(&*credentials, data_dir);
    (credentials, loaded)
}

/// The start-up banner: the corrupt-file report and the logging notice, if any.
fn join_notices(banner: Option<String>, logging_notice: Option<&str>) -> Option<String> {
    match (banner, logging_notice) {
        (Some(banner), Some(notice)) => Some(format!("{banner} {notice}")),
        (Some(text), None) => Some(text),
        (None, notice) => notice.map(str::to_owned),
    }
}

/// Settings-page inputs prefilled from the loaded settings.
fn initial_settings_form(settings: &Settings, today: Date) -> SettingsFormState {
    let init_data_dir = settings.data_dir.display().to_string();
    let init_weekly = settings.total_weekly_hours.to_string();
    let init_pct = format!("{:.1}", settings.work_percentage * 100.0);
    let init_holidays = settings.total_holiday_days_per_year.to_string();
    let init_first_work_day = settings
        .first_work_day
        .map_or_default(easy_harvest_core::time::Date::swiss);
    let init_web_address = settings.harvest_web_address.clone().unwrap_or_default();
    SettingsFormState {
        weekly_hours_input: init_weekly,
        percentage_input: init_pct,
        holidays_input: init_holidays,
        first_work_day_input: init_first_work_day,
        holiday_view_year: today.year(),
        data_dir_input: init_data_dir,
        web_address_input: init_web_address,
        ..SettingsFormState::new(today.year())
    }
}

impl EasyHarvest {
    /// Re-read the clock; called at the top of every `update`. Returns the date before a forward
    /// date change.
    pub(super) fn refresh_now(&mut self) -> Option<Date> {
        (self.now_stamp, self.zone, self.now) = self.clock.read();
        self.on_clock_read()
    }

    pub(crate) fn new() -> (Self, Task<Message>) {
        #[cfg(debug_assertions)]
        let t0 = std::time::Instant::now();
        let (bootstrap, boot_corrupt) = BootstrapConfig::load();
        let mut logging = crate::logging::Logging::start(&bootstrap.data_dir);
        // After logging starts, so a failed refresh reaches the log.
        refresh_autostart_entry();
        easy_harvest_update::installer::remove_replaced_version();
        let (now_stamp, zone, now) = Clock::System.read();
        let today = now.date();
        let at = (now_stamp, &zone);
        let StartupStores {
            settings,
            settings_writes,
            work_day_store,
            favorites,
            templates,
            project_tracking,
            overtime_adjustments,
            team_settings,
            banner: startup_banner,
        } = load_startup_stores(&bootstrap, boot_corrupt, at, autostart::is_enabled());
        #[cfg(debug_assertions)]
        tracing::info!(elapsed = ?t0.elapsed(), "startup: JSON loads done");

        let (credentials, loaded_token) = load_credentials(&settings.data_dir);
        #[cfg(debug_assertions)]
        tracing::info!(elapsed = ?t0.elapsed(), "startup: load_token (keyring) done");

        #[cfg(not(target_os = "macos"))]
        let initial_tray_phase = work_day_store.get_or_default(today).phase();

        let mut state = Self {
            page: Page::Settings,
            clock: Clock::System,
            now,
            now_stamp,
            zone,
            // Both borrow `settings`, so they come before it moves in.
            error_banner: join_notices(startup_banner, logging.check_data_dir(&settings.data_dir)),
            settings_form: initial_settings_form(&settings, today),
            settings,
            settings_writes,
            client: None,
            credentials,
            harvest_user_id: None,
            harvest_user_is_admin: false,
            assignments: Vec::new(),
            favorites,
            current_date: today,
            entries: Vec::new(),
            entry_form: None,
            booking: BookingState::new(now_stamp),
            pending_delete: None,
            work_day_store,
            year_balance: None,
            holiday_stats: None,
            month_summaries: None,
            loading: false,
            token_notice: None,
            impersonating: None,
            entries_gen: 0,
            running_since: None,
            assignments_gen: 0,
            vacation_gen: 0,
            billable_gen: 0,
            stats_gen: 0,
            project_tracking_gen: 0,
            managed_budgets_gen: 0,
            carryover_sync_gen: 0,
            template_form: TemplateFormState::default(),
            work_day_edit: WorkDayEditState::default(),
            midnight: MidnightState::new(today),
            vacation: VacationPageState::new(today.year()),
            date_picker: DatePickerState::new(today),
            billable: BillablePageState::new(today.year()),
            project_tracking,
            team_settings,
            team: TeamPageState::new(),
            window_id: None,
            update_state: UpdateState::Idle,
            unsubmitted_weeks: Vec::new(),
            unsubmitted_checked_at: None,
            unsubmitted_dismissed: false,
            // Optimistically assume the tray works on Linux/Windows; set to false
            // only if the tray subscription reports a spawn failure.
            window: WindowState {
                tray_available: cfg!(not(target_os = "macos")),
                visible: true,
            },
            // Skip the data-folder step if the user has already configured it.
            wizard_step: u8::from(BootstrapConfig::config_path().exists()),
            overtime_year: today.year(),
            overtime_adjustments,
            overtime_adj_form: None,
            templates,
            template_overflow: iced::widget::combo_box::State::default(),
            cached_project_options: Vec::new(),
            cached_expected_hours: 0.0,
            #[cfg(not(target_os = "macos"))]
            tray_phase: std::sync::Arc::new(std::sync::Mutex::new(initial_tray_phase)),
            #[cfg(not(target_os = "macos"))]
            tray_update_notify: std::sync::Arc::new(tokio::sync::Notify::new()),
        };

        state.apply_token_load(loaded_token);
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

        let update_task = EasyHarvest::check_for_update_task(Channel::from_setting(
            self.settings.update_channel == UpdateChannel::Test,
        ));
        if self.page == Page::Day {
            self.loading = true;
            Task::batch([
                self.load_current_user_task(),
                open_task.map(|id| Message::WindowIdReceived(Some(id))),
                update_task,
            ])
        } else {
            Task::batch([
                open_task.map(|id| Message::WindowIdReceived(Some(id))),
                update_task,
            ])
        }
    }

    /// Replaces the templates (load, data-folder change, disconnect) and
    /// rebuilds the overflow list.
    pub(crate) fn set_templates(&mut self, templates: Templates) {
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
    pub fn impersonated_member(&self) -> Option<&easy_harvest_core::state::team::TeamMember> {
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

    /// Apply the token loaded at startup: build the client, pick the first
    /// page and keep any storage problem as the token notice.
    fn apply_token_load(&mut self, loaded: easy_harvest_store::token::TokenLoad) {
        self.token_notice = loaded.notice();
        self.client = loaded
            .token
            .and_then(|t| HarvestClient::new(&t, &self.settings.account_id).ok());
        self.page = if self.client.is_some() && !self.settings.account_id.is_empty() {
            Page::Day
        } else {
            Page::Settings
        };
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
        let mut state = Self {
            page: Page::Day,
            now: zone.local(now_stamp),
            clock,
            now_stamp,
            zone,
            settings,
            settings_writes: SettingsWrites::Allowed,
            client: None,
            credentials: Box::new(easy_harvest_store::token::fake::MemoryStore::default()),
            harvest_user_id: None,
            harvest_user_is_admin: false,
            assignments: Vec::new(),
            favorites: Favorites::default(),
            current_date: today,
            entries: Vec::new(),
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
            impersonating: None,
            entries_gen: 0,
            running_since: None,
            assignments_gen: 0,
            vacation_gen: 0,
            billable_gen: 0,
            stats_gen: 0,
            project_tracking_gen: 0,
            managed_budgets_gen: 0,
            carryover_sync_gen: 0,
            settings_form: SettingsFormState::new(today.year()),
            template_form: TemplateFormState::default(),
            work_day_edit: WorkDayEditState::default(),
            midnight: MidnightState::new(today),
            vacation: VacationPageState::new(today.year()),
            billable: BillablePageState::new(today.year()),
            project_tracking: ProjectTrackingPageState::new(data_dir, today.year(), today).0,
            team_settings,
            team: TeamPageState::new(),
            date_picker: DatePickerState::new(today),
            window_id: None,
            window: WindowState {
                tray_available: false,
                visible: false,
            },
            update_state: UpdateState::Idle,
            unsubmitted_weeks: Vec::new(),
            unsubmitted_checked_at: None,
            unsubmitted_dismissed: false,
            wizard_step: 1,
            overtime_year: today.year(),
            overtime_adjustments,
            overtime_adj_form: None,
            templates: Templates::default(),
            template_overflow: iced::widget::combo_box::State::default(),
            cached_project_options: Vec::new(),
            cached_expected_hours: 0.0,
            #[cfg(not(target_os = "macos"))]
            tray_phase: std::sync::Arc::new(std::sync::Mutex::new(WorkPhase::default())),
            #[cfg(not(target_os = "macos"))]
            tray_update_notify: std::sync::Arc::new(tokio::sync::Notify::new()),
        };
        state.recompute_expected_hours();
        state
    }
}
