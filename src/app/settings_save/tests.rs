use super::*;
use crate::app::{Message, SettingsMsg};
use easy_harvest_core::time::{Timestamp, Zone};
use std::path::Path;

fn startup_stores(dir: &Path) -> crate::app::StartupStores {
    let bootstrap = easy_harvest_store::bootstrap::BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    // 2025-01-15 12:00 UTC.
    let now = Timestamp::from_unix_seconds(1_736_942_400).unwrap();
    crate::app::load_startup_stores(&bootstrap, None, (now, &Zone::utc()), false)
}

/// The app as startup leaves it for `dir`: settings and write permission from
/// `load_startup_stores`.
fn started(dir: &Path) -> EasyHarvest {
    let stores = startup_stores(dir);
    let mut app = EasyHarvest::test_instance(dir);
    app.settings = stores.settings;
    app.settings_seen = stores.settings_seen;
    app.settings_writes = stores.settings_writes;
    app.error_banner = Some("earlier".into());
    app
}

fn send(app: &mut EasyHarvest, msg: SettingsMsg) {
    drop(app.update(Message::Settings(msg)));
}

fn unreadable_count(app: &EasyHarvest) -> usize {
    app.error_banner
        .as_deref()
        .unwrap_or_default()
        .lines()
        .filter(|line| *line == SETTINGS_UNREADABLE)
        .count()
}

/// A `settings.json` with mode 0o000 cannot be read, so its bytes stay unread
/// and unwritten for the whole session.
#[cfg(unix)]
#[test]
fn unreadable_settings_are_never_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut real = Settings::new(dir.path().to_path_buf());
    real.account_id = "4711".into();
    easy_harvest_store::settings::save(&real).unwrap();
    let before = std::fs::read(&path).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&path).is_ok() {
        // Running as root: the mode does not stop a read.
        return;
    }

    let mut app = started(dir.path());
    assert_eq!(app.settings_writes, SettingsWrites::Blocked);
    send(&mut app, SettingsMsg::TeamLeadModeToggle);
    send(&mut app, SettingsMsg::DismissAdminHint);

    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let banner = app.error_banner.clone().unwrap();
    assert!(banner.starts_with("earlier\n"), "{banner}");
    assert_eq!(unreadable_count(&app), 1, "{banner}");
}

/// A directory in place of `settings.json` cannot be read on any platform.
#[test]
fn every_blocked_save_shows_the_banner_once() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    let mut app = started(dir.path());
    assert_eq!(app.settings_writes, SettingsWrites::Blocked);
    send(&mut app, SettingsMsg::TeamLeadModeToggle);
    assert_eq!(unreadable_count(&app), 1);
    app.error_banner = Some("later".into());
    send(&mut app, SettingsMsg::DismissAdminHint);
    assert_eq!(
        app.error_banner.as_deref(),
        Some(&*format!("later\n{SETTINGS_UNREADABLE}"))
    );
    assert!(dir.path().join("settings.json").is_dir());
}

#[test]
fn read_settings_save_as_before() {
    let dir = tempfile::tempdir().unwrap();
    easy_harvest_store::settings::save(&Settings::new(dir.path().to_path_buf())).unwrap();
    let mut app = started(dir.path());
    assert_eq!(app.settings_writes, SettingsWrites::Allowed);
    send(&mut app, SettingsMsg::TeamLeadModeToggle);
    assert!(
        easy_harvest_store::settings::load(dir.path())
            .0
            .team_lead_mode
    );
    assert_eq!(unreadable_count(&app), 0);
}

#[test]
fn missing_and_corrupt_settings_save_as_before() {
    for contents in [None, Some("not json")] {
        let dir = tempfile::tempdir().unwrap();
        if let Some(contents) = contents {
            std::fs::write(dir.path().join("settings.json"), contents).unwrap();
        }
        let mut app = started(dir.path());
        assert_eq!(app.settings_writes, SettingsWrites::Allowed);
        send(&mut app, SettingsMsg::TeamLeadModeToggle);
        assert!(
            easy_harvest_store::settings::load(dir.path())
                .0
                .team_lead_mode
        );
    }
}

/// A settings save that fails while writes are allowed adds its error to the
/// banner and keeps what it already showed.
#[test]
fn a_failed_settings_save_is_added_to_the_banner() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    assert_eq!(app.settings_writes, SettingsWrites::Allowed);
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    app.error_banner = Some("earlier".into());
    send(&mut app, SettingsMsg::TeamLeadModeToggle);
    let banner = app.error_banner.clone().unwrap();
    assert!(
        banner.starts_with("earlier\nFailed to save settings: "),
        "{banner}"
    );
}

/// The settings of this session and of another computer both stay.
#[test]
fn a_save_keeps_what_another_computer_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut before = Settings::new(dir.path().to_path_buf());
    before.total_weekly_hours = 41.0;
    easy_harvest_store::settings::save(&before).unwrap();
    let mut app = started(dir.path());

    let mut theirs = easy_harvest_store::settings::load(dir.path()).0;
    theirs.total_weekly_hours = 40.0;
    theirs.holiday_task_ids = vec![7];
    easy_harvest_store::settings::save(&theirs).unwrap();
    send(&mut app, SettingsMsg::TeamLeadModeToggle);

    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert!(saved.team_lead_mode);
    assert_eq!(saved.total_weekly_hours, 40.0);
    assert_eq!(saved.holiday_task_ids, [7]);
    // The session goes on with the saved values.
    assert_eq!(app.settings.total_weekly_hours, 40.0);
    assert_eq!(app.settings_form.weekly_hours_input, "40");
    assert_eq!(app.cached_expected_hours, 8.0);
}

/// Every store that cannot be read is named at startup, and none is written.
#[test]
fn unreadable_stores_are_reported_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let names = [
        "favorites.json",
        "templates.json",
        "overtime_adjustments.json",
        "team_settings.json",
        "project_budgets.json",
        "project_tracking_layout.json",
    ];
    for name in names {
        // Not text, so it cannot be read, like a file locked by a sync.
        std::fs::write(dir.path().join(name), [0xff, 0xfe]).unwrap();
    }
    let stores = startup_stores(dir.path());
    let banner = stores.banner.unwrap();
    for name in names {
        assert!(
            banner.contains(&format!("{name} could not be read")),
            "{banner}"
        );
    }
    let mut templates = stores.templates;
    templates.entries.clear();
    templates.save(dir.path()).unwrap_err();
    for name in names {
        assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), [0xff, 0xfe]);
    }
}

/// An empty folder in place of a drive that is not connected would hide the
/// real data, so none is created.
#[test]
fn a_missing_data_folder_is_reported_and_not_created() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("drive");
    let banner = startup_stores(&gone).banner.unwrap();
    assert!(banner.contains("is not available"), "{banner}");
    let mut app = started(&gone);
    send(&mut app, SettingsMsg::TeamLeadModeToggle);
    assert!(!gone.exists());
    let banner = app.error_banner.unwrap();
    assert!(banner.contains("Failed to save settings: "), "{banner}");
}

#[test]
fn a_profile_that_could_not_be_saved_is_reported_in_the_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.fill_profile_form();
    std::fs::create_dir(dir.path().join("settings.json")).unwrap();
    send(&mut app, SettingsMsg::SaveProfile);
    let error = app.settings_form.profile_error.unwrap_or_default();
    assert!(error.starts_with("Save failed: "), "{error}");
    assert!(!app.settings_form.saved.profile);
}

#[test]
fn the_log_does_not_quote_a_damaged_file() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("settings.json"),
        r#"{"account_id":"1","total_weekly_hours":"private"}"#,
    )
    .unwrap();
    let log = crate::logging::capture::capture_log(|| {
        drop(startup_stores(dir.path()));
    });
    assert!(log.contains("settings.json"), "{log}");
    assert!(!log.contains("private"), "{log}");
}
