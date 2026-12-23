use super::super::harvest_stub::{
    NOBODY, connected, entry, entry_json, entry_msg, messages, no_entries, stub,
};
use super::super::{
    CreatedEntry, EntryMsg, SaveError, SaveRequest, VacationBookingError, VacationMsg,
};
use super::*;
use crate::app::drawn::shown;
use crate::logging::capture::capture_log;
use easy_harvest_update::installer::UpdateAssets;
use iced::futures::{FutureExt, StreamExt};
use iced_runtime::Action;

const NOTICE: &str = "Booking your vacation. The app closes when it is done.";
const SAVING: &str = "Saving your entry. The app closes when it is done.";

/// Whether `task` ends the app without waiting for anything.
fn exits(task: Task<Message>) -> bool {
    let Some(mut actions) = iced_runtime::task::into_stream(task) else {
        return false;
    };
    while let Some(Some(action)) = actions.next().now_or_never() {
        if matches!(action, Action::Exit) {
            return true;
        }
    }
    false
}

/// The vacation form filled in for 16 January, and the press on "Book".
fn book(app: &mut EasyHarvest) -> Task<Message> {
    app.settings.holiday_task_ids = vec![1];
    app.vacation.year = 2025;
    drop(app.update(Message::Vacation(VacationMsg::ShowForm)));
    let day = VacationMsg::FromChanged("16.01.2025".into());
    drop(app.update(Message::Vacation(day)));
    app.update(Message::Vacation(VacationMsg::FormSubmit))
}

/// The entry form filled in with an hour, and the press on "Start timer".
fn save(app: &mut EasyHarvest) -> Task<Message> {
    for msg in [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged("1:00".into()),
    ] {
        drop(app.update(entry_msg(msg)));
    }
    app.update(entry_msg(EntryMsg::StartTimer))
}

/// The app right after "Book": the booking itself, which a test can run or drop.
fn booking(dir: &std::path::Path, url: &str) -> (EasyHarvest, Task<Message>) {
    let mut app = connected(dir, url);
    app.window_id = Some(window::Id::unique());
    app.window.tray_available = false;
    let task = book(&mut app);
    assert!(app.vacation.booking);
    (app, task)
}

fn booked(result: Result<(), VacationBookingError>) -> Message {
    let result = result.map(|()| vec![entry(5, "2025-01-16", 8.2, 1, false)]);
    Message::Vacation(VacationMsg::EntriesCreated(result))
}

fn finished(change: Change) -> Message {
    Message::Leaving(LeavingMsg::Finished(change))
}

#[tokio::test]
async fn quitting_waits_for_a_vacation_booking_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let id = window::Id::unique();
    for quit in [Message::QuitApp, Message::WindowCloseRequested(id)] {
        let (mut app, _booking) = booking(dir.path(), NOBODY);
        assert!(!exits(app.update(quit)), "the booking would be cut off");
        assert!(shown(&app).await.iter().any(|t| t == NOTICE));
        assert!(!exits(app.update(booked(Ok(())))));
        assert!(exits(app.update(finished(Change::Vacation))));
    }
}

#[tokio::test]
async fn quitting_without_a_change_under_way_ends_the_app_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    drop(app.update(booked(Ok(()))));
    drop(app.update(finished(Change::Vacation)));
    assert!(exits(app.update(Message::QuitApp)));
}

/// The end is told with every booking, also for an account that is no longer in use.
#[tokio::test]
async fn the_booking_itself_tells_when_it_is_through() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|request, _| match request.method.as_str() {
        "GET" => no_entries(),
        _ => (201, entry_json(5, "2025-01-16", 8.2, 1, false)),
    });
    let (mut app, task) = booking(dir.path(), &url);
    drop(app.update(Message::QuitApp));
    app.forget_account();
    let mut ended = false;
    for message in messages(task).await {
        assert!(!ended, "nothing comes after the end");
        ended = exits(app.update(message));
    }
    assert!(ended);
    assert_eq!(log.count("POST"), 1);
}

#[tokio::test]
async fn a_failed_booking_keeps_the_window_open_with_its_error() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    drop(app.update(Message::QuitApp));
    let failure = VacationBookingError::NotBooked("Harvest did not answer.".into());
    assert!(!exits(app.update(booked(Err(failure)))));
    assert!(!exits(app.update(finished(Change::Vacation))));
    assert!(app.vacation.form.as_ref().unwrap().error.is_some());
    assert_eq!(app.leaving_notice(), None);
    assert!(exits(app.update(Message::QuitApp)), "a second press");
}

#[tokio::test]
async fn quitting_from_the_tray_opens_the_window_to_say_why_it_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    app.window.tray_available = true;
    let id = app.window_id.unwrap();
    drop(app.update(Message::WindowCloseRequested(id)));
    assert!(app.window_id.is_none(), "closing hides as before");
    assert_eq!(app.leaving_notice(), None);
    drop(app.update(Message::QuitApp));
    assert!(app.window_id.is_some() && app.window.visible);
}

#[tokio::test]
async fn a_dead_network_does_not_keep_the_app_open() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    drop(app.update(Message::QuitApp));
    let too_long = |number| Message::Leaving(LeavingMsg::TookTooLong(number));
    assert!(!exits(app.update(too_long(0))), "of a wish given up");
    let log = capture_log(|| assert!(exits(app.update(too_long(1)))));
    assert!(log.contains("may be there in part"), "{log}");
}

#[tokio::test]
async fn a_hidden_tray_or_none_ends_the_app_with_its_window() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let id = window::Id::unique();
    app.window_id = Some(id);
    drop(app.update(Message::TrayHidden));
    assert!(exits(app.update(Message::WindowCloseRequested(id))));
    drop(app.update(Message::TrayReady));
    assert!(!exits(app.update(Message::WindowCloseRequested(id))));
    drop(app.update(Message::TrayUnavailable));
    assert!(app.window_id.is_some(), "nobody could open it again");
}

fn request() -> SaveRequest {
    SaveRequest {
        number: 1,
        date: easy_harvest_core::time::Date::new(2025, 1, 15).unwrap(),
    }
}

#[tokio::test]
async fn quitting_waits_for_an_entry_and_its_timer() {
    let dir = tempfile::tempdir().unwrap();
    for failure in [None, Some("Harvest is not reachable.")] {
        let mut app = connected(dir.path(), NOBODY);
        let _saving = save(&mut app);
        assert!(app.entry_form.as_ref().unwrap().submitting);
        assert!(!exits(app.update(Message::QuitApp)));
        assert_eq!(app.leaving_notice().as_deref(), Some(SAVING));
        let created = CreatedEntry {
            entry: entry(5, "2025-01-15", 1.0, 1, failure.is_none()),
            timer_error: failure.map(|e| SaveError::Refused(e.into())),
        };
        let answer = EntryMsg::Created(request(), Ok(created));
        drop(app.update(entry_msg(answer)));
        let ends = exits(app.update(finished(Change::Entry)));
        assert_eq!(ends, failure.is_none(), "{failure:?}");
    }
}

/// The SHA-256 of `cake`.
const CAKE: &str = "32cdb619196200050ab0af581a10fb83cfc63b1a20f58d4bafb6313d55a3f0e9";

fn download(app: &mut EasyHarvest) {
    let bytes = b"cake".to_vec();
    let assets = UpdateAssets {
        binary_url: String::new(),
        size: Some(4),
        expected_sha256: CAKE.into(),
    };
    let tag = "v1.13.0".into();
    app.update_state = UpdateState::Downloading { tag, assets };
    drop(app.update(Message::UpdateDownloaded(Ok(bytes))));
}

#[tokio::test]
async fn an_update_is_installed_after_the_booking() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    download(&mut app);
    assert!(matches!(app.update_state, UpdateState::Downloading { .. }));
    let notice = "Booking your vacation. The update is installed when it is done.";
    assert_eq!(app.leaving_notice().as_deref(), Some(notice));
    drop(app.update(booked(Ok(()))));
    drop(app.update(finished(Change::Vacation)));
    assert!(matches!(app.update_state, UpdateState::Installing { .. }));

    // The restart would take the error of the booking away.
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    download(&mut app);
    let failure = VacationBookingError::NotBooked("Harvest did not answer.".into());
    drop(app.update(booked(Err(failure))));
    drop(app.update(finished(Change::Vacation)));
    assert!(matches!(app.update_state, UpdateState::Available { .. }));
}

#[tokio::test]
async fn no_change_starts_while_an_update_is_installed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    download(&mut app);
    assert!(matches!(app.update_state, UpdateState::Installing { .. }));
    drop(book(&mut app));
    assert!(!app.vacation.booking);
    let error = app.vacation.form.as_ref().unwrap().error.as_deref();
    assert_eq!(error, Some(UPDATE_RUNS));

    drop(save(&mut app));
    let form = app.entry_form.as_ref().unwrap();
    assert_eq!(form.error.as_deref(), Some(UPDATE_RUNS));
    assert!(!form.submitting);
}
