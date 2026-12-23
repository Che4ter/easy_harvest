//! What happens before the first frame: reading the stores, the banner of their problems, the
//! token and the first contents of the settings form.

use std::path::Path;

use super::pensum::old_percentage;
use super::profile::{field_text, percentage_text};
use super::{
    BootstrapConfig, Favorites, Message, OvertimeAdjustmentStore, PensumState,
    ProjectTrackingPageState, SettingsFormState, SettingsWrites, Task, Templates, WorkDayStore,
    midnight,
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
    /// Nobody can have used the app yet, see [`is_unused`].
    pub(super) is_first_start: bool,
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
/// wizard's save, and an unreadable or corrupt file is never written here.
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
    let mut notices = prepare_folder(&bootstrap.data_dir, bootstrap_problem.is_none());
    let is_first_start = bootstrap_problem.is_none()
        && is_unused(
            &bootstrap.data_dir,
            &easy_harvest_store::bootstrap::default_data_dir(),
        );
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
        is_first_start,
    }
}

/// Creates the default data folder; a chosen one that is missing is only reported, because an
/// empty folder in its place would hide the real one. `is_known` is false when the pointer to
/// the folder could not be used, so the user may have chosen another one.
fn prepare_folder(data_dir: &Path, is_known: bool) -> Option<String> {
    if data_dir.is_dir() {
        return None;
    }
    if is_known && data_dir == easy_harvest_store::bootstrap::default_data_dir() {
        return easy_harvest_store::io::create_dir(data_dir).err().map(|e| {
            format!(
                "The data folder could not be created: {}",
                super::report(&e)
            )
        });
    }
    Some(format!(
        "The data folder {} is not available, so your data is not shown and nothing is saved. Connect its drive or start the sync program, then restart the app.",
        data_dir.display()
    ))
}

/// Whether nobody has used the app yet: `data_dir` is there, it is the `default` one, and the app
/// made nothing in it. A chosen folder that is empty, a missing one and one that cannot be read
/// can be the wrong place or not synced yet.
pub(super) fn is_unused(data_dir: &Path, default: &Path) -> bool {
    use easy_harvest_store::migrate::was_used;
    data_dir == default && data_dir.is_dir() && matches!(was_used(data_dir), Ok(false))
}

/// The first step of the setup wizard: the data folder, unless it was chosen before.
pub(super) fn first_wizard_step() -> u8 {
    u8::from(BootstrapConfig::config_path().exists())
}

/// The OS credential store and the token loaded from it. Migrates a legacy
/// plaintext token file; the load is applied by `apply_token_load` (with no
/// token the Settings page opens).
pub(super) fn load_credentials(
    data_dir: &Path,
    is_first_start: bool,
) -> (Box<dyn CredentialStore>, TokenLoad) {
    let credentials: Box<dyn CredentialStore> = Box::new(token::OsKeyring);
    let loaded = load_token(&*credentials, data_dir, is_first_start);
    (credentials, loaded)
}

/// The token of `store`. At the first start nobody has connected yet, so a store that cannot be
/// read (Linux without a keyring) is only noted in the log; connecting reports it.
pub(super) fn load_token(
    store: &dyn CredentialStore,
    data_dir: &Path,
    is_first_start: bool,
) -> TokenLoad {
    let mut loaded = token::load(store, data_dir);
    if is_first_start {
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
    refresh_desktop_entries();
    easy_harvest_update::installer::remove_replaced_version();
    logging
}

/// Shows the window each time somebody starts the app a second time.
#[cfg(target_os = "linux")]
pub(super) fn second_starts() -> Task<Message> {
    match crate::instance::second_starts() {
        Ok(starts) => Task::run(starts, |()| Message::TrayToggle),
        Err(e) => {
            tracing::warn!(error = %e, "a second start cannot show the window");
            Task::none()
        }
    }
}

/// Elsewhere the tray icon does not go away while the window is hidden.
#[cfg(not(target_os = "linux"))]
pub(super) fn second_starts() -> Task<Message> {
    Task::none()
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
    let init_pct = percentage_text(old_percentage(settings.work_percentage));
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
        log_problem: logging.problem(),
        ..SettingsFormState::new(today.year())
    }
}
