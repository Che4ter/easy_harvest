//! A list is read while the user changes something in it: an answer from before the change is older
//! than what the page shows.

use super::*;
use crate::app::RunningSince;
use crate::app::entry_save::{CreatedEntry, SaveRequest};
use crate::app::harvest_stub::{NOBODY, connected, entry, entry_msg, messages};
use easy_harvest_core::time::Date;

const TODAY: &str = "2025-01-15";

fn list(entries: &[TimeEntry]) -> Vec<(i64, f64, bool)> {
    let row = |e: &TimeEntry| (e.id, e.hours, e.is_running);
    entries.iter().map(row).collect()
}

fn day(entries: &[TimeEntry]) -> Message {
    entry_msg(EntryMsg::Loaded(Ok(entries.to_vec())))
}

/// Harvest answers a change with `answer`.
async fn changed(app: &mut EasyHarvest, answer: Message) {
    let answer = app.answer_for_account(Task::done(answer));
    for answer in messages(answer).await {
        send(app, answer);
    }
}

/// The day page with `entries`, which it reads again after a click on its tab.
fn reads_again(dir: &std::path::Path, entries: &[TimeEntry]) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    for _ in 0..2 {
        send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Day)));
        if app.entries.is_empty() {
            let answer = answer_to(&app, AccountRequest::Day, day(entries));
            send(&mut app, answer);
        }
    }
    assert!(app.is_loading(&Page::Day));
    app
}

/// While the day with `before` is read again, Harvest answers the change with `answer`, which leaves
/// `after`.
async fn assert_change_stays(before: TimeEntry, answer: EntryMsg, after: &[TimeEntry]) {
    let dir = tempfile::tempdir().unwrap();
    let before = [before];
    let mut app = reads_again(dir.path(), &before);
    let older = answer_to(&app, AccountRequest::Day, day(&before));
    changed(&mut app, entry_msg(answer)).await;
    send(&mut app, older);
    assert_eq!(list(&app.entries), list(after));
    assert!(app.is_loading(&Page::Day), "the page still waits");

    let newer = answer_to(&app, AccountRequest::Day, day(after));
    send(&mut app, newer);
    assert_eq!(list(&app.entries), list(after));
    assert!(!app.is_loading(&Page::Day));
}

/// Entry 5, whose timer runs or not.
fn five(is_running: bool) -> TimeEntry {
    entry(5, TODAY, 1.0, 1, is_running)
}

fn request() -> SaveRequest {
    SaveRequest {
        number: 1,
        date: Date::new(2025, 1, 15).unwrap(),
    }
}

#[tokio::test]
async fn an_older_day_does_not_remove_a_new_entry() {
    let new = entry(6, TODAY, 2.0, 1, false);
    let created = CreatedEntry {
        entry: new.clone(),
        timer_error: None,
    };
    let answer = EntryMsg::Created(request(), Ok(created));
    assert_change_stays(five(false), answer, &[five(false), new]).await;
}

#[tokio::test]
async fn an_older_day_does_not_undo_an_edit() {
    let edited = entry(5, TODAY, 3.0, 1, false);
    let answer = EntryMsg::Updated(request(), Ok(edited.clone()));
    assert_change_stays(five(false), answer, &[edited]).await;
}

#[tokio::test]
async fn an_older_day_does_not_bring_a_deleted_entry_back() {
    assert_change_stays(five(false), EntryMsg::Deleted(5, Ok(())), &[]).await;
}

#[tokio::test]
async fn an_older_day_does_not_stop_a_started_timer() {
    let answer = EntryMsg::TimerStarted(5, Ok(five(true)));
    assert_change_stays(five(false), answer, &[five(true)]).await;
}

#[tokio::test]
async fn an_older_day_does_not_start_a_stopped_timer() {
    let answer = EntryMsg::TimerStopped(5, Ok(five(false)));
    assert_change_stays(five(true), answer, &[five(false)]).await;
}

/// Starting a timer ends the one of an earlier day, which the app looks for after the day.
#[tokio::test]
async fn an_older_answer_does_not_bring_a_stopped_timer_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = reads_again(dir.path(), &[five(false)]);
    let answer = answer_to(&app, AccountRequest::Day, day(&[five(false)]));
    send(&mut app, answer);
    let since = RunningSince {
        date: Date::new(2025, 1, 14).unwrap(),
        project: "Alpha".into(),
        task: "T".into(),
    };
    let older = entry_msg(EntryMsg::RunningLoaded(Ok(Some(since))));
    let older = answer_to(&app, AccountRequest::RunningTimer, older);
    let started = EntryMsg::TimerStarted(5, Ok(five(true)));
    changed(&mut app, entry_msg(started)).await;
    send(&mut app, older);
    assert_eq!(app.running_since, None);
    assert!(app.is_running(AccountRequest::Day) && !app.is_loading(&Page::Day));
}

#[tokio::test]
async fn older_vacation_entries_do_not_undo_a_booking() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.vacation.year = 2025;
    // The list was there before and is loaded again.
    app.vacation.is_loaded = true;
    app.vacation.stale = true;
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Vacation)));
    let loaded = |entries| Message::Vacation(VacationMsg::EntriesLoaded(Ok(entries)));
    let older = answer_to(&app, AccountRequest::Vacation, loaded(vec![]));
    let booked = vec![entry(7, TODAY, 8.0, 1, false)];
    let answer = VacationMsg::EntriesCreated(Ok(booked.clone()));
    changed(&mut app, Message::Vacation(answer)).await;
    send(&mut app, older);
    assert_eq!(list(&app.vacation.entries), list(&booked));
    assert!(app.is_loading(&Page::Vacation));
    let newer = answer_to(&app, AccountRequest::Vacation, loaded(booked));
    send(&mut app, newer);
    assert!(!app.is_loading(&Page::Vacation));
}

/// Nobody reads, so nothing is asked for.
#[tokio::test]
async fn a_change_reads_nothing_that_was_not_being_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let sent = app.account_requests.reads.sent();
    changed(&mut app, entry_msg(EntryMsg::Deleted(5, Ok(())))).await;
    assert_eq!(app.account_requests.reads.sent(), sent);
}
