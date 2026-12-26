//! The page with the folder: files without settings, a folder that is gone or does not answer.

use super::second_computer::{HISTORY, SETTINGS, arrive, first_computer};
use super::*;

const LOADING: &str = "There are files of Easy Harvest in this folder, but no settings. OneDrive may still be loading: then wait, this page looks again by itself.";

/// Everything of the first computer but its settings, in the folder `Portal`.
async fn without_settings(computer: &Computer) -> (tempfile::TempDir, std::path::PathBuf) {
    let first = first_computer().await;
    let dir = computer.root.path().join("Portal");
    arrive(&first, &dir, &[HISTORY, "work_days/2026-11.json"]);
    (first, dir)
}

async fn started(computer: &Computer) -> EasyHarvest {
    let default = computer.root.path().join("default");
    computer.start(&default, false).await
}

fn tick() -> Message {
    Message::WorkDay(WorkDayMsg::Tick)
}

/// Neither the clock nor a second click counts as an answer.
#[tokio::test]
async fn a_folder_without_settings_is_waited_for() {
    let computer = Computer::new();
    let (first, dir) = without_settings(&computer).await;
    let before = files(&dir);
    // After a restart it is the same, also for somebody who has the token already.
    for is_chosen in [false, true] {
        let mut app = if is_chosen {
            computer.start(&dir, true).await
        } else {
            started(&computer).await
        };
        if !is_chosen {
            choose(&mut app, &dir).await;
        }
        for message in [
            tick(),
            Message::Setup(SetupMsg::Next),
            Message::Setup(SetupMsg::Next),
            Message::TrayToggle,
            tick(),
            Message::Setup(SetupMsg::Next),
        ] {
            let name = format!("{message:?}");
            run(&mut app, message).await;
            assert_eq!(app.setup.step, Some(SetupStep::Folder), "{name}");
            assert_shown(&app, LOADING).await;
            assert_shown(&app, "Set up anew").await;
        }
        let entered = enter_in(&app, &dir.display().to_string()).await;
        assert!(matches!(entered[..], [Message::Setup(SetupMsg::Next)]));
        assert_eq!(files(&dir), before);
        assert_eq!(computer.pointer(), None);
    }
    let mut app = computer.start(&dir, true).await;
    arrive(&first, &dir, &[]);
    run(&mut app, tick()).await;
    assert_shown(&app, texts::SET_UP).await;
    assert_not_shown(&app, "Set up anew").await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.reason, SetupReason::SecondComputer);
    assert_eq!(files(&dir), files(first.path()));
}

/// Its pensum stays, and what a later first work day takes out of the file is in the copy.
#[tokio::test]
async fn whoever_sets_up_anew_keeps_the_history() {
    let computer = Computer::new();
    let (first, dir) = without_settings(&computer).await;
    let before = files(&dir);
    let mut app = started(&computer).await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    for _ in 0..2 {
        run(&mut app, tick()).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
        assert_not_shown(&app, LOADING).await;
        assert_shown(&app, "Your pensum is 60 %, so you work 24.6 hours a week.").await;
    }
    assert_eq!(files(&dir), before);
    finish_from(&mut app, "01.01.2026").await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
    assert_eq!(settings_file::read(&dir).unwrap().work_percentage, 0.6);
    let now = files(&dir);
    let copy = "pensum_history.json.before-setup";
    assert_eq!(now.get(copy), files(first.path()).get(HISTORY));
    assert_eq!(now["work_days/2026-11.json"], "{}");
    let again = computer.begin(&dir, true);
    for app in [&app, &again] {
        assert_eq!(app.pensum_changed_outside(Person::Own), None);
        assert_eq!(app.pensum_today(Person::Own).share(), 0.6);
        assert_eq!(app.notices.text(), None);
    }
}

#[tokio::test]
async fn without_a_copy_the_history_stays_as_it_is() {
    let computer = Computer::new();
    let (_first, dir) = without_settings(&computer).await;
    for n in ["", "-2", "-3", "-4", "-5"] {
        let taken = format!("pensum_history.json.before-setup{n}");
        std::fs::create_dir(dir.join(taken)).unwrap();
    }
    let before = files(&dir);
    let mut app = started(&computer).await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    finish_from(&mut app, "01.01.2026").await;
    let error = app.setup.error.clone().unwrap_or_default();
    assert!(
        error.starts_with("Could not save in this folder: "),
        "{error}"
    );
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    // The number stays: other computers can have used it with these files meanwhile.
    let mut after = files(&dir);
    assert!(after.remove("schema.json").is_some());
    assert_eq!(after, before);
}

/// Whoever saw only work days does not know of it, and it is a sign that more is on its way.
#[tokio::test]
async fn a_history_that_arrives_after_set_up_anew_asks_again() {
    let computer = Computer::new();
    let (first, dir) = without_settings(&computer).await;
    std::fs::remove_file(dir.join(HISTORY)).unwrap();
    let mut app = started(&computer).await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    run(&mut app, tick()).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    arrive(&first, &dir, &[HISTORY]);
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_shown(&app, LOADING).await;
    assert!(!files(&dir).contains_key(SETTINGS));
    // Page 1 asks each time.
    send(&mut app, SetupMsg::SetUpAnew).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    send(&mut app, SetupMsg::Back).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
}

/// The folder may be empty only for the moment, so everybody sees which one it is.
#[tokio::test]
async fn a_setup_that_is_not_finished_begins_with_the_folder() {
    let computer = Computer::new().connected();
    let dir = computer.root.path().join("OneDrive").join("EasyHarvest");
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = computer.start(&dir, true).await;
    assert_eq!(step(&app), (Some(SetupStep::Folder), SetupReason::First));
    assert_eq!(app.settings_form.data_dir_input, dir.display().to_string());
    assert_shown(&app, texts::OTHER_COMPUTER).await;
    // The token is there.
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_shown(&app, "Connected as Chell Johnson, Aperture Science.").await;
}

#[test]
fn a_chosen_default_folder_that_is_gone_is_told() {
    let root = tempfile::tempdir().unwrap();
    let default = root.path().join("default");
    let found = |is_chosen| setup_start(&default, &default, is_chosen).unfinished;
    assert_eq!(found(Some(true)), Some(FolderState::NotThere));
    // Nobody has used it yet.
    assert_eq!(found(Some(false)), Some(FolderState::Empty));
}

/// At the very first start there is no default folder yet.
#[tokio::test]
async fn continue_creates_the_default_folder_of_somebody_new() {
    let computer = Computer::new();
    let default = computer.root.path().join("default");
    let mut app = started(&computer).await;
    app.settings_form.data_dir_input = default.display().to_string();
    run(&mut app, tick()).await;
    assert_eq!(app.setup.folder, Some(FolderState::Empty));
    assert!(!default.exists());
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
    assert!(default.is_dir());
}

#[tokio::test]
async fn a_folder_that_cannot_be_read_is_not_chosen() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir_all(dir.join(SETTINGS)).unwrap();
    let mut app = started(&computer).await;
    choose(&mut app, &dir).await;
    send(&mut app, SetupMsg::SetUpAnew).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    let texts = page(&app).await;
    let is_told = |text: &String| text.starts_with("This folder cannot be used now: ");
    assert!(texts.iter().any(is_told), "{texts:?}");
    assert_eq!(computer.pointer(), None);
}

#[tokio::test]
async fn the_folder_from_the_dialog_is_looked_at() {
    let computer = Computer::new();
    let first = first_computer().await;
    let mut app = started(&computer).await;
    let picked = SettingsMsg::DataDirPicked(Some(first.path().to_path_buf()));
    run(&mut app, Message::Settings(picked)).await;
    assert_shown(&app, texts::SET_UP).await;
}

#[tokio::test]
async fn the_autostart_of_this_computer_stays() {
    let first = first_computer().await;
    for is_second in [false, true] {
        let computer = Computer::new();
        let portal = computer.root.path().join("Portal");
        let dir = if is_second { first.path() } else { &portal };
        let mut app = started(&computer).await;
        app.settings.autostart = true;
        choose(&mut app, dir).await;
        assert!(app.settings.autostart, "{}", dir.display());
        connect(&mut app).await;
        assert!(app.settings.autostart, "{}", dir.display());
    }
}

// ── A drive that does not answer ─────────────────────────────────────────────

const NO_ANSWER: &str = "This folder does not answer. Check its drive or OneDrive, then try again.";

/// The path was typed just now, so nobody has looked there yet.
#[tokio::test]
async fn continue_does_not_stop_the_window_for_the_folder() {
    let computer = Computer::new();
    let mut app = started(&computer).await;
    let portal = computer.root.path().join("Portal");
    let typed = SettingsMsg::DataDirChanged(portal.display().to_string());
    run(&mut app, Message::Settings(typed)).await;
    let look = app.update(Message::Setup(SetupMsg::Next));
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_not_shown(&app, NO_ANSWER).await;
    send(&mut app, SetupMsg::Next).await;
    assert_shown(&app, NO_ANSWER).await;
    // Another folder is typed meanwhile, so nothing goes on with this one.
    let other = computer.root.path().join("Aperture");
    let typed = SettingsMsg::DataDirChanged(other.display().to_string());
    run(&mut app, Message::Settings(typed)).await;
    finish(&mut app, look).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_eq!(computer.pointer(), None);
    assert!(!portal.exists());
    // The clock does not press the button.
    run(&mut app, tick()).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert!(!other.exists());
    choose(&mut app, &portal).await;
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
}

/// Until it answers, no button waits for it: that would stop the whole window.
#[tokio::test]
async fn a_folder_that_does_not_answer_stops_only_the_buttons() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    let look = app.update(tick());
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_shown(&app, NO_ANSWER).await;
    finish(&mut app, look).await;
    assert_not_shown(&app, NO_ANSWER).await;

    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "12.5", "3").await;
    let look = app.update(tick());
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_shown(&app, NO_ANSWER).await;
    assert!(files(&dir).is_empty());
    finish(&mut app, look).await;
    assert_not_shown(&app, NO_ANSWER).await;

    for _ in 0..3 {
        send(&mut app, SetupMsg::Back).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    let look = app.update(tick());
    for _ in 0..2 {
        send(&mut app, SetupMsg::Next).await;
        assert_eq!(app.setup.step, Some(SetupStep::Folder));
    }
    assert_shown(&app, NO_ANSWER).await;
    // Another folder can be taken meanwhile, and the late answer is not about it.
    let other = computer.root.path().join("Aperture");
    let typed = SettingsMsg::DataDirChanged(other.display().to_string());
    run(&mut app, Message::Settings(typed)).await;
    finish(&mut app, look).await;
    assert_eq!(app.setup.folder, None);
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_eq!(app.settings.data_dir, other);
}

#[tokio::test]
async fn start_waits_for_a_folder_that_does_not_answer() {
    let computer = Computer::new();
    let first = first_computer().await;
    let mut app = started(&computer).await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    let look = app.update(tick());
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    finish(&mut app, look).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.page, Page::Day);
}

/// The click is not lost while the folder is looked at anyway: it goes on when the look answers.
#[tokio::test]
async fn continue_during_a_look_goes_on_when_the_folder_answers() {
    let computer = Computer::new();
    let mut app = started(&computer).await;
    let dir = computer.root.path().join("Portal");
    let typed = SettingsMsg::DataDirChanged(dir.display().to_string());
    run(&mut app, Message::Settings(typed)).await;
    let look = app.update(tick());
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    finish(&mut app, look).await;
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
    assert_eq!(app.settings.data_dir, dir);
}

// ── A folder that goes away ──────────────────────────────────────────────────

fn gone(dir: &Path) -> String {
    format!(
        "The folder {} is not available. Connect its drive or start OneDrive, or choose another folder.",
        dir.display()
    )
}

/// An empty folder in its place would hide the real one when the drive is back.
#[tokio::test]
async fn a_folder_that_goes_away_during_the_setup_is_not_created_again() {
    for was_there_at_the_start in [false, true] {
        let computer = Computer::new().connected();
        let dir = computer.root.path().join("Portal");
        let mut app = if was_there_at_the_start {
            std::fs::create_dir(&dir).unwrap();
            let mut app = computer.start(&dir, true).await;
            send(&mut app, SetupMsg::Next).await;
            app
        } else {
            let mut app = started(&computer).await;
            choose(&mut app, &dir).await;
            app
        };
        assert_eq!(app.setup.step, Some(SetupStep::Work));
        std::fs::remove_dir(&dir).unwrap();
        run(&mut app, tick()).await;
        // Every page says it.
        assert_shown(&app, &gone(&dir)).await;
        send(&mut app, SetupMsg::Back).await;
        assert_shown(&app, &gone(&dir)).await;
        for _ in 0..2 {
            send(&mut app, SetupMsg::Next).await;
            assert_eq!(app.setup.step, Some(SetupStep::Folder));
            assert_shown(&app, &gone(&dir)).await;
            assert!(!dir.exists());
        }
        // Typed by hand it is the same folder.
        choose(&mut app, &dir).await;
        assert_eq!(app.setup.step, Some(SetupStep::Folder));
        assert!(!dir.exists());
        std::fs::create_dir(&dir).unwrap();
        send(&mut app, SetupMsg::Next).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
    }
}
