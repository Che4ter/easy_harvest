//! A data folder whose files a newer version has changed: at the start, on the first page of the
//! setup, and once the app was updated. And the number that every folder in use gets.

use super::second_computer::{FACTS, first_computer};
use super::*;
use crate::app::{SchemaMsg, UpdateSchedule};

const NUMBER: &str = "schema.json";
const TITLE: &str = "Update Easy Harvest first";
const TEXT: &str = "A newer version on another computer has changed the files in this folder. Update the app on this computer, then go on.";

fn write_number(dir: &Path, text: &str) {
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join(NUMBER), text).unwrap();
}

/// The app after a start in `dir`. It looks for no update: these tests ask nobody outside.
fn begin(computer: &Computer, dir: &Path) -> EasyHarvest {
    let mut app = computer.begin(dir, true);
    app.update_schedule = UpdateSchedule::of(None, &app.settings, app.now_stamp);
    app
}

async fn press(app: &mut EasyHarvest, msg: SchemaMsg) {
    run(app, Message::Schema(msg)).await;
}

/// Everything a user, the clock and Harvest can send without the page.
fn attempts() -> Vec<Message> {
    let mut attempts: Vec<_> = [Page::Day, Page::Vacation, Page::Settings, Page::Team]
        .map(|page| Message::Nav(NavMsg::PageChanged(page)))
        .into();
    attempts.extend([
        Message::LoadProfile,
        Message::WorkDay(WorkDayMsg::Tick),
        Message::WorkDay(WorkDayMsg::Start),
        Message::WorkDay(WorkDayMsg::End),
        Message::Setup(SetupMsg::Finish),
        Message::Settings(SettingsMsg::Disconnect),
        Message::TrayToggle,
        Message::TrayMenuRefreshed,
    ]);
    attempts
}

#[tokio::test]
async fn an_app_that_is_too_old_shows_one_page_and_writes_nothing() {
    let first = first_computer().await;
    write_number(first.path(), r#"{"version":2}"#);
    let before = files(first.path());
    let computer = Computer::new().connected();
    let mut app = begin(&computer, first.path());
    for message in attempts() {
        run(&mut app, message.clone()).await;
        for text in [TITLE, TEXT, "All releases", "Choose another folder"] {
            assert_shown(&app, text).await;
        }
        assert_tabs(&app, false).await;
        assert_eq!(files(first.path()), before, "{message:?}");
    }
    assert_eq!(computer.log.all().len(), 0, "Harvest was asked");
}

#[tokio::test]
async fn after_the_update_the_same_folder_opens_as_before() {
    let first = first_computer().await;
    write_number(first.path(), r#"{"version":2}"#);
    let computer = Computer::new().connected();
    let mut app = begin(&computer, first.path());
    press(&mut app, SchemaMsg::TryAgain).await;
    assert_shown(&app, TITLE).await;
    // For the newer version the number is the right one, as 1 is for this one.
    write_number(first.path(), r#"{"version":1}"#);
    let before = files(first.path());
    press(&mut app, SchemaMsg::TryAgain).await;
    assert_not_shown(&app, TITLE).await;
    assert_tabs(&app, true).await;
    assert_eq!(app.first_work_day(Person::Own), Some(d(2020, 7, 1)));
    assert_eq!(app.known_pensum(Person::Own).share(), 0.6);
    for name in [NUMBER, FACTS] {
        assert_eq!(files(first.path())[name], before[name]);
    }
}

#[tokio::test]
async fn a_folder_of_a_newer_version_cannot_be_chosen_in_the_setup() {
    let first = first_computer().await;
    write_number(first.path(), r#"{"version":2}"#);
    let before = files(first.path());
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_shown(&app, TEXT).await;
    assert_eq!((files(first.path()), computer.pointer()), (before, None));
}

#[tokio::test]
async fn another_folder_can_be_chosen_from_the_page_or_not() {
    let first = first_computer().await;
    let newer = tempfile::tempdir().unwrap();
    write_number(newer.path(), r#"{"version":2}"#);
    let before = files(newer.path());
    let computer = Computer::new().connected();
    let mut app = begin(&computer, newer.path());
    press(&mut app, SchemaMsg::ChooseFolder).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_not_shown(&app, TITLE).await;
    click(&mut app, "Back").await;
    assert_shown(&app, TITLE).await;

    press(&mut app, SchemaMsg::ChooseFolder).await;
    choose(&mut app, first.path()).await;
    assert_not_shown(&app, TITLE).await;
    assert_ne!(app.setup.step, Some(SetupStep::Folder), "{:?}", app.setup);
    assert_eq!(app.settings.data_dir, first.path());
    assert_eq!(files(newer.path()), before);
}

/// The number has arrived in the folder of an app in use. Nothing it holds goes along.
#[tokio::test]
async fn an_app_in_use_can_go_on_in_another_folder() {
    let first = first_computer().await;
    let used = first_computer().await;
    let computer = Computer::new().connected();
    let mut app = begin(&computer, used.path());
    write_number(used.path(), r#"{"version":2}"#);
    let before = files(used.path());
    run(&mut app, Message::TrayToggle).await;
    assert_shown(&app, TITLE).await;
    press(&mut app, SchemaMsg::ChooseFolder).await;
    choose(&mut app, first.path()).await;
    assert_eq!(app.settings.data_dir, first.path());
    assert_eq!(app.first_work_day(Person::Own), Some(d(2020, 7, 1)));
    assert_eq!(app.setup.schema.problem(), None);
    assert_eq!(files(used.path()), before);
}

#[tokio::test]
async fn a_damaged_number_can_be_replaced_after_a_question() {
    let first = first_computer().await;
    write_number(first.path(), "the cake is a lie");
    let before = files(first.path());
    let computer = Computer::new().connected();
    let mut app = begin(&computer, first.path());
    // Without the question nothing is replaced.
    press(&mut app, SchemaMsg::Use).await;
    press(&mut app, SchemaMsg::TryAgain).await;
    click(&mut app, "Use this folder anyway").await;
    click(&mut app, "Cancel").await;
    assert_shown(&app, "Use this folder anyway").await;
    assert_eq!(files(first.path()), before);

    click(&mut app, "Use this folder anyway").await;
    click(&mut app, "Confirm").await;
    assert_tabs(&app, true).await;
    let after = files(first.path());
    assert_eq!(after["schema.json.corrupt"], before[NUMBER]);
    let number: serde_json::Value = serde_json::from_str(&after[NUMBER]).unwrap();
    assert_eq!(number["version"], 1);
}

/// A drive that does not answer at the start is no empty folder.
#[tokio::test]
async fn a_number_that_cannot_be_read_at_the_start_can_be_tried_again() {
    let first = first_computer().await;
    let number = first.path().join(NUMBER);
    std::fs::remove_file(&number).unwrap();
    std::fs::create_dir(&number).unwrap();
    let before = files(first.path());
    let computer = Computer::new().connected();
    let mut app = begin(&computer, first.path());
    for message in attempts() {
        run(&mut app, message).await;
        assert_shown(&app, "This folder cannot be read").await;
    }
    assert_eq!(files(first.path()), before);
    std::fs::remove_dir(&number).unwrap();
    press(&mut app, SchemaMsg::TryAgain).await;
    assert_tabs(&app, true).await;
    assert_eq!(app.first_work_day(Person::Own), Some(d(2020, 7, 1)));
}

/// A folder that is only looked at gets nothing, one that is set up its number at the end.
#[tokio::test]
async fn the_setup_writes_the_number_with_its_last_button() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    assert_eq!(files(&dir), BTreeMap::new());
    finish_from(&mut app, "01.07.2026").await;
    assert_eq!((app.setup.error.clone(), app.setup.step), (None, None));
    assert!(files(&dir).contains_key(NUMBER));
}

#[tokio::test]
async fn a_folder_with_facts_and_without_a_number_is_only_read() {
    let first = first_computer().await;
    std::fs::remove_file(first.path().join(NUMBER)).unwrap();
    let before = files(first.path());
    let app = Computer::new().connected().begin(first.path(), true);
    assert_eq!(app.notices.text(), None);
    assert_eq!(files(first.path()), before);
}

const DAMAGED: &str =
    "The file schema.json in this folder says which version the files are for, but it is damaged.";

async fn assert_says_damaged(app: &EasyHarvest) {
    let texts = page(app).await;
    assert!(
        texts.iter().any(|text| text.starts_with(DAMAGED)),
        "{texts:?}"
    );
    assert!(
        !texts.iter().any(|text| text.contains("newer version of")),
        "{texts:?}"
    );
}

/// On a new computer with a folder that was synced badly. The number is written with the rest.
#[tokio::test]
async fn a_folder_with_a_damaged_number_can_be_chosen_after_a_question() {
    let first = first_computer().await;
    write_number(first.path(), "");
    let before = files(first.path());
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_says_damaged(&app).await;
    assert_not_shown(&app, "Continue").await;
    // Without the question nothing happens, and a look by the clock does not close it.
    press(&mut app, SchemaMsg::Use).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    click(&mut app, "Use this folder anyway").await;
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    click(&mut app, "Cancel").await;
    click(&mut app, "Use this folder anyway").await;
    assert_shown(
        &app,
        "Use it anyway? If a newer version uses this folder too, this one can damage its files.",
    )
    .await;
    assert_eq!(computer.pointer(), None);
    press(&mut app, SchemaMsg::Use).await;
    assert_eq!(
        (app.setup.step, app.setup.reason),
        (Some(SetupStep::Connect), SetupReason::SecondComputer)
    );
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_eq!(files(first.path()), before, "a look has written");

    send(&mut app, SetupMsg::Next).await;
    assert_eq!((app.setup.step, app.setup.error.clone()), (None, None));
    assert_eq!(app.first_work_day(Person::Own), Some(d(2020, 7, 1)));
    assert_eq!(app.notices.text(), None);
    let after = files(first.path());
    assert_eq!(after["schema.json.corrupt"], "");
    let number: serde_json::Value = serde_json::from_str(&after[NUMBER]).unwrap();
    assert_eq!(number["version"], 1);
}

/// The file has come whole meanwhile.
#[tokio::test]
async fn a_folder_with_a_damaged_number_can_be_tried_again() {
    let first = first_computer().await;
    let whole = files(first.path())[NUMBER].clone();
    write_number(first.path(), "{");
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    click(&mut app, "Use this folder anyway").await;
    click(&mut app, "Cancel").await;
    assert_shown(&app, "Try again").await;
    write_number(first.path(), &whole);
    press(&mut app, SchemaMsg::TryAgain).await;
    assert_shown(&app, texts::SET_UP).await;
    assert_not_shown(&app, "Use this folder anyway").await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.reason, SetupReason::SecondComputer);
    assert_eq!(files(first.path())[NUMBER], whole);
}

/// Work days, but no settings: the user sets the folder up, and its number is the first thing
/// that is written.
#[tokio::test]
async fn a_damaged_number_is_replaced_with_the_first_save_of_the_setup() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir_all(dir.join("work_days")).unwrap();
    write_number(&dir, "cake");
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, &dir).await;
    assert_says_damaged(&app).await;
    press(&mut app, SchemaMsg::AskToUse).await;
    press(&mut app, SchemaMsg::Use).await;
    // As with any folder that has no settings.
    assert_shown(&app, texts::STILL_LOADING).await;
    send(&mut app, SetupMsg::SetUpAnew).await;
    connect(&mut app).await;
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_eq!(files(&dir)[NUMBER], "cake");
    finish_from(&mut app, "01.07.2026").await;
    assert_eq!((app.setup.error.clone(), app.setup.step), (None, None));
    let after = files(&dir);
    assert_eq!(after["schema.json.corrupt"], "cake");
    assert!(after[NUMBER].contains("\"version\": 1"), "{after:?}");
}

/// What was said about one folder does not count for the next one.
#[tokio::test]
async fn another_folder_with_a_damaged_number_is_asked_about_again() {
    let [first, second] = [first_computer().await, first_computer().await];
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    for dir in [first.path(), second.path()] {
        write_number(dir, "");
        choose(&mut app, dir).await;
        assert_eq!(app.setup.step, Some(SetupStep::Folder));
        assert_says_damaged(&app).await;
        press(&mut app, SchemaMsg::AskToUse).await;
        press(&mut app, SchemaMsg::Use).await;
        assert_eq!(app.setup.step, Some(SetupStep::Connect));
        send(&mut app, SetupMsg::Back).await;
    }
}

/// Nobody is taken over then, so the next start does it. A link that leads nowhere is no number, and
/// nothing can be written there.
#[cfg(unix)]
#[tokio::test]
async fn a_start_that_cannot_write_the_number_says_so() {
    let first = first_computer().await;
    let number = first.path().join(NUMBER);
    std::fs::remove_file(&number).unwrap();
    std::fs::remove_file(first.path().join("employment.json")).unwrap();
    let mut settings = settings_file::load(first.path()).0;
    settings.employment_since = None;
    settings_file::save(&settings).unwrap();
    std::os::unix::fs::symlink("/portal/schema.json", &number).unwrap();
    let app = Computer::new().connected().begin(first.path(), true);
    let told = app.notices.text().unwrap_or_default();
    assert!(told.starts_with("Failed to save "), "{told}");
    assert_eq!(told.lines().count(), 1, "{told}");
    assert!(!first.path().join("employment.json").exists());
    assert_eq!(settings_file::load(first.path()).0.employment_since, None);
    assert_tabs(&app, true).await;
}

/// Without a copy of the damaged file nothing takes its place.
#[tokio::test]
async fn a_damaged_number_that_cannot_be_replaced_keeps_the_last_page() {
    let first = first_computer().await;
    write_number(first.path(), "cake");
    for n in ["", "-2", "-3", "-4", "-5"] {
        let taken = format!("schema.json.corrupt{n}");
        std::fs::create_dir(first.path().join(taken)).unwrap();
    }
    let before = files(first.path());
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    press(&mut app, SchemaMsg::AskToUse).await;
    press(&mut app, SchemaMsg::Use).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    let error = app.setup.error.clone().unwrap_or_default();
    assert!(
        error.starts_with("Could not save in this folder: "),
        "{error}"
    );
    assert_eq!(files(first.path()), before);
}

/// The user has said it about a number that nobody can read. Once it was whole, the next damaged one
/// may stand for a higher one.
#[tokio::test]
async fn a_yes_to_a_damaged_number_ends_when_another_one_is_seen() {
    for seen in [r#"{"version":2}"#, r#"{"version":1}"#] {
        let first = first_computer().await;
        write_number(first.path(), "cake");
        let computer = Computer::new();
        let mut app = computer
            .start(&computer.root.path().join("default"), false)
            .await;
        choose(&mut app, first.path()).await;
        press(&mut app, SchemaMsg::AskToUse).await;
        press(&mut app, SchemaMsg::Use).await;
        connect(&mut app).await;
        // The same damaged number again changes nothing.
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        assert_eq!(app.setup.folder, Some(FolderState::SetUp));

        write_number(first.path(), seen);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        write_number(first.path(), "cake");
        let before = files(first.path());
        send(&mut app, SetupMsg::Next).await;
        assert_eq!(app.setup.step, Some(SetupStep::Check), "{seen}");
        assert_says_damaged(&app).await;
        assert_eq!(files(first.path()), before, "{seen}");
    }
}
