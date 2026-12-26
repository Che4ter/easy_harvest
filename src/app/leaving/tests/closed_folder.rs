//! A change in Harvest that fails while the page about the folder takes the place of all others: no
//! banner and no form is there to say so.

use super::*;
use crate::app::SchemaMsg;
use crate::app::harvest_stub::run;
use easy_harvest_store::schema::FILE_NAME;

const REASON: &str = "Harvest did not answer.";

/// A vacation that is being booked while a newer version changes the files.
fn booking_on_the_page(dir: &std::path::Path) -> EasyHarvest {
    let (mut app, _booking) = booking(dir, NOBODY);
    app.page = Page::Vacation;
    std::fs::write(dir.join(FILE_NAME), r#"{"version":2}"#).unwrap();
    send(&mut app, Message::TrayToggle);
    assert!(app.is_too_old());
    app
}

async fn fails(app: &mut EasyHarvest) {
    let failure = VacationBookingError::NotBooked(REASON.into());
    let answer = of_account(app, booked(Err(failure))).await;
    assert!(!exits(app.update(answer)));
    assert!(!exits(app.update(finished(Change::Vacation))));
}

async fn assert_told(app: &EasyHarvest) {
    let texts = shown(app).await;
    assert!(texts.iter().any(|text| text.contains(REASON)), "{texts:?}");
}

#[tokio::test]
async fn who_wants_to_quit_learns_of_a_failed_booking() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = booking_on_the_page(dir.path());
    assert!(!exits(app.update(Message::QuitApp)));
    fails(&mut app).await;
    assert_told(&app).await;
    assert!(exits(app.update(Message::QuitApp)), "a second press");
}

/// Nobody wants to leave: the form that says so is behind the page.
#[tokio::test]
async fn a_booking_that_fails_behind_the_page_is_told_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = booking_on_the_page(dir.path());
    fails(&mut app).await;
    assert_told(&app).await;
}

#[tokio::test]
async fn a_failed_booking_leaves_the_restart_to_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = booking_on_the_page(dir.path());
    download(&mut app);
    fails(&mut app).await;
    assert!(!app.is_installing());
    assert_told(&app).await;
    // The folder can be used and the form is closed: only the banner says it now.
    std::fs::write(dir.path().join(FILE_NAME), r#"{"version":1}"#).unwrap();
    run(&mut app, Message::Schema(SchemaMsg::TryAgain)).await;
    send(&mut app, Message::Vacation(VacationMsg::HideForm));
    assert!(!app.is_installing());
    assert_told(&app).await;
    click(&mut app, "Restart now").await;
    assert!(app.is_installing());
}

/// Nothing on the page leads to what is typed.
#[tokio::test]
async fn a_waiting_update_says_what_a_restart_takes_away() {
    let typed = Message::Settings(SettingsMsg::WebAddressChanged("aperture".into()));
    for message in [entry_msg(EntryMsg::ShowForm), typed] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        send(&mut app, message);
        std::fs::write(dir.path().join(FILE_NAME), r#"{"version":2}"#).unwrap();
        send(&mut app, Message::TrayToggle);
        download(&mut app);
        assert!(!app.is_installing());
        let texts = shown(&app).await;
        let expected = "The update is ready. If you restart now, what you have typed is lost.";
        assert!(texts.iter().any(|text| text == expected), "{texts:?}");
    }
}

/// Behind the icon in the tray nobody has seen it, unless the window was opened since.
#[tokio::test]
async fn a_booking_that_fails_behind_a_closed_window_holds_the_first_quit() {
    for (is_open, is_opened_since) in [(false, false), (false, true), (true, false)] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = booking_on_the_page(dir.path());
        app.window.visible = is_open;
        app.window_id = is_open.then(window::Id::unique);
        fails(&mut app).await;
        if is_opened_since {
            send(&mut app, Message::TrayToggle);
        } else if !is_open {
            assert!(!exits(app.update(Message::QuitApp)));
        }
        assert!(app.window_id.is_some());
        assert_told(&app).await;
        assert!(exits(app.update(Message::QuitApp)), "open: {is_open}");
    }
}

/// The restart would take away that the last change was not saved.
#[tokio::test]
async fn a_refused_change_leaves_the_restart_to_the_user() {
    for is_page_there in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        let (tag, assets) = ("v1.13.0".into(), version());
        app.update_state = UpdateState::Downloading { tag, assets };
        std::fs::write(dir.path().join(FILE_NAME), r#"{"version":2}"#).unwrap();
        if is_page_there {
            send(&mut app, Message::TrayToggle);
        }
        send(&mut app, Message::WorkDay(WorkDayMsg::Start));
        send(&mut app, downloaded());
        assert!(app.is_too_old() && !app.is_installing());
        let told = "Your last change was not saved.";
        assert!(shown(&app).await.iter().any(|text| text == told));
        click(&mut app, "Restart now").await;
        assert!(app.is_installing(), "page there: {is_page_there}");
    }
}
