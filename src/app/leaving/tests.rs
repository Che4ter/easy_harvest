use super::super::entry_save::{CreatedEntry, SaveRequest};
use super::super::harvest_stub::{
    NOBODY, client, connected, entry, entry_json, entry_msg, messages, no_entries, stub,
};
use super::super::vacation_booking::VacationBookingError;
use super::super::{
    AdjustmentMsg, EntryMsg, ExtraVacationMsg, NavMsg, ProjectTrackingMsg, SaveError, SettingsMsg,
    VacationMsg, WindowState, WorkDayMsg,
};
use super::*;
use crate::app::drawn::{click, double_click, shown};
use crate::logging::capture::capture_log;
use easy_harvest_update::installer::UpdateAssets;
use iced::futures::{FutureExt, StreamExt};
use iced_runtime::Action;
use iced_runtime::window::Action as Window;

mod closed_folder;
mod fields;
mod lost_day;
mod unread_failure;

const NOTICE: &str = "Booking your vacation. The app closes when it is done.";
const SAVING: &str = "Saving your entry. The app closes when it is done.";

/// Whether `task` ends the app without waiting for anything.
pub(in crate::app) fn exits(task: Task<Message>) -> bool {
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

/// What `task` does at once to bring a window to the front.
fn window_actions(task: Task<Message>) -> Vec<String> {
    let mut done = Vec::new();
    if let Some(mut actions) = iced_runtime::task::into_stream(task) {
        while let Some(Some(action)) = actions.next().now_or_never() {
            match action {
                Action::Window(Window::Minimize(id, false)) => done.push(format!("shown {id:?}")),
                Action::Window(Window::GainFocus(id)) => done.push(format!("in front {id:?}")),
                _ => {}
            }
        }
    }
    done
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

fn leftovers() -> VacationBookingError {
    VacationBookingError::Leftovers {
        reason: "Harvest did not answer.".into(),
        days: vec![easy_harvest_core::time::Date::new(2025, 1, 16).unwrap()],
    }
}

/// The form with the error can be on a page that is not open.
#[tokio::test]
async fn a_wish_given_up_says_why_on_every_page() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Day))));
    drop(app.update(Message::QuitApp));
    drop(app.update(booked(Err(leftovers()))));
    let banner = app.notices.text().unwrap();
    assert!(banner.contains("Still booked: 16.01.2025"), "{banner}");
    assert!(shown(&app).await.contains(&banner));

    // Without a wish to quit the form alone says it.
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    app.page = Page::Vacation;
    drop(app.update(booked(Err(leftovers()))));
    assert_eq!(app.notices.text(), None);
}

/// The answer `msg` for the account of `app` as it is now.
async fn of_account(app: &EasyHarvest, msg: Message) -> Message {
    let answer = app.answer_for_account(Task::done(msg));
    messages(answer).await.remove(0)
}

#[tokio::test]
async fn a_failed_booking_of_an_account_that_was_left_is_told_all_the_same() {
    let dir = tempfile::tempdir().unwrap();
    for next_account in [false, true] {
        let (mut app, _booking) = booking(dir.path(), NOBODY);
        let answer = of_account(&app, booked(Err(leftovers()))).await;
        drop(app.update(Message::QuitApp));
        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
        if next_account {
            app.client = Some(client(NOBODY));
        }
        let log = capture_log(|| assert!(!exits(app.update(answer))));
        assert!(log.contains("change=\"vacation booking\""), "{log}");
        assert!(!log.contains("16.01.2025"), "{log}");
        assert!(!exits(app.update(finished(Change::Vacation))));
        let banner = app.notices.text().unwrap();
        assert!(banner.contains("Still booked: 16.01.2025"), "{banner}");
        let says_which = banner.starts_with("This is about the account you used before.");
        assert_eq!(says_which, next_account, "{banner}");
        assert!(shown(&app).await.contains(&banner));
    }
}

#[tokio::test]
async fn a_failed_entry_of_an_account_that_was_left_is_told_all_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let refused = || SaveError::Refused("The project is archived.".into());
    let no_timer = CreatedEntry {
        entry: entry(5, "2025-01-15", 1.0, 1, false),
        timer_error: Some(refused()),
    };
    let cases = [
        (
            EntryMsg::Created(request(), Err(refused())),
            "of 15.01.2025",
        ),
        (
            EntryMsg::Updated(request(), Err(refused())),
            "of 15.01.2025",
        ),
        (EntryMsg::Created(request(), Ok(no_timer)), "timer"),
    ];
    for (answer, part) in cases {
        let mut app = connected(dir.path(), NOBODY);
        let _saving = save(&mut app);
        let answer = of_account(&app, entry_msg(answer)).await;
        drop(app.update(Message::QuitApp));
        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
        drop(app.update(answer));
        assert!(!exits(app.update(finished(Change::Entry))));
        let banner = app.notices.text().unwrap();
        assert!(
            banner.contains(part) && banner.contains("archived"),
            "{banner}"
        );
        assert!(
            app.entries.is_empty(),
            "nothing of it is shown to the next user"
        );
    }
}

/// Nobody waits for the answer to a deletion, so it does not hold back the end either.
#[tokio::test]
async fn a_deletion_that_fails_for_an_account_that_was_left_lets_the_app_end() {
    let dir = tempfile::tempdir().unwrap();
    for deleted in [
        entry_msg(EntryMsg::Deleted(
            5,
            Err(SaveError::Refused("API error (404)".into())),
        )),
        Message::Vacation(VacationMsg::EntryDeleted(
            5,
            Err(SaveError::Refused("API error (404)".into())),
        )),
    ] {
        let (mut app, _booking) = booking(dir.path(), NOBODY);
        let answer = of_account(&app, deleted).await;
        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
        drop(app.update(Message::QuitApp));
        drop(app.update(answer));
        let told = "A booking was not deleted: API error (404)";
        assert_eq!(app.notices.text().as_deref(), Some(told));
        assert!(exits(app.update(finished(Change::Vacation))));
    }
}

/// An answer that is fine, or that only fills a list, is of no interest any more.
#[tokio::test]
async fn other_answers_of_an_account_that_was_left_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let failed = Message::Vacation(VacationMsg::EntriesLoaded(Err("no answer".into())));
    for answer in [booked(Ok(())), failed] {
        let (mut app, _booking) = booking(dir.path(), NOBODY);
        let answer = of_account(&app, answer).await;
        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
        drop(app.update(answer));
        assert_eq!(app.notices.text(), None);
        assert!(app.vacation.entries.is_empty());
    }
}

#[tokio::test]
async fn quitting_from_the_tray_brings_an_open_window_to_the_front() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    app.window.tray_available = true;
    let open = app.window_id.unwrap();
    for message in [Message::QuitApp, Message::TrayToggle] {
        let done = window_actions(app.update(message));
        assert_eq!(
            done,
            [format!("shown {open:?}"), format!("in front {open:?}")]
        );
    }

    app.window.can_come_to_front = false;
    for message in [Message::QuitApp, Message::TrayToggle] {
        let done = window_actions(app.update(message));
        assert!(done.is_empty(), "on Wayland: {done:?}");
    }
    assert_eq!(app.window_id, Some(open));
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

/// The wish to quit during a booking, once its time is over.
async fn waited(app: &mut EasyHarvest, limits: Limits) -> Vec<Message> {
    app.leaving.limits = limits;
    let wish = app.update(Message::QuitApp);
    let all = tokio::time::timeout(SECOND * 30, messages(wish));
    all.await.expect("the wait has an end")
}

const SECOND: Duration = Duration::from_secs(1);
const SHORT: Duration = Duration::from_millis(300);

#[tokio::test]
async fn the_wait_ends_by_itself_without_a_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    let limits = Limits {
        without_step: SHORT,
        in_all: SECOND * 3600,
    };
    let mut over = waited(&mut app, limits).await;
    assert!(exits(app.update(over.remove(0))));
}

#[tokio::test]
async fn every_step_gives_the_change_more_time() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    let steps = app.leaving.steps.clone();
    let booking = tokio::spawn(async move {
        for _ in 0..25 {
            tokio::time::sleep(SECOND / 10).await;
            steps.step();
        }
    });
    // Far more than the pause between two steps, for a computer that is busy with other tests.
    let limits = Limits {
        without_step: SECOND * 2,
        in_all: SECOND * 3600,
    };
    assert_eq!(waited(&mut app, limits).await.len(), 1);
    assert!(booking.is_finished(), "cut off while it went on");
}

#[tokio::test]
async fn steps_do_not_keep_the_app_open_for_ever() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    let steps = app.leaving.steps.clone();
    let booking = tokio::spawn(async move {
        loop {
            tokio::time::sleep(SHORT / 10).await;
            steps.step();
        }
    });
    let limits = Limits {
        without_step: SECOND * 3600,
        in_all: SHORT,
    };
    assert_eq!(waited(&mut app, limits).await.len(), 1);
    booking.abort();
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

/// Whether the window that `task` opens closes without asking the app.
fn closes_by_itself(task: Task<Message>) -> bool {
    let mut actions = iced_runtime::task::into_stream(task).unwrap();
    while let Some(Some(action)) = actions.next().now_or_never() {
        if let Action::Window(Window::Open(_, settings, _)) = action {
            return settings.exit_on_close_request;
        }
    }
    panic!("no window was opened")
}

#[tokio::test]
async fn the_app_is_asked_before_its_window_closes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    for tray in [app.tray.clone(), None] {
        app.tray = tray;
        assert!(!closes_by_itself(app.open_first_window()));
        app.window_id = None;
        assert!(!closes_by_itself(app.open_window_if_closed()));
    }
}

/// As on macOS, where only the start of the program could bring the window back.
#[tokio::test]
async fn without_a_tray_closing_the_window_quits_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let close = || Message::WindowCloseRequested(window::Id::unique());
    let without_tray = |app: &mut EasyHarvest| {
        app.tray = None;
        app.window = WindowState::at_start(false);
    };
    let mut app = connected(dir.path(), NOBODY);
    without_tray(&mut app);
    assert!(exits(app.update(close())));

    let (mut app, _booking) = booking(dir.path(), NOBODY);
    without_tray(&mut app);
    download(&mut app);
    for press in ["first", "second"] {
        assert!(!exits(app.update(close())), "{press}");
        assert!(app.window_id.is_some(), "{press}");
        assert_eq!(app.leaving_notice().as_deref(), Some(NOTICE), "{press}");
    }
    assert!(!exits(app.update(booked(Ok(())))));
    assert!(exits(app.update(finished(Change::Vacation))));
    assert!(!app.is_installing(), "the user wanted to quit");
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

#[tokio::test]
async fn an_entry_that_is_refused_keeps_the_app_open() {
    let dir = tempfile::tempdir().unwrap();
    let error = || SaveError::Refused("The project is archived.".into());
    for answer in [
        EntryMsg::Created(request(), Err(error())),
        EntryMsg::Updated(request(), Err(error())),
    ] {
        let mut app = connected(dir.path(), NOBODY);
        let _saving = save(&mut app);
        drop(app.update(Message::QuitApp));
        drop(app.update(entry_msg(answer)));
        assert!(!exits(app.update(finished(Change::Entry))));
        let told = "The entry of 15.01.2025 was not saved: The project is archived.";
        assert_eq!(app.notices.text().as_deref(), Some(told));
        assert!(app.entry_form.as_ref().unwrap().error.is_some());
    }
}

/// If another change keeps the app open, or the wish is given up, the Bookings page is right.
#[tokio::test]
async fn a_change_that_the_exit_waits_for_makes_the_bookings_page_stale() {
    let dir = tempfile::tempdir().unwrap();
    let created = CreatedEntry {
        entry: entry(5, "2025-01-15", 1.0, 1, false),
        timer_error: None,
    };
    let starts: [fn(&mut EasyHarvest) -> Task<Message>; 2] = [book, save];
    let answers = [
        booked(Ok(())),
        entry_msg(EntryMsg::Created(request(), Ok(created))),
    ];
    for (start, answer) in starts.into_iter().zip(answers) {
        let mut app = connected(dir.path(), NOBODY);
        let _change = start(&mut app);
        assert!(!exits(app.update(Message::QuitApp)));
        app.bookings.stale = false;
        let what = format!("{:?}", app.change_under_way());
        let answer = of_account(&app, answer).await;
        assert!(!exits(app.update(answer)), "{what}");
        assert!(app.bookings.stale, "{what}");
    }
}

/// The SHA-256 of `cake`.
const CAKE: &str = "32cdb619196200050ab0af581a10fb83cfc63b1a20f58d4bafb6313d55a3f0e9";

fn version() -> UpdateAssets {
    UpdateAssets {
        binary_url: String::new(),
        size: Some(4),
        expected_sha256: CAKE.into(),
    }
}

fn downloaded() -> Message {
    Message::UpdateDownloaded(Ok(b"cake".to_vec()))
}

pub(in crate::app) fn download(app: &mut EasyHarvest) {
    let tag = "v1.13.0".into();
    let assets = version();
    app.update_state = UpdateState::Downloading { tag, assets };
    drop(app.update(downloaded()));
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
}

/// The restart would take the error away, but there is no need to load the version twice.
#[tokio::test]
async fn a_change_that_fails_keeps_the_downloaded_version() {
    let dir = tempfile::tempdir().unwrap();
    let failure = || VacationBookingError::NotBooked("Harvest did not answer.".into());
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    app.page = Page::Vacation;
    download(&mut app);
    send(&mut app, Message::QuitApp);
    send(&mut app, booked(Err(failure())));
    send(&mut app, finished(Change::Vacation));
    assert_eq!(app.leaving_notice(), None, "the wish to quit is over");
    assert!(!app.is_installing());
    let texts = shown(&app).await;
    let waits = waits_for_form_on("Vacation");
    assert!(texts.contains(&waits), "{texts:?}");
    send(&mut app, Message::Vacation(VacationMsg::HideForm));
    assert!(app.is_installing());

    // Without the form only the banner says what failed.
    let mut app = connected(dir.path(), NOBODY);
    let _saving = save(&mut app);
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Vacation)));
    download(&mut app);
    let refused = SaveError::Refused("The project is archived.".into());
    let answer = EntryMsg::Created(request(), Err(refused));
    send(&mut app, entry_msg(answer));
    send(&mut app, finished(Change::Entry));
    send(&mut app, Message::WorkDay(WorkDayMsg::Tick));
    assert!(app.notices.text().is_some());
    assert!(!app.is_installing());
    let texts = shown(&app).await;
    assert!(
        texts.iter().any(|t| t == "The update is ready."),
        "{texts:?}"
    );
    click(&mut app, "Restart now").await;
    assert!(app.is_installing());
}

/// The form of the entry is closed when its save fails, so only the banner says it. Another form
/// that is open then holds the update back, but closing that one must not take the line away.
#[tokio::test]
async fn a_failure_in_the_banner_stays_when_another_form_is_closed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let _saving = save(&mut app);
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Vacation)));
    send(&mut app, Message::Vacation(VacationMsg::ShowForm));
    download(&mut app);
    let refused = SaveError::Refused("The project is archived.".into());
    let answer = EntryMsg::Created(request(), Err(refused));
    send(&mut app, entry_msg(answer));
    send(&mut app, finished(Change::Entry));
    send(&mut app, Message::Vacation(VacationMsg::HideForm));
    assert!(!app.is_installing());
    let texts = shown(&app).await;
    for part in ["The project is archived.", "The update is ready."] {
        assert!(texts.iter().any(|text| text.contains(part)), "{texts:?}");
    }
    click(&mut app, "Restart now").await;
    assert!(app.is_installing());
}

/// The page a form is on, how it is opened, and how it is closed again.
type Form = (&'static str, fn(&mut EasyHarvest), fn(&mut EasyHarvest));

const FORMS: [Form; 8] = [
    (
        "Day",
        |app| send(app, entry_msg(EntryMsg::ShowForm)),
        |app| send(app, entry_msg(EntryMsg::CancelForm)),
    ),
    (
        "Vacation",
        |app| send(app, Message::Vacation(VacationMsg::ShowForm)),
        |app| send(app, Message::Vacation(VacationMsg::HideForm)),
    ),
    (
        "Projects",
        |app| send(app, Message::ProjectTracking(ProjectTrackingMsg::ShowForm)),
        |app| send(app, Message::ProjectTracking(ProjectTrackingMsg::HideForm)),
    ),
    (
        "Overtime",
        |app| adjust(app, Person::Own, AdjustmentMsg::Open),
        |app| adjust(app, Person::Own, AdjustmentMsg::Cancel),
    ),
    (
        "Settings",
        |app| adjust(app, Person::Member(9), AdjustmentMsg::Open),
        |app| adjust(app, Person::Member(9), AdjustmentMsg::Cancel),
    ),
    (
        "Vacation",
        |app| {
            let open = ExtraVacationMsg::Open(Person::Own);
            send(app, Message::ExtraVacation(open));
        },
        |app| send(app, Message::ExtraVacation(ExtraVacationMsg::Cancel)),
    ),
    (
        "Settings",
        |app| send(app, Message::Settings(SettingsMsg::TemplateAddOpen)),
        |app| send(app, Message::Settings(SettingsMsg::TemplateAddCancel)),
    ),
    (
        "Day",
        |app| send(app, Message::WorkDay(WorkDayMsg::EditStart)),
        |app| send(app, Message::WorkDay(WorkDayMsg::EditCancel)),
    ),
];

fn send(app: &mut EasyHarvest, message: Message) {
    drop(app.update(message));
}

fn adjust(app: &mut EasyHarvest, who: Person, msg: AdjustmentMsg) {
    send(app, Message::Adjustment(who, msg));
}

fn waits_for_form_on(page: &str) -> String {
    format!("The update is ready. Close the form on {page}, or restart now and lose what is typed.")
}

/// The download takes a while, and the restart would take away what is typed meanwhile.
#[tokio::test]
async fn an_update_waits_until_the_open_form_is_closed() {
    for (nr, (page, open, close)) in FORMS.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.settings.holiday_task_ids = vec![1];
        app.settings.team_lead_mode = true;
        open(&mut app);
        download(&mut app);
        send(&mut app, Message::WorkDay(WorkDayMsg::Tick));
        assert!(!app.is_installing(), "form {nr}");
        let texts = shown(&app).await;
        for text in [&waits_for_form_on(page), "Restart now"] {
            assert!(texts.iter().any(|shown| shown == text), "{nr}: {texts:?}");
        }
        close(&mut app);
        assert!(app.is_installing(), "form {nr}");
    }
}

/// Nobody finds the form of a member while the team is not shown.
#[test]
fn an_update_waits_for_the_form_of_a_member_in_team_lead_mode_only() {
    let forms = [
        Message::Adjustment(Person::Member(9), AdjustmentMsg::Open),
        Message::ExtraVacation(ExtraVacationMsg::Open(Person::Member(9))),
    ];
    for form in forms {
        for is_lead in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let mut app = connected(dir.path(), NOBODY);
            let sam = crate::app::tests::team_member(9, "Wheatley");
            app.team_settings.members.push(sam);
            app.settings.team_lead_mode = true;
            send(&mut app, form.clone());
            app.settings.team_lead_mode = is_lead;
            download(&mut app);
            assert_eq!(app.is_installing(), !is_lead, "{form:?}");
        }
    }
}

#[tokio::test]
async fn pressing_again_restarts_with_an_open_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    send(&mut app, entry_msg(EntryMsg::ShowForm));
    download(&mut app);
    double_click(&mut app, "Restart now").await;
    assert!(app.is_installing());

    // Not while Harvest has not answered.
    let (mut app, _booking) = booking(dir.path(), NOBODY);
    send(&mut app, entry_msg(EntryMsg::ShowForm));
    download(&mut app);
    send(&mut app, Message::StartUpdate);
    assert!(!app.is_installing());
    assert!(app.leaving_notice().is_some());
    send(&mut app, booked(Ok(())));
    send(&mut app, finished(Change::Vacation));
    assert!(!app.is_installing());
    send(&mut app, Message::StartUpdate);
    assert!(app.is_installing());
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
