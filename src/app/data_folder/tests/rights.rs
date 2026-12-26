//! Folders and files whose rights forbid what the change needs.

use super::*;

const NOT_WRITABLE: &str = "You may not write to this folder. Choose another one.";

/// Sets the rights of `path`; a folder with 0o555 takes no new files.
fn allow(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A virus scanner or a sync program can hold one file for a moment: another folder is no help
/// then, and trying again is.
#[test]
fn a_refused_file_does_not_send_the_user_to_another_folder() {
    let folders = folders();
    let month = Path::new("work_days").join("2026-01.json");
    std::fs::create_dir(folders.old.join("work_days")).unwrap();
    std::fs::write(folders.old.join(&month), "{}").unwrap();
    allow(&folders.old.join("settings.json"), 0o000);
    let months = folders.new.join("work_days");
    std::fs::create_dir_all(&months).unwrap();
    allow(&months, 0o555);

    let error = change(&folders, &folders.new.display().to_string()).err();

    let error = error.unwrap();
    for part in [
        "Your data could not be copied",
        "settings.json: Permission denied",
        "work_days/2026-01.json: Permission denied",
    ] {
        assert!(error.contains(part), "{part}: {error}");
    }
    assert_eq!(pointer(&folders), None);
}

/// The text names no cause, so the log does.
#[test]
fn the_cause_of_a_refused_folder_is_logged() {
    let folders = folders();
    std::fs::create_dir(&folders.new).unwrap();
    allow(&folders.new, 0o555);
    let mut app = EasyHarvest::test_instance(&folders.old);
    app.settings_form.data_dir_input = folders.new.display().to_string();
    let log = crate::logging::capture::capture_log(|| {
        assert!(app.change_data_folder_now(&folders.pointer).is_none());
    });
    assert_eq!(app.notices.text().as_deref(), Some(NOT_WRITABLE));
    assert!(log.contains("Permission denied"), "{log}");
    assert!(log.contains(&app.settings_form.data_dir_input), "{log}");
}

/// Nothing is copied at the very first start, so no copy fails. The folder in the field is the one
/// in use then.
#[test]
fn a_folder_without_permission_is_refused_at_the_first_start_too() {
    let folders = folders();
    let nothing_yet = folders.old.with_file_name("nothing yet");
    let locked = folders.old.with_file_name("locked");
    for dir in [&folders.new, &nothing_yet, &locked] {
        std::fs::create_dir(dir).unwrap();
    }
    let below = locked.join("EasyHarvest");
    let start = |in_use: &Path, chosen: &Path| {
        let text = chosen.display().to_string();
        change_folder(&text, &unread(in_use), &folders.pointer, false).map_err(|e| e.to_string())
    };
    for dir in [&folders.new, &nothing_yet, &locked] {
        allow(dir, 0o555);
    }
    for (in_use, chosen) in [
        (&nothing_yet, &folders.new),
        (&nothing_yet, &nothing_yet),
        (&below, &below),
        (&nothing_yet, &below),
    ] {
        let refused = start(in_use, chosen).err();
        assert_eq!(refused.as_deref(), Some(NOT_WRITABLE), "{chosen:?}");
        assert_eq!(pointer(&folders), None);
    }

    for dir in [&folders.new, &nothing_yet] {
        allow(dir, 0o755);
        start(&nothing_yet, dir).unwrap();
        assert_eq!(files(dir), Vec::new());
    }
    // A folder in use with data is only read.
    allow(&folders.old, 0o555);
    assert!(matches!(
        start(&folders.old, &folders.old).unwrap(),
        Change::Same
    ));
}
