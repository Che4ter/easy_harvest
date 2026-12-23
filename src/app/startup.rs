//! What happens before the first frame: reading the stores, the banner of their problems, the
//! token and the first contents of the settings form.

use std::path::Path;

use super::profile::field_text;
use super::setup::{self, FolderState, SetupStart};
use super::{
    BootstrapConfig, Favorites, OvertimeAdjustmentStore, PensumState, ProjectTrackingPageState,
    SettingsFormState, SettingsWrites, Templates, WorkDayStore, midnight,
};
use crate::logging::Logging;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::state::work_day::WorkDay;
use easy_harvest_core::time::{Date, Timestamp, Zone};
use easy_harvest_platform::autostart;
use easy_harvest_store::io::{LoadProblem, problem_banner};
use easy_harvest_store::settings::SettingsFile;
use easy_harvest_store::token::{self, CredentialStore, TokenLoad, TokenStoreError};
use easy_harvest_store::{Seen, Tracked};

/// The stores read from the data directory at start-up, with one banner
/// for every problem found.
pub(super) struct StartupStores {
    pub(super) settings: Settings,
    pub(super) settings_seen: Seen,
    pub(super) settings_writes: SettingsWrites,
    pub(super) work_day_store: WorkDayStore,
    pub(super) favorites: Tracked<Favorites>,
    pub(super) templates: Tracked<Templates>,
    pub(super) project_tracking: ProjectTrackingPageState,
    pub(super) overtime_adjustments: Tracked<OvertimeAdjustmentStore>,
    pub(super) team_settings: Tracked<TeamSettings>,
    pub(super) pensum: PensumState,
    /// The days the midnight split wrote.
    pub(super) split_days: Vec<WorkDay>,
    pub(super) banner: Option<String>,
}

impl StartupStores {
    /// Empty stores for a folder without whole settings. It may be that of another computer whose
    /// files are on their way, so nothing in it is read or written here.
    fn before_setup(data_dir: &Path, today: Date, autostart_enabled: bool) -> Self {
        let mut settings = Settings::new(data_dir.to_path_buf());
        settings.autostart = autostart_enabled;
        let settings_seen = easy_harvest_store::settings::seen(&settings);
        settings.mark_split_since(today);
        Self {
            settings,
            settings_seen,
            settings_writes: SettingsWrites::Allowed,
            work_day_store: WorkDayStore::empty(today.year(), today.month()),
            favorites: Tracked::default(),
            templates: Tracked::default(),
            project_tracking: ProjectTrackingPageState {
                year: today.year(),
                ..Default::default()
            },
            overtime_adjustments: Tracked::default(),
            team_settings: Tracked::default(),
            pensum: PensumState::before_setup(),
            split_days: Vec::new(),
            banner: None,
        }
    }
}

/// What the setup has to know of `data_dir`; `default` is the folder of somebody who chose none.
/// `is_chosen` is `None` when the pointer cannot be used, so they may have chosen another one.
pub(super) fn setup_start(data_dir: &Path, default: &Path, is_chosen: Option<bool>) -> SetupStart {
    let is_default = data_dir == default;
    let has_chosen = is_chosen == Some(true);
    let unfinished = setup::unfinished(data_dir, has_chosen);
    SetupStart {
        is_first_start: is_default && is_chosen.is_some() && unfinished == Some(FolderState::Empty),
        suggested: if has_chosen || unfinished.is_none() {
            data_dir.to_path_buf()
        } else {
            easy_harvest_store::bootstrap::suggested_data_dir()
        },
        is_chosen: has_chosen,
        unfinished,
    }
}

/// What a start reads: the stores of a data folder that is set up, else empty ones and what the
/// setup has to know. `is_chosen` is whether the pointer to the folder exists.
pub(super) fn load_start(
    bootstrap: &BootstrapConfig,
    bootstrap_problem: Option<LoadProblem>,
    at: (Timestamp, &Zone),
    autostart_enabled: bool,
    is_chosen: bool,
) -> (StartupStores, SetupStart) {
    let data_dir = &bootstrap.data_dir;
    let default = easy_harvest_store::bootstrap::default_data_dir();
    let is_known = bootstrap_problem.is_none();
    let start = setup_start(data_dir, &default, is_known.then_some(is_chosen));
    let stores = if start.unfinished.is_none() {
        load_startup_stores(bootstrap, bootstrap_problem, at, autostart_enabled)
    } else {
        let today = at.1.local(at.0).date();
        let problems: Vec<_> = bootstrap_problem.into_iter().collect();
        StartupStores {
            banner: problem_banner(&problems),
            ..StartupStores::before_setup(data_dir, today, autostart_enabled)
        }
    };
    (stores, start)
}

/// Add `banner` to the error banner on a new line, keeping what is there.
pub(crate) fn append_banner(slot: &mut Option<String>, banner: String) {
    *slot = Some(match slot.take() {
        Some(earlier) => format!("{earlier}\n{banner}"),
        None => banner,
    });
}

/// [`append_banner`], unless the banner has this line already.
pub(crate) fn append_banner_once(slot: &mut Option<String>, line: &str) {
    let is_shown = slot
        .as_deref()
        .is_some_and(|b| b.lines().any(|l| l == line));
    if !is_shown {
        append_banner(slot, line.to_owned());
    }
}

/// Removes the lines of the error banner that `is_over` names; the others stay.
pub(crate) fn remove_banner_lines(slot: &mut Option<String>, is_over: impl Fn(&str) -> bool) {
    if let Some(banner) = slot.take() {
        let left: Vec<_> = banner.lines().filter(|line| !is_over(line)).collect();
        *slot = (!left.is_empty()).then(|| left.join("\n"));
    }
}

/// Puts `line` in the place of the line that `is_old` names, or at the end without one.
pub(crate) fn replace_banner_line(
    slot: &mut Option<String>,
    is_old: impl Fn(&str) -> bool,
    line: &str,
) {
    let lines = slot.iter().flat_map(|banner| banner.lines());
    let replaced: Vec<_> = lines.map(|l| if is_old(l) { line } else { l }).collect();
    if replaced.contains(&line) {
        *slot = Some(replaced.join("\n"));
    } else {
        append_banner(slot, line.to_owned());
    }
}

/// Append what is said about the `problems` of loads to the error banner, if any.
pub(crate) fn append_problem_banner(
    slot: &mut Option<String>,
    problems: impl IntoIterator<Item = LoadProblem>,
) {
    let problems: Vec<_> = problems.into_iter().collect();
    if let Some(banner) = problem_banner(&problems) {
        append_banner(slot, banner);
    }
}

/// Load every start-up store below the bootstrap's data directory, record
/// today as the first day of splitting, then run the midnight split on the
/// loaded work days at `now` in `zone`. The first day of splitting is saved
/// only when `settings.json` was read; a missing file gets it with the
/// setup's save, and an unreadable or corrupt file is never written here.
/// `bootstrap_problem` is the problem of the bootstrap load, which happens
/// before this (it reads the OS config directory, not the data directory).
/// `autostart_enabled` is the OS autostart state the settings page shows.
pub(super) fn load_startup_stores(
    bootstrap: &BootstrapConfig,
    bootstrap_problem: Option<LoadProblem>,
    (now, zone): (Timestamp, &Zone),
    autostart_enabled: bool,
) -> StartupStores {
    let today = zone.local(now).date();
    let mut problems = Vec::new();
    let mut notices = None;
    problems.extend(bootstrap_problem);
    let (mut settings, file) = easy_harvest_store::settings::load_checked(&bootstrap.data_dir);
    settings.autostart = autostart_enabled;
    let found = matches!(file, SettingsFile::Found);
    let settings_writes = SettingsWrites::after(&file);
    let mut settings_seen = easy_harvest_store::settings::seen(&settings);
    match file {
        SettingsFile::Found | SettingsFile::Missing => {}
        SettingsFile::Corrupt(corrupt) => problems.push(corrupt.into()),
        SettingsFile::Unreadable(e) => {
            append_banner(&mut notices, format!("Failed to read settings: {e}"));
        }
    }
    if settings.mark_split_since(today)
        && found
        && let Err(e) =
            easy_harvest_store::settings::save_changes(&mut settings, &mut settings_seen)
    {
        append_banner(&mut notices, format!("Failed to save settings: {e}"));
    }
    let (mut work_day_store, problem) =
        WorkDayStore::load(&settings.data_dir, today.year(), today.month());
    // The split below reads the month again and reports it when it cannot.
    let mut corrupt_months: Vec<_> = problem
        .and_then(LoadProblem::into_corrupt)
        .into_iter()
        .collect();
    let (favorites, problem) = easy_harvest_store::favorites::load(&settings.data_dir);
    problems.extend(problem);
    let (templates, problem) = easy_harvest_store::templates::load(&settings.data_dir);
    problems.extend(problem);
    let (project_tracking, problem) =
        ProjectTrackingPageState::new(&settings.data_dir, today.year(), today);
    problems.extend(problem);
    let (overtime_adjustments, problem) =
        easy_harvest_store::overtime_adjustments::load(&settings.data_dir);
    problems.extend(problem);
    let (team_settings, problem) = easy_harvest_store::team::load(&settings.data_dir);
    problems.extend(problem);
    let pensum = PensumState::load(&settings, found);
    let (split, split_days) = midnight::split_at_startup(
        &settings,
        &mut work_day_store,
        now,
        zone,
        &mut corrupt_months,
    );
    problems.extend(corrupt_months.into_iter().map(LoadProblem::Corrupt));
    let mut banner = problem_banner(&problems);
    for notice in [notices, split].into_iter().flatten() {
        append_banner(&mut banner, notice);
    }
    easy_harvest_store::leftovers::remove_stale_temp_files(&settings.data_dir, now);
    easy_harvest_store::leftovers::remove_company_users(&settings.data_dir);
    #[cfg(unix)]
    easy_harvest_store::rights::restrict_data_dir(
        &settings.data_dir,
        &easy_harvest_store::bootstrap::default_data_dir(),
    );
    StartupStores {
        settings,
        settings_seen,
        settings_writes,
        work_day_store,
        favorites,
        templates,
        project_tracking,
        overtime_adjustments,
        team_settings,
        pensum,
        split_days,
        banner,
    }
}

/// The OS credential store and the token loaded from it. Migrates a legacy
/// plaintext token file; the load is applied by `apply_token_load` (with no
/// token the Settings page opens).
pub(super) fn load_credentials(
    data_dir: &Path,
    start: &SetupStart,
) -> (Box<dyn CredentialStore>, TokenLoad) {
    let credentials: Box<dyn CredentialStore> = Box::new(token::OsKeyring);
    let loaded = load_token(&*credentials, data_dir, start);
    (credentials, loaded)
}

/// The token of `store`; before the setup is finished nothing is moved out of the data folder. At
/// the first start nobody has connected yet, so a store that cannot be
/// read (Linux without a keyring) is only noted in the log; connecting reports it.
pub(super) fn load_token(
    store: &dyn CredentialStore,
    data_dir: &Path,
    start: &SetupStart,
) -> TokenLoad {
    let mut loaded = if start.unfinished.is_none() {
        token::load(store, data_dir)
    } else {
        token::load_stored(store)
    };
    if start.is_first_start {
        let problems = &mut loaded.problems;
        problems.retain(|problem| {
            let is_expected = matches!(problem, TokenStoreError::NotLoaded(_));
            if is_expected {
                tracing::info!(error = %problem, "no token at the first start");
            }
            !is_expected
        });
    }
    loaded
}

/// Starts the log, and then what puts its failures there.
pub(super) fn start_log(data_dir: &Path, no_guard: Option<&str>, zone: &Zone) -> Logging {
    let logging = Logging::start(data_dir);
    log_degraded_start(no_guard, zone);
    #[cfg(unix)]
    restrict_app_folders();
    refresh_desktop_entries();
    logging
}

/// Takes the rights of other users from the folders of the log, the lock and the pointer to the data
/// folder. The data folder comes later, once it is known to be set up.
#[cfg(unix)]
fn restrict_app_folders() {
    let logs = crate::logging::log_dir();
    let lock = logs.as_deref().and_then(Path::parent);
    let pointer = BootstrapConfig::config_path();
    for dir in [logs.as_deref(), lock, pointer.parent()]
        .into_iter()
        .flatten()
    {
        easy_harvest_store::rights::restrict_app_dir(dir);
    }
}

/// Notes in the log what is not as it should be since before the log started.
pub(super) fn log_degraded_start(no_guard: Option<&str>, zone: &Zone) {
    if let Some(reason) = no_guard {
        tracing::warn!(error = reason, "no guard against a second running copy");
    }
    log_unknown_zone(zone);
}

/// Notes a system without a known time zone in the log.
pub(super) fn log_unknown_zone(zone: &Zone) {
    if zone.is_unknown() {
        tracing::warn!("the time zone of the system is not known; times are in UTC");
    }
}

/// Installs the icon that launchers show (Linux) and registers the autostart entry again with the
/// path of this program, in case it was renamed or moved (Windows).
fn refresh_desktop_entries() {
    autostart::install_icon();
    #[cfg(target_os = "windows")]
    if autostart::is_enabled()
        && let Err(e) = autostart::enable()
    {
        tracing::warn!(error = %e, "could not refresh the autostart entry");
    }
}

/// The start-up banner: the corrupt-file report and the logging notice, if any.
pub(super) fn join_notices(banner: Option<String>, logging_notice: Option<&str>) -> Option<String> {
    match (banner, logging_notice) {
        (Some(banner), Some(notice)) => Some(format!("{banner} {notice}")),
        (Some(text), None) => Some(text),
        (None, notice) => notice.map(str::to_owned),
    }
}

/// Settings-page inputs prefilled from the loaded settings.
pub(super) fn initial_settings_form(
    settings: &Settings,
    today: Date,
    logging: &Logging,
) -> SettingsFormState {
    let init_data_dir = settings.data_dir.display().to_string();
    let init_weekly = field_text(settings.total_weekly_hours);
    let init_holidays = settings.total_holiday_days_per_year.to_string();
    let init_first_work_day = settings
        .first_work_day
        .map_or_default(easy_harvest_core::time::Date::swiss);
    let init_web_address = settings.harvest_web_address.clone().unwrap_or_default();
    SettingsFormState {
        weekly_hours_input: init_weekly,
        holidays_input: init_holidays,
        first_work_day_input: init_first_work_day,
        holiday_view_year: today.year(),
        data_dir_input: init_data_dir,
        web_address_input: init_web_address,
        log_problem: logging.problem(),
        ..SettingsFormState::new(today.year())
    }
}
