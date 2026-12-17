use super::*;
use crate::app::{Message, SettingsMsg};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::time::{Timestamp, Zone};

/// The app as startup leaves it for `dir`: settings and write permission from
/// `load_startup_stores`.
fn started(dir: &Path) -> EasyHarvest {
    let bootstrap = easy_harvest_store::bootstrap::BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    // 2025-01-15 12:00 UTC.
    let now = Timestamp::from_unix_seconds(1_736_942_400).unwrap();
    let stores = super::super::load_startup_stores(&bootstrap, None, (now, &Zone::utc()), false);
    let mut app = EasyHarvest::test_instance(dir);
    app.settings = stores.settings;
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

/// Points the child of [`data_folder_change_writes_nothing`] at its folders.
#[cfg(target_os = "linux")]
const CHILD_DIR: &str = "EASY_HARVEST_TEST_CHILD_DATA_DIR";

/// The child half of [`data_folder_change_writes_nothing`]: it runs with its
/// own `XDG_CONFIG_HOME`, so a bootstrap write cannot reach the real one.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "child process of data_folder_change_writes_nothing"]
fn data_folder_change_writes_nothing_child() {
    let Some(root) = std::env::var_os(CHILD_DIR).map(std::path::PathBuf::from) else {
        return;
    };
    let (old, new) = (root.join("old"), root.join("new"));
    std::fs::create_dir_all(old.join("settings.json")).unwrap();
    std::fs::create_dir_all(old.join("work_days")).unwrap();
    std::fs::write(old.join("work_days").join("2025-01.json"), "{}").unwrap();
    let mut app = started(&old);
    send(
        &mut app,
        SettingsMsg::DataDirChanged(new.display().to_string()),
    );
    send(&mut app, SettingsMsg::SaveDataDir);

    assert!(!new.exists());
    assert!(old.join("settings.json").is_dir());
    assert_eq!(std::fs::read_dir(&old).unwrap().count(), 2);
    assert_eq!(app.settings.data_dir, old);
    assert_eq!(unreadable_count(&app), 1);
    let config = root.join("config");
    assert!(!config.join("easy_harvest").exists());
}

/// The child half of [`wizard_data_folder_step_writes_nothing`], isolated
/// like [`data_folder_change_writes_nothing_child`].
#[cfg(target_os = "linux")]
#[test]
#[ignore = "child process of wizard_data_folder_step_writes_nothing"]
fn wizard_data_folder_step_writes_nothing_child() {
    let Some(root) = std::env::var_os(CHILD_DIR).map(std::path::PathBuf::from) else {
        return;
    };
    let (old, new) = (root.join("old"), root.join("new"));
    std::fs::create_dir_all(old.join("settings.json")).unwrap();
    let mut app = started(&old);
    app.wizard_step = 0;
    send(
        &mut app,
        SettingsMsg::DataDirChanged(new.display().to_string()),
    );
    send(&mut app, SettingsMsg::WizardNext);

    assert!(!new.exists());
    assert!(old.join("settings.json").is_dir());
    assert_eq!(app.settings.data_dir, old);
    assert_eq!(app.wizard_step, 0);
    assert_eq!(unreadable_count(&app), 1);
    assert!(!root.join("config").join("easy_harvest").exists());
}

/// Runs the ignored child test `name` with `XDG_CONFIG_HOME` and
/// [`CHILD_DIR`] inside a temporary folder, and asserts it passed.
#[cfg(target_os = "linux")]
fn run_child(name: &str) {
    let root = tempfile::tempdir().unwrap();
    let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
        .args([
            "--exact",
            name,
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("XDG_CONFIG_HOME", root.path().join("config"))
        .env(CHILD_DIR, root.path())
        .output()
        .expect("run the child test");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(stdout.contains("1 passed"), "{stdout}");
}

#[cfg(target_os = "linux")]
#[test]
fn data_folder_change_writes_nothing() {
    run_child("app::settings_save::tests::data_folder_change_writes_nothing_child");
}

#[cfg(target_os = "linux")]
#[test]
fn wizard_data_folder_step_writes_nothing() {
    run_child("app::settings_save::tests::wizard_data_folder_step_writes_nothing_child");
}
