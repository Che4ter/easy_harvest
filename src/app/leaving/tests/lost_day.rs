//! A change of the work day from the menu of the tray icon that is not saved while the window is
//! closed: nobody would know of it.

use super::*;
use crate::app::SchemaMsg;
use crate::app::harvest_stub::run;
use easy_harvest_core::time::Date;
use easy_harvest_store::schema::FILE_NAME;
use std::path::{Path, PathBuf};

const NOT_SAVED: &str = "Failed to save work day";
/// It is whole, but this version does not know its format.
const NEWER_MONTH: &str = "[1]";

fn month_file(dir: &Path) -> PathBuf {
    dir.join("work_days").join("2025-01.json")
}

/// An app with a work day that runs, and its month as text.
fn working(dir: &Path, is_open: bool) -> (EasyHarvest, String) {
    let mut app = connected(dir, NOBODY);
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    app.window.visible = is_open;
    app.window_id = is_open.then(window::Id::unique);
    let month = std::fs::read_to_string(month_file(dir)).unwrap();
    (app, month)
}

async fn has(app: &EasyHarvest, wanted: &str) -> bool {
    shown(app).await.iter().any(|text| text.contains(wanted))
}

/// Each way in which the month cannot be read, or not written.
fn break_month(dir: &Path, how: &str) {
    let file = month_file(dir);
    match how {
        "newer" => std::fs::write(file, NEWER_MONTH).unwrap(),
        "locked" => {
            std::fs::remove_file(&file).unwrap();
            std::fs::create_dir(file).unwrap();
        }
        "missing" => std::fs::remove_file(file).unwrap(),
        // It can be read, but nothing can be written in this folder.
        _ => std::fs::create_dir(dir.join(FILE_NAME)).unwrap(),
    }
}

fn mend_month(dir: &Path, how: &str, month: &str) {
    match how {
        "locked" => std::fs::remove_dir(month_file(dir)).unwrap(),
        "no write" => std::fs::remove_dir(dir.join(FILE_NAME)).unwrap(),
        _ => {}
    }
    std::fs::write(month_file(dir), month).unwrap();
}

/// The most likely form of a folder that is too new: its month has the newer format too.
#[tokio::test]
async fn an_end_in_a_newer_month_leads_to_the_page_and_holds_the_first_quit() {
    let (newer, end) = (r#"{"version":2}"#, WorkDayMsg::End);
    for (number, msg) in [
        (newer, end.clone()),
        ("cake", end),
        (newer, WorkDayMsg::EditSave),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, month) = working(dir.path(), false);
        send(&mut app, Message::WorkDay(WorkDayMsg::EditStart));
        std::fs::write(month_file(dir.path()), NEWER_MONTH).unwrap();
        std::fs::write(dir.path().join(FILE_NAME), number).unwrap();
        send(&mut app, Message::WorkDay(msg));
        assert!(app.setup.schema.problem().is_some());
        assert!(app.window_id.is_some(), "the window comes");
        assert!(has(&app, "Your last change was not saved.").await);
        assert_eq!(app.notices.text(), None, "the page says it");
        assert!(!exits(app.update(Message::QuitApp)));
        assert!(has(&app, QUIT_AGAIN).await);
        assert!(exits(app.update(Message::QuitApp)));

        std::fs::write(month_file(dir.path()), month).unwrap();
        std::fs::write(dir.path().join(FILE_NAME), r#"{"version":1}"#).unwrap();
        run(&mut app, Message::Schema(SchemaMsg::TryAgain)).await;
        assert!(has(&app, "Your last change was not saved.").await);
    }
}

#[tokio::test]
async fn an_end_that_is_not_saved_opens_the_window_and_holds_the_first_quit() {
    let shown = Date::new(2025, 1, 15).unwrap();
    let elsewhere = Date::new(2024, 12, 1).unwrap();
    for (how, date) in [
        ("newer", shown),
        ("locked", shown),
        ("missing", shown),
        ("missing", elsewhere),
        ("no write", shown),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, _) = working(dir.path(), false);
        send(&mut app, Message::Nav(NavMsg::DatePickerSelect(date)));
        break_month(dir.path(), how);
        send(&mut app, Message::WorkDay(WorkDayMsg::End));
        assert_eq!(app.setup.schema.problem(), None, "{how}");
        assert!(app.window_id.is_some(), "{how}: the window comes");
        assert!(has(&app, NOT_SAVED).await, "{how}");
        assert!(!exits(app.update(Message::QuitApp)), "{how}");
        assert!(has(&app, NOT_SAVED).await && has(&app, QUIT_AGAIN).await);
        assert!(exits(app.update(Message::QuitApp)), "{how}");
    }
}

/// Whoever has seen it, or has ended the day since, only wants to quit.
#[tokio::test]
async fn a_lost_end_that_is_known_or_made_up_for_holds_no_quit() {
    for (is_open, is_mended, was_held) in [
        (true, false, false),
        (false, true, false),
        (false, true, true),
    ] {
        for how in ["newer", "locked", "missing", "no write"] {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, month) = working(dir.path(), is_open);
            break_month(dir.path(), how);
            send(&mut app, Message::WorkDay(WorkDayMsg::End));
            if was_held {
                assert!(!exits(app.update(Message::QuitApp)), "{how}");
            }
            if is_mended {
                mend_month(dir.path(), how, &month);
                send(&mut app, Message::WorkDay(WorkDayMsg::End));
                assert_eq!(app.notices.text(), None, "{how}");
            }
            assert!(exits(app.update(Message::QuitApp)), "{how}");
        }
    }
}

/// The other computer has ended the day already, so nothing is saved here.
#[tokio::test]
async fn an_end_of_a_day_that_was_changed_elsewhere_is_told_too() {
    const CHANGED: &str = "today's work day was changed on another computer";
    for is_open in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, month) = working(dir.path(), is_open);
        let mut there = connected(dir.path(), NOBODY);
        send(&mut there, Message::WorkDay(WorkDayMsg::End));
        assert_ne!(
            std::fs::read_to_string(month_file(dir.path())).unwrap(),
            month
        );

        send(&mut app, Message::WorkDay(WorkDayMsg::End));
        assert!(app.window_id.is_some(), "the window comes");
        assert!(has(&app, CHANGED).await);
        if !is_open {
            assert!(!exits(app.update(Message::QuitApp)));
            assert!(has(&app, CHANGED).await && has(&app, QUIT_AGAIN).await);
        }
        assert!(exits(app.update(Message::QuitApp)), "open: {is_open}");
    }
}
