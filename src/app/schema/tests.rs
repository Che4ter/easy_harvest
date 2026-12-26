//! A higher number that arrives while the app runs: at the next look and at the next save.

use super::*;
use crate::app::drawn::shown;
use crate::app::harvest_stub::{
    NOBODY, Request, client, connected, entry_json, entry_msg, finish, stub,
};
use crate::app::leaving::tests::exits;
use crate::app::{
    AdjustmentMsg, Clock, EntryMsg, NavMsg, Page, PensumMsg, Person, SettingsMsg, UpdateSchedule,
};
use easy_harvest_core::state::work_day::{DayEnd, WorkDay};
use easy_harvest_core::time::{Date, Timestamp};
use easy_harvest_update::release::Channel;

const NEWER: &str = r#"{"version":2}"#;

fn arrives(dir: &Path, text: &str) {
    std::fs::write(dir.join(schema::FILE_NAME), text).unwrap();
}

/// As before the number: the folder has no `employment.json` either.
fn goes_again(dir: &Path) {
    std::fs::remove_file(dir.join(schema::FILE_NAME)).unwrap();
}

/// An app in use with its window open; nobody is asked for updates.
fn in_use(dir: &Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.update_schedule = UpdateSchedule::of(None, &app.settings, app.now_stamp);
    app.window.visible = true;
    app
}

fn send(app: &mut EasyHarvest, message: Message) -> Task<Message> {
    app.update(message)
}

fn names(dir: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(dir).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn is_closed(app: &EasyHarvest) -> bool {
    app.setup.schema.problem().is_some()
}

/// What a look has found, as it comes back.
fn looked(app: &mut EasyHarvest) {
    drop(send(app, Message::Schema(SchemaMsg::TryAgain)));
    let found = FolderProblem::in_folder(&app.settings.data_dir);
    drop(send(app, Message::Schema(SchemaMsg::Looked(found))));
}

#[tokio::test]
async fn a_newer_number_that_arrives_stops_the_open_app() {
    let next_day = Timestamp::from_unix_seconds(1_736_942_400 + 24 * 60 * 60).unwrap();
    let new_year = Date::new(2025, 1, 1).unwrap();
    let looks = [
        (Message::Nav(NavMsg::PageChanged(Page::Vacation)), None),
        // Another day can be in another month file.
        (Message::Nav(NavMsg::DatePrev), None),
        (Message::Nav(NavMsg::DateNext), None),
        (Message::Nav(NavMsg::DateToday), None),
        (Message::Nav(NavMsg::DatePickerSelect(new_year)), None),
        (Message::TrayToggle, None),
        (Message::WorkDay(WorkDayMsg::Tick), Some(next_day)),
        // A save.
        (Message::WorkDay(WorkDayMsg::Start), None),
    ];
    for (message, at) in looks {
        let dir = tempfile::tempdir().unwrap();
        let mut app = in_use(dir.path());
        drop(send(&mut app, entry_msg(EntryMsg::ShowForm)));
        let typed = EntryMsg::NotesChanged("Are you still there?".into());
        drop(send(&mut app, entry_msg(typed)));
        arrives(dir.path(), NEWER);
        let before = names(dir.path());
        if let Some(at) = at {
            app.clock = Clock::Fixed(at);
        }
        drop(send(&mut app, message.clone()));
        assert!(app.is_too_old(), "{message:?}");
        assert!(app.client.is_none(), "{message:?} can ask Harvest");
        let texts = shown(&app).await;
        assert!(texts.iter().any(|text| text == TOO_OLD_TITLE), "{texts:?}");
        assert_eq!(app.notices.text(), None, "a red line too");
        assert_eq!(names(dir.path()), before, "{message:?}");

        // What was typed is there again when the folder can be used.
        arrives(dir.path(), r#"{"version":1}"#);
        looked(&mut app);
        assert!(!is_closed(&app) && app.client.is_some());
        let form = app.entry_form.as_ref().unwrap();
        assert_eq!(form.notes_input, "Are you still there?");
    }
}

/// They show no other day yet, so the folder is not read for them.
#[test]
fn the_calendar_does_not_look_into_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    arrives(dir.path(), NEWER);
    for msg in [
        NavMsg::DatePickerToggle,
        NavMsg::DatePickerMonthPrev,
        NavMsg::DatePickerMonthNext,
    ] {
        drop(send(&mut app, Message::Nav(msg.clone())));
        assert!(!is_closed(&app), "{msg:?}");
    }
    drop(send(&mut app, Message::Nav(NavMsg::DateNext)));
    assert!(is_closed(&app));
}

/// Each way to save that has code of its own.
#[test]
fn every_refused_save_leads_to_the_page() {
    let adjust = |msg| Message::Adjustment(Person::Own, msg);
    let saves: [(&str, Vec<Message>); 4] = [
        ("work day", vec![Message::WorkDay(WorkDayMsg::Start)]),
        ("settings", vec![Message::TestVersionsToggled(true)]),
        (
            "store",
            vec![
                adjust(AdjustmentMsg::Open),
                adjust(AdjustmentMsg::DateChanged("15.01.2025".into())),
                adjust(AdjustmentMsg::HoursChanged("1".into())),
                adjust(AdjustmentMsg::ReasonChanged("cake".into())),
                adjust(AdjustmentMsg::Save),
            ],
        ),
        ("cache", vec![Message::Settings(SettingsMsg::Disconnect)]),
    ];
    for (what, messages) in saves {
        for (text, problem) in [
            (NEWER, FolderProblem::TooOld),
            ("cake", FolderProblem::Damaged),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = in_use(dir.path());
            arrives(dir.path(), text);
            for message in messages.clone() {
                drop(send(&mut app, message));
            }
            assert_eq!(app.setup.schema.problem(), Some(&problem), "{what}");
            assert_eq!(app.setup.schema.refused_text(), Some(NOT_SAVED), "{what}");
            assert_eq!(names(dir.path()), [schema::FILE_NAME], "{what}");
            // The page goes, and what it has said stays known.
            goes_again(dir.path());
            looked(&mut app);
            assert_eq!(app.notices.text().as_deref(), Some(NOT_SAVED), "{what}");
        }
    }
}

/// A work day that runs over midnight meanwhile is split when the folder can be used again.
#[test]
fn midnight_waits_for_the_folder() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Start)));
    let day = app.current_date;
    arrives(dir.path(), NEWER);
    let next_noon = Timestamp::from_unix_seconds(1_736_942_400 + 24 * 60 * 60).unwrap();
    app.clock = Clock::Fixed(next_noon);
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Tick)));
    assert!(app.is_too_old());
    let end = |app: &EasyHarvest| app.work_day_store.get(day).and_then(WorkDay::day_end);
    assert_eq!(end(&app), None);
    goes_again(dir.path());
    looked(&mut app);
    assert_eq!(end(&app).map(DayEnd::hh_mm).as_deref(), Some("24:00"));
    assert_eq!(app.notices.text(), None);
}

/// What the app saves by itself is no change of the user.
#[test]
fn a_refused_save_of_the_app_blames_no_change() {
    for (whose, told) in [
        (vec![Changer::App], None),
        (vec![Changer::User], Some(NOT_SAVED)),
        (vec![Changer::User, Changer::App], Some(NOT_SAVED)),
        (vec![Changer::App, Changer::User], Some(NOT_SAVED)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = in_use(dir.path());
        let refused = StoreError::NewerFolder { found: 2 };
        for whose in whose {
            app.notices.note_refusal(&refused, whose);
        }
        drop(send(&mut app, Message::TabPressed { shift: false }));
        assert!(app.is_too_old());
        assert_eq!(app.setup.schema.refused_text(), told);
    }
}

/// An app whose work day ran over midnight while its times were edited, so that it is split only with
/// the next message. The number has come since.
fn before_the_split(dir: &Path, is_edit_open: bool) -> EasyHarvest {
    let mut app = in_use(dir);
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Start)));
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::EditStart)));
    let next_day = Timestamp::from_unix_seconds(1_736_942_400 + 24 * 60 * 60).unwrap();
    app.clock = Clock::Fixed(next_day);
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Tick)));
    if !is_edit_open {
        drop(send(&mut app, Message::WorkDay(WorkDayMsg::EditCancel)));
    }
    assert!(!is_closed(&app));
    arrives(dir, NEWER);
    app
}

#[test]
fn a_refused_split_at_midnight_blames_no_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = before_the_split(dir.path(), false);
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Tick)));
    assert!(app.is_too_old());
    assert_eq!(app.setup.schema.refused_text(), None);
}

/// Without the split there is nothing to end today, so only its refusal is left to tell.
#[test]
fn a_split_that_is_refused_during_an_end_is_a_change_of_the_user() {
    for is_edit_open in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = before_the_split(dir.path(), is_edit_open);
        app.window.visible = false;
        drop(send(&mut app, Message::WorkDay(WorkDayMsg::End)));
        assert!(app.is_too_old());
        let told = app.setup.schema.refused_text();
        assert_eq!(told, Some(NOT_SAVED), "edit open: {is_edit_open}");
        assert!(!exits(send(&mut app, Message::QuitApp)));
    }
}

#[test]
fn a_refused_pensum_is_a_change_of_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    app.start_with_loaded_facts();
    arrives(dir.path(), NEWER);
    for msg in [
        PensumMsg::AddOpen(Person::Own),
        PensumMsg::DateChanged("01.02.2025".into()),
        PensumMsg::PercentageChanged("60".into()),
        PensumMsg::Save,
    ] {
        assert!(!is_closed(&app));
        drop(send(&mut app, Message::Pensum(msg)));
    }
    assert!(app.is_too_old());
    assert_eq!(app.setup.schema.refused_text(), Some(NOT_SAVED));
}

/// Nobody has changed anything: there is nothing to tell but the page.
#[test]
fn a_look_after_the_tasks_have_loaded_blames_no_change() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    arrives(dir.path(), NEWER);
    let loaded = entry_msg(EntryMsg::AssignmentsLoaded(Ok(Vec::new())));
    drop(send(&mut app, loaded));
    assert!(app.is_too_old());
    assert_eq!(app.setup.schema.refused_text(), None);
    assert!(exits(send(&mut app, Message::QuitApp)));
}

/// The user behind a closed window would never learn of it.
#[test]
fn an_end_that_cannot_be_saved_keeps_the_app_from_quitting_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Start)));
    app.window.visible = false;
    arrives(dir.path(), NEWER);
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::End)));
    assert!(is_closed(&app));
    assert!(!exits(send(&mut app, Message::QuitApp)));
    assert_eq!(app.setup.schema.refused_text(), Some(NOT_SAVED_QUIT));
    assert!(exits(send(&mut app, Message::QuitApp)));
}

#[test]
fn the_page_finds_a_test_version_on_the_stable_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    assert_eq!(app.channel(), Channel::Stable);
    let settings = app.settings.update_channel;
    arrives(dir.path(), NEWER);
    drop(send(&mut app, Message::TrayToggle));
    assert_eq!(app.channel(), Channel::Test);
    assert_eq!(app.settings.update_channel, settings);
    arrives(dir.path(), r#"{"version":1}"#);
    looked(&mut app);
    assert_eq!(app.channel(), Channel::Stable);
}

/// A sync program holds the file for a moment.
#[test]
fn a_locked_number_fails_the_save_and_shows_no_page() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    // Not a file that can be read, whoever runs the test.
    std::fs::create_dir(dir.path().join(schema::FILE_NAME)).unwrap();
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Start)));
    assert!(!is_closed(&app));
    assert!(app.notices.text().is_some());
    assert_eq!(names(dir.path()), [schema::FILE_NAME]);
    std::fs::remove_dir(dir.path().join(schema::FILE_NAME)).unwrap();
    drop(send(&mut app, Message::WorkDay(WorkDayMsg::Start)));
    assert!(dir.path().join("work_days").exists());
}

/// A correction of bookings under way goes on, but starts nothing else.
#[test]
fn what_the_user_does_on_a_page_that_is_not_shown_does_not_count() {
    let is_for_page = |message: Message| message.is_for_schema_page();
    assert!(!is_for_page(Message::Pensum(PensumMsg::Save)));
    assert!(!is_for_page(Message::LoadProfile));
    assert!(is_for_page(Message::QuitApp));
    assert!(is_for_page(Message::StartUpdate));
}

/// The favorites are saved right before the request, which goes out all the same.
#[tokio::test]
async fn an_entry_on_its_way_is_not_called_unsaved() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (201, entry_json(7, "2025-01-15", 1.0, 1, false)));
    let mut app = in_use(dir.path());
    app.client = Some(client(&url));
    for msg in [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged("1".into()),
    ] {
        drop(send(&mut app, entry_msg(msg)));
    }
    arrives(dir.path(), NEWER);
    let sending = send(&mut app, entry_msg(EntryMsg::Submit));
    assert!(app.is_too_old());
    assert_eq!(app.setup.schema.refused_text(), None);
    let texts = shown(&app).await;
    assert!(
        !texts.iter().any(|text| text.contains("not saved")),
        "{texts:?}"
    );
    finish(&mut app, sending).await;
    let lines: Vec<_> = log.all().iter().map(Request::line).collect();
    assert_eq!(lines, ["POST /time_entries"]);
    assert_eq!(app.setup.schema.refused_text(), None);
}

/// Another file can be too new for this version in the same words as a number that is damaged.
#[test]
fn a_line_about_another_file_stays_when_the_page_comes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = in_use(dir.path());
    std::fs::write(dir.path().join("templates.json"), "[1]").unwrap();
    app.reload_stores_from(dir.path());
    let about_templates = app.notices.text().unwrap();
    arrives(dir.path(), "cake");
    drop(send(&mut app, Message::TestVersionsToggled(true)));
    assert_eq!(app.setup.schema.problem(), Some(&FolderProblem::Damaged));
    assert_eq!(app.notices.text(), Some(about_templates));
}

/// Only what the refused save has told goes, also when it comes from what a start has read.
#[test]
fn an_earlier_line_in_the_same_words_stays() {
    let refused = StoreError::NotUnderstood {
        path: schema::FILE_NAME.into(),
    };
    let earlier = format!("Failed to save templates: {refused}");
    let line = format!("Failed to save settings: {refused}");
    let mut read = Notices::default();
    read.note_refusal(&refused, Changer::App);
    read.add(Topic::SettingsSave, line.clone());
    for is_at_start in [false, true] {
        let mut notices = Notices::default();
        notices.add(Topic::Templates, earlier.clone());
        if is_at_start {
            notices.append(read.clone());
        } else {
            notices.note_refusal(&refused, Changer::User);
            notices.add(Topic::SettingsSave, line.clone());
        }
        let whose = if is_at_start {
            Changer::App
        } else {
            Changer::User
        };
        assert_eq!(
            notices.take_refusal(),
            Some((FolderProblem::Damaged, whose))
        );
        assert_eq!(notices.text().as_ref(), Some(&earlier));
        // A load can find another file that is too new right after it.
        let about_load = format!("favorites.json could not be read ({refused})");
        notices.note_refusal(&refused, Changer::App);
        notices.add(Topic::Files, about_load.clone());
        notices.take_refusal();
        assert!(notices.is_told(Topic::Files, &about_load));
    }
}
