//! What happens before the first frame: reading the stores, the banner of their problems, the
//! token and the first contents of the settings form.

use crate::app::Notices;
use crate::app::Topic;
use crate::app::pensum::{Beside, BesideProblem, Changer};
use std::path::Path;

use super::profile::field_text;
use super::schema::{FolderProblem, begin_folder};
use super::setup::{self, FolderState, SetupStart};
use super::stores::problems_beside;
use super::{
    BootstrapConfig, Favorites, OvertimeAdjustmentStore, PensumState, ProjectTrackingPageState,
    SettingsFormState, SettingsWrites, Templates, WorkDayStore, midnight,
};
use crate::app::MidnightState;
use crate::logging::Logging;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::{Date, Timestamp, Zone};
use easy_harvest_platform::autostart;
use easy_harvest_store::io::LoadProblem;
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
    /// What the midnight split read and wrote.
    pub(super) midnight: MidnightState,
    pub(super) notices: Notices,
}

impl StartupStores {
    /// Empty stores for a folder without whole settings. It may be that of another computer whose
    /// files are on their way, so nothing in it is read or written here.
    pub(super) fn before_setup(data_dir: &Path, today: Date, autostart_enabled: bool) -> Self {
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
            midnight: MidnightState::new(today),
            notices: Notices::default(),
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
        problem: None,
    }
}

/// What a start reads: the stores of a data folder that is set up, else empty ones and what the
/// setup has to know. In a folder of a newer version, or one whose number cannot be told, nothing
/// else is read. `is_chosen` is whether the pointer to the folder exists.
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
    let start = match FolderProblem::in_folder(data_dir) {
        Some(problem) => SetupStart::closed(data_dir, problem),
        None => setup_start(data_dir, &default, is_known.then_some(is_chosen)),
    };
    let stores = if start.is_set_up() {
        load_startup_stores(bootstrap, bootstrap_problem, at, autostart_enabled)
    } else {
        let today = at.1.local(at.0).date();
        let problems: Vec<_> = bootstrap_problem.into_iter().collect();
        let mut notices = Notices::default();
        notices.add_problems(problems);
        StartupStores {
            notices,
            ..StartupStores::before_setup(data_dir, today, autostart_enabled)
        }
    };
    (stores, start)
}

/// Give the bootstrap's data directory the number of this version in place of a lower one, load every
/// start-up store below it, record today as the first day of splitting, then run the midnight split
/// on the loaded work days at `now` in `zone`. The first day of splitting is saved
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
    let mut notices = Notices::default();
    begin_folder(&bootstrap.data_dir, &mut notices);
    problems.extend(bootstrap_problem);
    let (mut settings, file) = easy_harvest_store::settings::load_checked(&bootstrap.data_dir);
    settings.autostart = autostart_enabled;
    let found = matches!(file, SettingsFile::Found);
    let settings_writes = SettingsWrites::after(&file);
    let mut settings_seen = if found {
        easy_harvest_store::settings::seen_in_file(&settings)
    } else {
        easy_harvest_store::settings::seen(&settings)
    };
    let mut beside = Vec::new();
    if let Some(why) = settings_problem(file) {
        beside.push(BesideProblem::new(Beside::Settings, &why));
        match why {
            LoadProblem::Unreadable(e) => {
                notices.add(Topic::SettingsRead, format!("Failed to read settings: {e}"));
            }
            corrupt @ LoadProblem::Corrupt(_) => problems.push(corrupt),
        }
    }
    if settings.mark_split_since(today)
        && found
        && let Err(e) =
            easy_harvest_store::settings::save_changes(&mut settings, &mut settings_seen)
    {
        notices.note_refusal(&e, Changer::App);
        notices.add(Topic::SettingsSave, format!("Failed to save settings: {e}"));
    }
    let (mut work_day_store, problem) =
        WorkDayStore::load(&settings.data_dir, today.year(), today.month());
    // The split below reads the month again and reports it when it cannot.
    let mut corrupt_months: Vec<_> = problem
        .and_then(LoadProblem::into_corrupt)
        .into_iter()
        .collect();
    let (favorites, problem) = Tracked::<Favorites>::load(&settings.data_dir);
    problems.extend(problem);
    let (templates, problem) = Tracked::<Templates>::load(&settings.data_dir);
    problems.extend(problem);
    let (project_tracking, problem) =
        ProjectTrackingPageState::new(&settings.data_dir, today.year());
    problems.extend(problem);
    let (overtime_adjustments, problem) =
        Tracked::<OvertimeAdjustmentStore>::load(&settings.data_dir);
    let (team_settings, team_problem) = Tracked::<TeamSettings>::load(&settings.data_dir);
    beside.extend(problems_beside(problem.as_ref(), team_problem.as_ref()));
    problems.extend(problem);
    problems.extend(team_problem);
    let mut pensum = PensumState::load(&settings, &team_settings, found);
    pensum.beside = beside;
    let (split, midnight) = midnight::split_at_startup(
        &settings,
        &mut work_day_store,
        now,
        zone,
        &mut corrupt_months,
    );
    problems.extend(corrupt_months.into_iter().map(LoadProblem::Corrupt));
    let mut all = Notices::default();
    all.add_problems(problems);
    all.append(notices);
    all.append(split);
    tidy_up(&settings.data_dir, now);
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
        midnight,
        notices: all,
    }
}

fn settings_problem(file: SettingsFile) -> Option<LoadProblem> {
    match file {
        SettingsFile::Found | SettingsFile::Missing => None,
        SettingsFile::Corrupt(corrupt) => Some(LoadProblem::Corrupt(corrupt)),
        SettingsFile::Unreadable(e) => Some(LoadProblem::Unreadable(e)),
    }
}

/// Removes what earlier runs and versions have left in `data_dir`, and the rights of others.
fn tidy_up(data_dir: &Path, now: Timestamp) {
    easy_harvest_store::leftovers::remove_stale_temp_files(data_dir, now);
    easy_harvest_store::leftovers::remove_company_users(data_dir);
    #[cfg(unix)]
    easy_harvest_store::rights::restrict_data_dir(
        data_dir,
        &easy_harvest_store::bootstrap::default_data_dir(),
    );
}

/// The token of `store`. Migrates a legacy plaintext token file; the load is applied by
/// `apply_token_load` (with no token the Settings page opens). Before the setup is finished nothing is moved out of the data folder. At
/// the first start nobody has connected yet, so a store that cannot be
/// read (Linux without a keyring) is only noted in the log; connecting reports it.
pub(super) fn load_token(
    store: &dyn CredentialStore,
    data_dir: &Path,
    start: &SetupStart,
) -> TokenLoad {
    let mut loaded = if start.problem.is_some() {
        // Which account it is for is in the folder.
        TokenLoad::default()
    } else if start.unfinished.is_none() {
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
pub(super) fn join_notices(mut notices: Notices, logging_notice: Option<&str>) -> Notices {
    if let Some(notice) = logging_notice {
        notices.add(Topic::Logging, notice);
    }
    notices
}

/// Settings-page inputs prefilled from the loaded settings. The profile follows with the facts.
pub(super) fn initial_settings_form(
    settings: &Settings,
    today: Date,
    logging: &Logging,
) -> SettingsFormState {
    let init_data_dir = settings.data_dir.display().to_string();
    let init_weekly = field_text(settings.total_weekly_hours);
    let init_web_address = settings.harvest_web_address.clone().unwrap_or_default();
    SettingsFormState {
        weekly_hours_input: init_weekly,
        holiday_view_year: today.year(),
        data_dir_input: init_data_dir,
        web_address_input: init_web_address,
        log_problem: logging.problem(),
        ..SettingsFormState::new(today.year())
    }
}
