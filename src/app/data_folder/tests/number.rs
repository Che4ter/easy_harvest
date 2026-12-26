//! The number that a folder gets when it comes into use, and one that is too high.

use super::*;
use crate::app::drawn::{click, shown};
use crate::app::harvest_stub::{NOBODY, connected, run};
use crate::app::{Page, SchemaMsg};

/// [`files`] without the number that every folder in use gets, which has to be there.
pub(super) fn data(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut found = files(dir);
    let all = found.len();
    found.retain(|(path, _)| *path != dir.join(schema::FILE_NAME));
    assert_eq!(found.len() + 1, all, "no number in {}", dir.display());
    found
}

#[test]
fn an_empty_folder_gets_a_copy_and_the_pointer() {
    let folders = folders();
    let changed = change(&folders, &folders.new.display().to_string()).unwrap();
    assert!(matches!(changed, Change::Copied));
    let copied = data(&folders.new);
    assert_eq!(copied.len(), 2);
    for ((new, copy), (old, original)) in copied.iter().zip(files(&folders.old)) {
        assert_eq!(new.file_name(), old.file_name());
        assert_eq!(*copy, original);
    }
    assert!(pointer(&folders).unwrap().contains("new"));
}

#[test]
fn a_folder_with_data_is_taken_over_and_not_written() {
    let folders = folders();
    settings_file::save(&settings(&folders.new, "2", 20.0)).unwrap();
    add_template(&folders.new, "theirs");
    let before = files(&folders.new);
    let changed = change(&folders, &folders.new.display().to_string()).unwrap();
    let Change::Adopted(Some(found)) = changed else {
        panic!("not taken over");
    };
    assert_eq!(
        (found.account_id.as_str(), found.total_weekly_hours),
        ("2", 20.0)
    );
    assert_eq!(data(&folders.new), before);
}

#[test]
fn a_folder_of_a_newer_version_is_refused() {
    let folders = folders();
    settings_file::save(&settings(&folders.new, "2", 20.0)).unwrap();
    std::fs::write(folders.new.join(schema::FILE_NAME), r#"{"version":2}"#).unwrap();
    let before = files(&folders.new);
    let error = change(&folders, &folders.new.display().to_string()).err();
    let told = format!("{TOO_OLD} The data folder was not changed.");
    assert_eq!(error, Some(told));
    assert_eq!((files(&folders.new), pointer(&folders)), (before, None));
}

/// An app with the settings page open and the new folder in the field, which holds the data of
/// another computer and a number that is damaged.
fn with_damaged_number(folders: &Folders) -> EasyHarvest {
    settings_file::save(&settings(&folders.new, "1", 20.0)).unwrap();
    std::fs::write(folders.new.join(schema::FILE_NAME), "").unwrap();
    let mut app = connected(&folders.old, NOBODY);
    app.settings = settings(&folders.old, "1", 41.0);
    app.setup.pointer.clone_from(&folders.pointer);
    app.page = Page::Settings;
    app
}

async fn apply(app: &mut EasyHarvest, dir: &Path) {
    let typed = SettingsMsg::DataDirChanged(dir.display().to_string());
    run(app, Message::Settings(typed)).await;
    run(app, Message::Settings(SettingsMsg::SaveDataDir)).await;
}

async fn has(app: &EasyHarvest, wanted: &str) -> bool {
    shown(app).await.iter().any(|text| text.contains(wanted))
}

const ANYWAY: &str = "Use this folder anyway";

#[tokio::test]
async fn a_folder_with_a_damaged_number_is_used_after_a_question() {
    let folders = folders();
    let mut app = with_damaged_number(&folders);
    assert!(!has(&app, ANYWAY).await);
    let before = files(&folders.new);
    apply(&mut app, &folders.new).await;
    let banner = app.notices.text().unwrap();
    assert!(banner.contains("schema.json"), "{banner}");
    assert!(!banner.contains("Update the app"), "{banner}");
    assert!(
        banner.ends_with("The data folder was not changed."),
        "{banner}"
    );
    // Without the question nothing is used.
    run(&mut app, Message::Schema(SchemaMsg::Use)).await;
    click(&mut app, ANYWAY).await;
    click(&mut app, "Cancel").await;
    click(&mut app, ANYWAY).await;
    assert!(has(&app, "Use it anyway? If a newer version").await);
    assert_eq!((files(&folders.new), pointer(&folders)), (before, None));
    assert_eq!(app.settings.data_dir, folders.old);

    run(&mut app, Message::Schema(SchemaMsg::Use)).await;
    assert_eq!(app.settings.data_dir, folders.new);
    assert_eq!(app.settings.total_weekly_hours, 20.0);
    assert_eq!(app.setup.schema.problem(), None);
    assert!(!has(&app, ANYWAY).await);
    assert!(pointer(&folders).unwrap().contains("new"));
    assert_eq!(schema::read(&folders.new).unwrap(), FolderSchema::Current);
    let copy = std::fs::read(folders.new.join("schema.json.corrupt")).unwrap();
    assert_eq!(copy, b"");
}

#[tokio::test]
async fn a_folder_with_a_damaged_number_can_be_tried_again() {
    let folders = folders();
    let mut app = with_damaged_number(&folders);
    apply(&mut app, &folders.new).await;
    // Another path is another folder.
    let typed = SettingsMsg::DataDirChanged("/portal".into());
    run(&mut app, Message::Settings(typed)).await;
    assert!(!has(&app, ANYWAY).await);
    apply(&mut app, &folders.new).await;
    std::fs::write(folders.new.join(schema::FILE_NAME), r#"{"version":1}"#).unwrap();
    assert!(has(&app, "Try again").await);
    run(&mut app, Message::Schema(SchemaMsg::TryAgain)).await;
    assert_eq!(app.settings.data_dir, folders.new);
    assert!(!app.notices.text().unwrap_or_default().contains("folder"));
    assert!(!folders.new.join("schema.json.corrupt").exists());
}

/// The user has said it about a number that nobody can read, not about this one.
#[tokio::test]
async fn a_newer_number_that_comes_during_the_question_is_refused() {
    let folders = folders();
    let mut app = with_damaged_number(&folders);
    apply(&mut app, &folders.new).await;
    run(&mut app, Message::Schema(SchemaMsg::AskToUse)).await;
    std::fs::write(folders.new.join(schema::FILE_NAME), r#"{"version":2}"#).unwrap();
    let before = files(&folders.new);
    run(&mut app, Message::Schema(SchemaMsg::Use)).await;
    let banner = app.notices.text().unwrap();
    assert!(banner.starts_with(TOO_OLD), "{banner}");
    assert_eq!((files(&folders.new), pointer(&folders)), (before, None));
    assert!(!has(&app, ANYWAY).await);
}

/// The same field is on the first page of the setup, on the way back from a log out.
#[tokio::test]
async fn a_damaged_number_is_asked_about_after_a_log_out_too() {
    let folders = folders();
    let mut app = with_damaged_number(&folders);
    app.setup.step = Some(SetupStep::Folder);
    let typed = SettingsMsg::DataDirChanged(folders.new.display().to_string());
    run(&mut app, Message::Settings(typed)).await;
    run(&mut app, Message::Setup(SetupMsg::Next)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert!(has(&app, "Try again").await);
    click(&mut app, ANYWAY).await;
    run(&mut app, Message::Schema(SchemaMsg::Use)).await;
    assert_eq!(app.settings.data_dir, folders.new);
    assert_ne!(app.setup.step, Some(SetupStep::Folder));
    assert_eq!(schema::read(&folders.new).unwrap(), FolderSchema::Current);
}

/// What was found and said is about the folder that was in the field before.
#[tokio::test]
async fn a_folder_from_the_dialog_is_not_the_one_with_the_damaged_number() {
    for is_asking in [false, true] {
        let folders = folders();
        let mut app = with_damaged_number(&folders);
        apply(&mut app, &folders.new).await;
        if is_asking {
            click(&mut app, ANYWAY).await;
        }
        let other = folders.new.with_file_name("other");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join(schema::FILE_NAME), "cake").unwrap();
        let before = files(&other);
        let picked = SettingsMsg::DataDirPicked(Some(other.clone()));
        run(&mut app, Message::Settings(picked)).await;
        assert!(!has(&app, "nyway").await && has(&app, "Apply").await);
        run(&mut app, Message::Schema(SchemaMsg::Use)).await;
        assert_eq!((files(&other), pointer(&folders)), (before, None));
        assert_eq!(app.settings.data_dir, folders.old);
    }
}
