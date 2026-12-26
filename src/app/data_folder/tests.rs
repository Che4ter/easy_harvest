use super::*;
use crate::app::vacation_booking::VacationBookingError;
use crate::app::{SetupMsg, SetupStep, VacationMsg};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::templates::{EntryTemplate, Templates};
use easy_harvest_harvest::client::HarvestClient;
use easy_harvest_store::Tracked;
// Only the tests in a child process need them.
#[cfg(target_os = "linux")]
use {super::super::settings_save::SETTINGS_UNREADABLE, crate::app::Person};

mod number;

#[cfg(target_os = "linux")]
fn send(app: &mut EasyHarvest, msg: SettingsMsg) {
    drop(app.update(Message::Settings(msg)));
}

fn settings(dir: &Path, account: &str, hours: f64) -> Settings {
    let mut settings = Settings::new(dir.to_path_buf());
    settings.account_id = account.into();
    settings.total_weekly_hours = hours;
    settings
}

fn add_template(dir: &Path, label: &str) {
    let mut templates = Templates::default();
    templates.entries.push(EntryTemplate {
        label: label.into(),
        project_id: 1,
        task_id: 1,
        hours: String::new(),
        notes: String::new(),
    });
    Tracked::from(templates).save(dir).unwrap();
}

/// Every file below `dir` with its contents.
fn files(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push((path.clone(), std::fs::read(&path).unwrap()));
        }
    }
    found.sort();
    found
}

struct Folders {
    _root: tempfile::TempDir,
    old: PathBuf,
    new: PathBuf,
    pointer: PathBuf,
}

/// An old folder with settings and a template, and an empty path for the new one.
fn folders() -> Folders {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("old");
    settings_file::save(&settings(&old, "1", 41.0)).unwrap();
    add_template(&old, "old");
    Folders {
        new: root.path().join("new"),
        pointer: root.path().join("config").join("bootstrap.json"),
        old,
        _root: root,
    }
}

fn old_of(folders: &Folders) -> InUse {
    InUse {
        dir: folders.old.clone(),
        read: Vec::new(),
    }
}

fn change(folders: &Folders, text: &str) -> Result<Change, String> {
    change_folder(text, &old_of(folders), &folders.pointer, false).map_err(|e| e.to_string())
}

fn pointer(folders: &Folders) -> Option<String> {
    std::fs::read_to_string(&folders.pointer).ok()
}

#[test]
fn an_empty_or_relative_path_is_refused() {
    let folders = folders();
    let before = files(&folders.old);
    for text in ["", "  ", "data"] {
        let error = change(&folders, text).err().unwrap();
        assert!(
            error.starts_with("Choose a data folder") || error.starts_with("Enter the full path"),
            "{error}"
        );
    }
    assert_eq!(files(&folders.old), before);
    assert_eq!(pointer(&folders), None);
}

#[test]
fn a_folder_whose_settings_cannot_be_used_is_refused() {
    let damaged = "is damaged. OneDrive may still be loading it: then wait and try again. Otherwise repair FILE, or choose an empty folder.";
    let unreadable =
        "could not be read: stream did not contain valid UTF-8. The data folder was not changed.";
    for (contents, why) in [(&b"damaged"[..], damaged), (&[0xff, 0xfe], unreadable)] {
        let folders = folders();
        std::fs::create_dir(&folders.new).unwrap();
        let file = folders.new.join("settings.json");
        std::fs::write(&file, contents).unwrap();
        let told = change(&folders, folders.new.to_str().unwrap()).err();
        let told = told.unwrap().replace(file.to_str().unwrap(), "FILE");
        let start = "The folder already holds Easy Harvest data, but its settings file";
        assert_eq!(told, format!("{start} {why}"));
        assert_eq!(std::fs::read(&file).unwrap(), contents);
        assert_eq!(pointer(&folders), None);
    }
}

#[test]
fn a_failed_copy_or_pointer_leaves_nothing_in_the_new_folder() {
    let mut folders = folders();
    // A folder in place of a store cannot be copied.
    std::fs::create_dir(folders.old.join("favorites.json")).unwrap();
    let error = change(&folders, &folders.new.display().to_string())
        .err()
        .unwrap();
    assert!(error.contains("favorites.json: "), "{error}");
    assert!(!folders.new.exists());
    assert_eq!(pointer(&folders), None);

    std::fs::remove_dir(folders.old.join("favorites.json")).unwrap();
    // The pointer would lie below a file.
    folders.pointer = folders.old.join("settings.json").join("bootstrap.json");
    let error = change(&folders, &folders.new.display().to_string())
        .err()
        .unwrap();
    assert!(
        error.starts_with("The choice could not be saved"),
        "{error}"
    );
    assert!(!folders.new.exists());
}

#[cfg(unix)]
#[test]
fn the_same_folder_in_another_spelling_changes_no_data() {
    let folders = folders();
    std::os::unix::fs::symlink(&folders.old, &folders.new).unwrap();
    let before = files(&folders.old);
    let changed = change(&folders, &folders.new.display().to_string()).unwrap();
    assert!(matches!(changed, Change::Same));
    assert_eq!(files(&folders.old), before);
}

#[test]
fn copy_errors_name_the_file_or_the_folder_step() {
    let new = Path::new("new");
    let cause = || std::io::Error::other("why");
    let text = |e: StoreError| copy_error_text(new, &e);
    assert_eq!(
        text(StoreError::Copy {
            from: "old".into(),
            to: new.join("work_days").join("2026-01.json"),
            source: cause(),
        }),
        "work_days/2026-01.json: why"
    );
    assert_eq!(
        text(StoreError::Write {
            path: new.into(),
            source: cause(),
        }),
        "create destination directory: why"
    );
    assert_eq!(
        text(StoreError::Write {
            path: new.join("work_days"),
            source: cause(),
        }),
        "work_days/ (mkdir): why"
    );
}

#[cfg(unix)]
const NOT_WRITABLE: &str = "You may not write to this folder. Choose another one.";

/// Sets the rights of `path`; a folder with 0o555 takes no new files.
#[cfg(unix)]
fn allow(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// A virus scanner or a sync program can hold one file for a moment: another folder is no help
/// then, and trying again is.
#[cfg(unix)]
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
#[cfg(unix)]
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

/// The field holds text, so such a folder would become another one with a similar name.
#[cfg(unix)]
#[test]
fn a_picked_folder_whose_name_is_no_text_is_refused() {
    use std::os::unix::ffi::OsStrExt;
    let folders = folders();
    let mut app = EasyHarvest::test_instance(&folders.old);
    let before = app.settings_form.data_dir_input.clone();
    let picked = folders.new.join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    let task = app.update(Message::Settings(SettingsMsg::DataDirPicked(Some(picked))));
    assert_eq!(task.units(), 0);
    assert_eq!(app.settings_form.data_dir_input, before);
    assert_eq!(
        app.notices.text().as_deref(),
        Some("The name of this folder has characters the app cannot save. Choose another one.")
    );
}

/// Nothing is copied at the very first start, so no copy fails. The folder in the field is the one
/// in use then.
#[cfg(unix)]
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
        change_folder(
            &text,
            &InUse {
                dir: in_use.to_path_buf(),
                read: Vec::new(),
            },
            &folders.pointer,
            false,
        )
        .map_err(|e| e.to_string())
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

/// A folder below `root` with `files`; a name with a slash at its end is a folder.
fn folder(root: &Path, name: &str, files: &[&str]) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir(&dir).unwrap();
    for file in files {
        match file.strip_suffix('/') {
            Some(folder) => std::fs::create_dir(dir.join(folder)).unwrap(),
            None => std::fs::write(dir.join(file), "{}").unwrap(),
        }
    }
    dir
}

#[tokio::test]
async fn a_chosen_folder_with_other_files_gets_a_folder_for_the_data() {
    let root = tempfile::tempdir().unwrap();
    for (name, files) in [
        ("OneDrive - Aperture Science", &["cake.docx"][..]),
        ("With a picture folder", &["Pictures/", "desktop.ini"]),
        ("Not ours", &["report.corrupt", "report.1.tmp"]),
    ] {
        let chosen = folder(root.path(), name, files);
        assert_eq!(picked_folder(&chosen), chosen.join("EasyHarvest"));
    }

    // The folder in use stays, whatever else is in it.
    let in_use = folder(root.path(), "in use", &["cake.docx"]);
    let suggested = suggested_folder(in_use.clone(), in_use.clone()).await;
    assert_eq!(suggested, in_use);
    let other = folder(root.path(), "other", &["cake.docx"]);
    let suggested = suggested_folder(other.clone(), in_use).await;
    assert_eq!(suggested, other.join("EasyHarvest"));
}

/// On a second computer the sync program makes the folders first and the files later: a folder
/// below the right one would stay empty for good.
#[test]
fn a_folder_of_the_app_is_chosen_as_it_is() {
    let root = tempfile::tempdir().unwrap();
    for (name, files) in [
        ("empty", &[][..]),
        ("ours", &["settings.json"]),
        ("months to come", &["work_days/"]),
        ("a list to come", &["cache/", "cake.docx"]),
        ("a damaged file", &["settings.json.corrupt"]),
        ("a second damaged file", &["team_settings.json.corrupt-2"]),
        ("a save", &["settings.4711-3.tmp"]),
        ("a test of the folder", &["write-test.4711.tmp"]),
        ("the token of an old version", &["harvest_token"]),
        ("EasyHarvest", &["cake.docx"]),
        ("Windows", &["Desktop.ini", "Thumbs.db"]),
        ("macOS", &[".DS_Store"]),
    ] {
        let chosen = folder(root.path(), name, files);
        assert_eq!(picked_folder(&chosen), chosen, "{name}");
    }
    let missing = root.path().join("missing");
    assert_eq!(picked_folder(&missing), missing);
}

/// The child half of [`the_app_goes_on_with_the_new_folder`]: the pointer goes
/// to the config folder of the user, which the parent points into a temporary one.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "child process of the_app_goes_on_with_the_new_folder"]
fn the_app_goes_on_with_the_new_folder_child() {
    let Some(root) = std::env::var_os(CHILD_DIR).map(PathBuf::from) else {
        return;
    };
    let (old, copy, theirs) = (root.join("old"), root.join("copy"), root.join("theirs"));
    settings_file::save(&settings(&old, "1", 41.0)).unwrap();
    add_template(&old, "old");
    settings_file::save(&settings(&theirs, "2", 20.0)).unwrap();
    add_template(&theirs, "theirs");
    // Their computer used this version already, at 60 %.
    let mut they = EasyHarvest::test_instance(&theirs);
    they.settings = settings_file::load(&theirs).0;
    they.set_share(Person::Own, 0.6);
    they.write_facts();
    let mut app = EasyHarvest::test_instance(&old);
    app.settings = settings_file::load(&old).0;
    app.settings_seen = settings_file::seen(&app.settings);
    app.setup.pointer = BootstrapConfig::config_path();
    let go = |app: &mut EasyHarvest, dir: &Path, msg| {
        send(app, SettingsMsg::DataDirChanged(dir.display().to_string()));
        drop(app.update(msg));
    };

    go(&mut app, &copy, Message::Settings(SettingsMsg::SaveDataDir));
    assert_eq!(app.notices.text(), None);
    assert!(app.settings_form.saved.data_dir);
    assert_eq!(app.settings_form.data_dir_note, None);
    assert_eq!(app.settings.data_dir, copy);
    assert_eq!(app.templates.entries[0].label, "old");
    assert_eq!(BootstrapConfig::load().0.data_dir, copy);

    // Going back after a log out takes over the data of another computer.
    app.off_thread.credentials = std::sync::Arc::new(token::fake::MemoryStore::with_token("t"));
    app.client = HarvestClient::for_stub(&ApiToken::new("t"), "1", "http://127.0.0.1:9").ok();
    app.harvest_user_id = Some(1);
    app.setup.step = Some(SetupStep::Folder);
    let before = files(&theirs);
    go(&mut app, &theirs, Message::Setup(SetupMsg::Next));
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_eq!(files(&theirs), before);
    assert_eq!(app.settings.account_id, "2");
    assert_eq!(app.settings.total_weekly_hours, 20.0);
    assert_eq!(app.settings_form.weekly_hours_input, "20");
    assert_eq!(app.connect.account_input, "2");
    assert_eq!(app.templates.entries[0].label, "theirs");
    assert_eq!(
        app.known_hours(Person::Own).weekly_hours(app.now.date()),
        12.0
    );
    // The user of the other account is asked for again.
    assert_eq!(app.harvest_user_id, None);
    assert!(app.settings_form.data_dir_note.is_some());
    assert_eq!(BootstrapConfig::load().0.data_dir, theirs);

    // A later save changes only its field.
    send(&mut app, SettingsMsg::TeamLeadModeToggle);
    let saved = settings_file::load(&theirs).0;
    assert!(saved.team_lead_mode);
    assert_eq!(saved.account_id, "2");
}

#[cfg(target_os = "linux")]
#[test]
fn the_app_goes_on_with_the_new_folder() {
    run_child("app::data_folder::tests::the_app_goes_on_with_the_new_folder_child");
}

/// The new folder is of an old version and has a plaintext token; the next one has none.
#[test]
fn an_old_token_file_in_the_new_folder_is_announced_until_the_notice_is_closed() {
    let Folders {
        _root,
        old,
        new,
        pointer,
    } = folders();
    let mut app = EasyHarvest::test_instance(&old);
    let store = token::fake::MemoryStore::with_token("t");
    app.off_thread.credentials = std::sync::Arc::new(store);
    app.client = HarvestClient::for_stub(
        &easy_harvest_core::secret::ApiToken::new("t"),
        "1",
        "http://127.0.0.1:9",
    )
    .ok();
    let third = new.with_file_name("third");
    for (dir, account) in [(&new, "2"), (&third, "3")] {
        std::fs::create_dir_all(dir).unwrap();
        settings_file::save(&settings(dir, account, 40.0)).unwrap();
    }
    std::fs::write(token::legacy_file_path(&new), "old-secret").unwrap();

    for dir in [&new, &third] {
        app.settings_form.data_dir_input = dir.display().to_string();
        drop(app.change_data_folder_now(&pointer).unwrap());
        assert_eq!(app.settings.data_dir, *dir);
        let notice = app.old_token_notice.as_deref().unwrap_or_default();
        assert!(notice.contains("The file has been deleted."), "{notice:?}");
    }
}

/// The settings of the other folder can name another account.
#[test]
fn what_the_account_before_showed_is_forgotten_with_the_folder() {
    let Folders {
        _root,
        old,
        new,
        pointer,
    } = folders();
    let mut app = crate::app::harvest_stub::connected(&old, "http://127.0.0.1:9");
    app.settings.account_id = "1".into();
    app.off_thread.credentials = std::sync::Arc::new(token::fake::MemoryStore::with_token("t"));
    app.unsubmitted_weeks = crate::app::tests::one_week();
    std::fs::create_dir_all(&new).unwrap();
    settings_file::save(&settings(&new, "2", 40.0)).unwrap();
    app.settings_form.data_dir_input = new.display().to_string();
    drop(app.change_data_folder_now(&pointer).unwrap());
    assert_eq!(app.settings.account_id, "2");
    assert!(app.unsubmitted_weeks.is_empty() && app.assignments.is_empty());
}

/// The figures were calculated with the adjustments and the settings of the old folder, and the
/// form is for its list.
#[test]
fn the_overtime_of_the_old_folder_is_forgotten_with_it() {
    use crate::app::harvest_stub::{
        NOBODY, connected, overtime_arrives, shown_year, type_adjustment,
    };
    use crate::app::{NavMsg, Page};
    let Folders {
        _root,
        old,
        new,
        pointer,
    } = folders();
    let mut app = connected(&old, NOBODY);
    app.settings.account_id = "1".into();
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Stats))));
    overtime_arrives(&mut app, &[]);
    let typed = ["10.01.2025", "2", "cake"];
    type_adjustment(&mut app, crate::app::Person::Own, typed);
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    assert!(shown_year(&app).is_some());
    assert_eq!(app.page_with_form(), Some(Page::Stats));

    std::fs::create_dir_all(&new).unwrap();
    settings_file::save(&settings(&new, "1", 40.0)).unwrap();
    app.settings_form.data_dir_input = new.display().to_string();
    drop(app.change_data_folder_now(&pointer).unwrap());
    assert_eq!(app.settings.data_dir, new);
    assert_eq!(app.page_with_form(), None);
    assert!(!app.is_loading(&Page::Stats));
    assert!(shown_year(&app).is_none());
}

/// The members and what is open or typed about them are of the old folder.
#[test]
fn what_is_open_about_a_member_closes_with_the_folder() {
    use crate::app::harvest_stub::{NOBODY, connected, type_adjustment};
    use crate::app::{Person, TeamMsg};
    let Folders {
        _root,
        old,
        new,
        pointer,
    } = folders();
    let mut app = connected(&old, NOBODY);
    app.settings.account_id = "1".into();
    let wheatley = crate::app::tests::team_member(9, "Wheatley");
    app.team_settings.members.push(wheatley);
    let typed = ["10.01.2025", "2", "cake"];
    type_adjustment(&mut app, Person::Member(9), typed);
    let day = TeamMsg::FirstWorkDayInputChanged(9, "01.02.2025".into());
    drop(app.update(Message::Team(day)));

    std::fs::create_dir_all(&new).unwrap();
    settings_file::save(&settings(&new, "1", 40.0)).unwrap();
    app.settings_form.data_dir_input = new.display().to_string();
    drop(app.change_data_folder_now(&pointer).unwrap());
    assert_eq!(app.settings.data_dir, new);
    assert!(
        app.adjustment_forms.is_empty(),
        "the form of the adjustment"
    );
    assert!(app.team.first_work_day_inputs.is_empty(), "the start day");
}

/// The user changed a folder, not the account, even when the new folder names another one.
#[tokio::test]
async fn a_booking_that_fails_after_the_change_of_the_folder_is_told_as_such() {
    use crate::app::harvest_stub::{NOBODY, connected, messages};
    for (account, start) in [
        ("1", "The vacation was not booked: "),
        (
            "2",
            "This is from before you changed the data folder. The vacation was not",
        ),
    ] {
        let Folders {
            _root,
            old,
            new,
            pointer,
        } = folders();
        let mut app = connected(&old, NOBODY);
        app.settings.account_id = "1".into();
        app.off_thread.credentials = std::sync::Arc::new(token::fake::MemoryStore::with_token("t"));
        let failure = VacationBookingError::NotBooked("Harvest did not answer.".into());
        let failure = Message::Vacation(VacationMsg::EntriesCreated(Err(failure)));
        let answer = messages(app.answer_for_account(Task::done(failure))).await;
        std::fs::create_dir_all(&new).unwrap();
        settings_file::save(&settings(&new, account, 40.0)).unwrap();
        app.settings_form.data_dir_input = new.display().to_string();
        drop(app.change_data_folder_now(&pointer).unwrap());
        assert!(app.client.is_some());
        for message in answer {
            drop(app.update(message));
        }
        let banner = app.notices.text().unwrap_or_default();
        assert!(banner.starts_with(start), "{account}: {banner}");
    }
}

/// The account stays the same: its booking goes on, and a second one has to wait for it.
#[tokio::test]
async fn a_booking_on_its_way_is_still_known_after_the_change_of_the_folder() {
    use crate::app::harvest_stub::{NOBODY, connected, messages};
    let Folders {
        _root,
        old,
        new,
        pointer,
    } = folders();
    let mut app = connected(&old, NOBODY);
    app.settings.account_id = "1".into();
    let assignments = app.assignments.clone();
    let book = |app: &mut EasyHarvest| {
        app.assignments.clone_from(&assignments);
        app.settings.holiday_task_ids = vec![1];
        let day = VacationMsg::FromChanged("16.01.2025".into());
        for msg in [VacationMsg::ShowForm, day] {
            drop(app.update(Message::Vacation(msg)));
        }
        let task = app.update(Message::Vacation(VacationMsg::FormSubmit));
        let error = app.vacation.form.as_ref().and_then(|f| f.error.clone());
        (task, error)
    };
    let (_first, error) = book(&mut app);
    assert_eq!(error, None);
    let answer = Message::Vacation(VacationMsg::EntriesCreated(Ok(Vec::new())));
    let answer = messages(app.answer_for_account(Task::done(answer))).await;

    std::fs::create_dir_all(&new).unwrap();
    settings_file::save(&settings(&new, "1", 40.0)).unwrap();
    app.settings_form.data_dir_input = new.display().to_string();
    drop(app.change_data_folder_now(&pointer).unwrap());
    let wait = "Another vacation booking is still running. Please wait.";
    assert_eq!(book(&mut app).1.as_deref(), Some(wait));
    drop(app.update(Message::QuitApp));
    let notice = "Booking your vacation. The app closes when it is done.";
    assert_eq!(app.leaving_notice().as_deref(), Some(notice));

    for message in answer {
        drop(app.update(message));
    }
    assert_eq!(book(&mut app).1, None, "the first one is through");
}

/// The answer belongs to the folder in which the user pressed "Connect".
#[test]
fn a_connection_on_its_way_ends_with_the_change_of_the_folder() {
    let Folders {
        _root,
        old,
        new,
        pointer,
    } = folders();
    let mut app = EasyHarvest::test_instance(&old);
    std::fs::create_dir_all(&new).unwrap();
    settings_file::save(&settings(&new, "2", 40.0)).unwrap();
    let late = crate::app::connect::tests::accepted(&app, 1);
    app.settings_form.data_dir_input = new.display().to_string();
    drop(app.change_data_folder_now(&pointer).unwrap());
    drop(app.update(late));
    assert_eq!(app.settings.account_id, "2");
    assert!(app.client.is_none());
}

/// The app after its `settings.json` could not be read at startup.
#[cfg(target_os = "linux")]
fn blocked(dir: &Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.settings_writes = SettingsWrites::Blocked;
    app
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
    let mut app = blocked(&old);
    send(
        &mut app,
        SettingsMsg::DataDirChanged(new.display().to_string()),
    );
    send(&mut app, SettingsMsg::SaveDataDir);

    assert!(!new.exists());
    assert!(old.join("settings.json").is_dir());
    assert_eq!(std::fs::read_dir(&old).unwrap().count(), 2);
    assert_eq!(app.settings.data_dir, old);
    assert_eq!(app.notices.text().as_deref(), Some(SETTINGS_UNREADABLE));
    assert!(!root.join("config").join("easy_harvest").exists());
}

/// The child half of [`the_folder_page_writes_nothing_while_the_settings_are_blocked`], isolated
/// like [`data_folder_change_writes_nothing_child`].
#[cfg(target_os = "linux")]
#[test]
#[ignore = "child process of the_folder_page_writes_nothing_while_the_settings_are_blocked"]
fn the_folder_page_writes_nothing_while_the_settings_are_blocked_child() {
    let Some(root) = std::env::var_os(CHILD_DIR).map(std::path::PathBuf::from) else {
        return;
    };
    let (old, new) = (root.join("old"), root.join("new"));
    std::fs::create_dir_all(old.join("settings.json")).unwrap();
    let mut app = blocked(&old);
    app.setup.step = Some(SetupStep::Folder);
    send(
        &mut app,
        SettingsMsg::DataDirChanged(new.display().to_string()),
    );
    drop(app.update(Message::Setup(SetupMsg::Next)));

    assert!(!new.exists());
    assert!(old.join("settings.json").is_dir());
    assert_eq!(app.settings.data_dir, old);
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_eq!(app.notices.text().as_deref(), Some(SETTINGS_UNREADABLE));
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
    run_child("app::data_folder::tests::data_folder_change_writes_nothing_child");
}

#[cfg(target_os = "linux")]
#[test]
fn the_folder_page_writes_nothing_while_the_settings_are_blocked() {
    run_child(
        "app::data_folder::tests::the_folder_page_writes_nothing_while_the_settings_are_blocked_child",
    );
}

/// The settings of the new folder can hold an account ID that no request can carry.
#[test]
fn a_connection_the_new_folder_cannot_set_up_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.account_id = "12\n34".into();
    app.reconnect(TokenLoad {
        token: Some(ApiToken::new("cake-is-a-lie")),
        ..TokenLoad::default()
    });
    assert!(app.client.is_none());
    let notice = app.token_notice.unwrap();
    assert!(
        notice.starts_with("The connection to Harvest could not be set up: "),
        "{notice}"
    );
    assert!(!notice.contains("cake"), "{notice}");
}

/// A newer version is at work with the copies when the pointer cannot be written.
#[test]
fn copies_that_stay_in_the_new_folder_are_told() {
    let folders = folders();
    let copy = || {
        let copied = migrate::create_writable(&folders.new).unwrap();
        copied.add_data_files(&folders.old, &folders.new).unwrap()
    };
    let failed = || {
        FolderError::NotSaved(StoreError::Write {
            path: "bootstrap.json".into(),
            source: std::io::Error::other("why"),
        })
    };
    let told = failed().after_undo(copy()).to_string();
    assert_eq!(told, failed().to_string());
    assert!(!folders.new.exists());

    let copied = copy();
    std::fs::write(folders.new.join("schema.json"), r#"{"version":2}"#).unwrap();
    let told = failed().after_undo(copied).to_string();
    let expected = format!(
        "{} Some copied files are still in the new folder.",
        failed()
    );
    assert_eq!(told, expected);
    assert!(folders.new.join("settings.json").exists());
}
