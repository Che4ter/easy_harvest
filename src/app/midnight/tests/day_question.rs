//! The question before a booking of the day page is deleted, when midnight passes and while a
//! timer runs. Asked and looked for on the drawn page.

use super::*;
use crate::app::EntryMsg;
use crate::app::drawn::{click, shown};
use crate::app::harvest_stub::{NOBODY, connected, entry};

/// The day page of 14 January at 21:00 UTC with one booking; `running` is its Harvest timer.
fn day_page(dir: &Path, running: bool) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.clock = fixed(JAN14_2100);
    app.current_date = d(2025, 1, 14);
    tick(&mut app);
    app.day_loaded = Some(app.current_date);
    app.entries = vec![entry(7, "2025-01-14", 1.0, 1, running)];
    app
}

async fn is_asked(app: &EasyHarvest) -> bool {
    shown(app).await.iter().any(|text| text == "Confirm")
}

fn entry_msg(msg: EntryMsg) -> Message {
    Message::Entry(Box::new(msg))
}

#[tokio::test]
async fn a_question_from_before_midnight_keeps_the_shown_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = day_page(dir.path(), false);
    click(&mut app, "Delete").await;
    app.clock = at_utc(d(2025, 1, 15), 0, 30);
    tick(&mut app);
    assert_eq!(app.current_date, d(2025, 1, 14));
    assert!(is_asked(&app).await);

    click(&mut app, "Cancel").await;
    app.clock = at_utc(d(2025, 1, 15), 0, 40);
    tick(&mut app);
    assert_eq!(
        app.current_date,
        d(2025, 1, 14),
        "it does not catch up later"
    );
}

#[tokio::test]
async fn a_question_stays_while_midnight_splits_the_running_work_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = day_page(dir.path(), false);
    send(&mut app, WorkDayMsg::Start);
    click(&mut app, "Delete").await;
    app.clock = at_utc(d(2025, 1, 15), 0, 30);
    tick(&mut app);
    let next = disk(dir.path(), d(2025, 1, 15));
    assert!(next.get(d(2025, 1, 15)).is_some(), "the work day is split");
    assert_eq!(app.current_date, d(2025, 1, 14));
    assert!(is_asked(&app).await);
}

#[tokio::test]
async fn a_question_stays_when_the_timer_starts_and_stops() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = day_page(dir.path(), true);
    click(&mut app, "Delete").await;
    let stopped = entry(7, "2025-01-14", 2.0, 1, false);
    drop(app.update(entry_msg(EntryMsg::TimerStopped(7, Ok(stopped)))));
    assert!(is_asked(&app).await, "stopped");

    let started = entry(7, "2025-01-14", 2.0, 1, true);
    drop(app.update(entry_msg(EntryMsg::TimerStarted(7, Ok(started)))));
    assert!(is_asked(&app).await, "started");

    drop(app.update(entry_msg(EntryMsg::RunningLoaded(Ok(None)))));
    tick(&mut app);
    assert!(is_asked(&app).await, "looked up and on the clock");
}

/// The day is read again after every change, so the button must not go away below the mouse.
#[tokio::test]
async fn a_question_stays_when_the_bookings_arrive_again() {
    for hours in [1.0, 1.25] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = day_page(dir.path(), true);
        click(&mut app, "Delete").await;
        let answer = Ok(vec![entry(7, "2025-01-14", hours, 1, true)]);
        drop(app.update(entry_msg(EntryMsg::Loaded(answer))));
        assert!(is_asked(&app).await, "{hours}");
    }
}

#[tokio::test]
async fn a_question_closes_when_its_booking_is_gone_changed_or_not_read() {
    let mut changed = entry(7, "2025-01-14", 1.0, 1, false);
    changed.notes = Some("The cake is a lie".into());
    for answer in [
        Ok(vec![entry(8, "2025-01-14", 1.0, 1, false)]),
        Ok(vec![entry(7, "2025-01-14", 1.0, 2, false)]),
        Ok(vec![changed]),
        Err("offline".to_string()),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = day_page(dir.path(), false);
        click(&mut app, "Delete").await;
        assert!(is_asked(&app).await);
        drop(app.update(entry_msg(EntryMsg::Loaded(answer))));
        assert!(!is_asked(&app).await);
    }
}

/// As in every other list: the question does not wait on a page the user has left.
#[tokio::test]
async fn leaving_the_day_page_closes_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = day_page(dir.path(), false);
    click(&mut app, "Delete").await;
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Vacation))));
    app.clock = at_utc(d(2025, 1, 15), 0, 30);
    tick(&mut app);
    assert_eq!(app.current_date, d(2025, 1, 15), "nothing keeps the day");

    let dir = tempfile::tempdir().unwrap();
    let mut app = day_page(dir.path(), false);
    click(&mut app, "Delete").await;
    for page in [Page::Vacation, Page::Day] {
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
    }
    assert!(!is_asked(&app).await);
}

#[tokio::test]
async fn another_day_has_no_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = day_page(dir.path(), false);
    click(&mut app, "Delete").await;
    assert!(is_asked(&app).await);
    drop(app.update(Message::Nav(NavMsg::DatePrev)));
    assert!(app.pensum.question.is_none());
}

#[tokio::test]
async fn confirm_answers_the_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = day_page(dir.path(), false);
    click(&mut app, "Delete").await;
    click(&mut app, "Confirm").await;
    assert!(!is_asked(&app).await);
}
