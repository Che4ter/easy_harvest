//! What stands above the pages of the setup, and what waits while it is open.

use super::*;
use crate::app::drawn::room_on_the_right;
use crate::app::leaving::tests::exits;
use crate::app::leaving::{Change, Leaving, LeavingMsg};

const NO_ZONE: &str = "The time zone of this computer is not known";
const WAITS: &str = "Saving your entry. The app closes when it is done.";
const NO_LOG: &str = "There is no log file: the system names no folder for it.";

/// The setup with a change under way and the wish to quit, without a time zone or a log.
pub(super) fn with_every_notice(app: &mut EasyHarvest) {
    app.window_id = Some(iced::window::Id::unique());
    app.window.tray_available = false;
    let _change = app.before_leaving(Change::Entry, Task::none());
    drop(app.update(Message::QuitApp));
    app.settings_form.log_problem = Some(NO_LOG.into());
    app.clock = Clock::FixedIn(app.now_stamp, Zone::unknown());
    app.refresh_now();
}

/// Every page with its main button.
pub(super) async fn pages(computer: &Computer) -> (EasyHarvest, [(SetupStep, &'static str); 5]) {
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "0", "0").await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    let pages = [
        (SetupStep::Folder, "Continue"),
        (SetupStep::Connect, "Connect"),
        (SetupStep::Work, "Yes, 100 % and 41 h a week"),
        (SetupStep::Start, "Continue"),
        (SetupStep::Check, "Start"),
    ];
    (app, pages)
}

/// The width of the card of the setup.
pub(crate) const CARD: f32 = 460.0;

/// Where the number of the page starts and where its main button starts and ends.
async fn sides(app: &EasyHarvest, size: iced::Size, button: &str) -> [f32; 3] {
    let drawn = draw(app.view(iced::window::Id::unique()), size).await;
    let number = drawn
        .texts
        .iter()
        .find(|(text, _)| text.starts_with("Step "));
    let number = number.unwrap().1;
    let card = drawn.card("Step ", size.width);
    assert_eq!(card.width, CARD, "{button} {size:?}: {card:?}");
    let main = *drawn.buttons(button).last().unwrap();
    assert!(
        room_on_the_right(main, number.x, size.width),
        "{button} {size:?}: {number:?} {main:?}"
    );
    [number.x, main.x, main.x + main.width]
}

/// The notices push the card down; it scrolls and keeps its width and its edges.
#[tokio::test]
async fn the_notices_stand_above_every_page_and_leave_its_layout() {
    let computer = Computer::new();
    let (mut app, pages) = pages(&computer).await;
    let sizes = [iced::Size::new(480.0, 480.0), iced::Size::new(520.0, 720.0)];
    // Where the number of each page and its main button are, sideways, without a notice.
    let mut plain = Vec::new();
    for size in sizes {
        for (step, button) in pages {
            app.setup.step = Some(step);
            plain.push(sides(&app, size, button).await);
        }
    }
    let mut plain = plain.into_iter();
    for size in sizes {
        with_every_notice(&mut app);
        for (step, button) in pages {
            app.setup.step = Some(step);
            let texts = drawn_on(app.view(iced::window::Id::unique()), size).await.0;
            let starts = |start: &str| {
                let found = texts.iter().find(|(text, _)| text.starts_with(start));
                found.unwrap_or_else(|| panic!("{start}: {texts:?}")).1
            };
            let number = starts("Step ");
            for notice in [NO_ZONE, WAITS] {
                let notice = starts(notice);
                assert!(notice.y + notice.height < number.y, "{step:?} {texts:?}");
            }
            let with_notices = sides(&app, size, button).await;
            assert_eq!(Some(with_notices), plain.next(), "{step:?} {size:?}");
            assert_eq!(
                texts.iter().any(|(text, _)| text == NO_LOG),
                step == SetupStep::Folder,
                "{step:?}"
            );
        }
        *app.leaving = Leaving::default();
    }
}

#[tokio::test]
async fn quitting_waits_for_a_change_while_the_setup_is_open() {
    let computer = Computer::new();
    let (mut app, pages) = pages(&computer).await;
    for (step, _) in pages {
        app.setup.step = Some(step);
        app.window.tray_available = false;
        let close = Message::WindowCloseRequested(iced::window::Id::unique());
        for quit in [Message::QuitApp, close] {
            let _change = app.before_leaving(Change::Entry, Task::none());
            assert!(!exits(app.update(quit)), "{step:?}");
            assert_shown(&app, WAITS).await;
            let end = Message::Leaving(LeavingMsg::Finished(Change::Entry));
            assert!(exits(app.update(end)), "{step:?}");
            *app.leaving = Leaving::default();
        }
    }
}

/// The settings can hold an account ID that no request can carry.
#[tokio::test]
async fn a_connection_that_cannot_be_set_up_says_why_above_the_page() {
    let computer = Computer::new().connected();
    let dir = computer.root.path().join("Portal");
    let mut settings = Settings::new(dir.clone());
    settings.account_id = "12\n34".into();
    settings_file::save(&settings).unwrap();
    let app = computer.begin(&dir, true);
    assert_eq!(step(&app), (Some(SetupStep::Connect), SetupReason::Login));
    let texts = page(&app).await;
    let reason = "The connection to Harvest could not be set up: ";
    assert!(
        texts.iter().any(|text| text.starts_with(reason)),
        "{texts:?}"
    );
    assert!(!texts.iter().any(|text| text.contains(TOKEN)), "{texts:?}");
}

/// The pages behind the tabs are not there, so nothing reaches them.
#[tokio::test]
async fn nothing_is_asked_for_the_bookings_page_during_the_setup() {
    use crate::app::BookingsMsg;
    let computer = Computer::new();
    let (mut app, _) = pages(&computer).await;
    app.assignments_load = AssignmentsLoad::Loaded;
    let before = computer.log.all().len();
    for msg in [BookingsMsg::ProjectChosen(1), BookingsMsg::Refresh] {
        run(&mut app, Message::Bookings(msg)).await;
    }
    assert!(app.bookings.projects.is_empty());
    assert_eq!(computer.log.all().len(), before);
}

/// They are in the state and the messages of the app, which somebody may log.
#[tokio::test]
async fn debug_texts_of_the_setup_name_nobody() {
    let computer = Computer::new();
    let dir = computer.root.path().join("chell").join("Portal");
    let mut app = computer.at_work(&dir).await;
    app.setup.company = Some(dir.clone());
    app.setup.error = Some("Chell may not write there.".into());
    app.setup.task_search = "Johnson".into();
    assert!(
        app.connect
            .connected_as
            .as_deref()
            .unwrap()
            .contains("Chell")
    );
    let mut texts = vec![format!("{:?}", app.setup), format!("{:?}", app.connect)];
    app.connect = crate::app::ConnectForm::new("");
    let mut waiting = vec![app.connect_with_stored_token(), app.look_into_folder()];
    while let Some(task) = waiting.pop() {
        for message in harvest_stub::messages(task).await {
            texts.push(format!("{message:?}"));
            waiting.push(app.update(message));
        }
    }
    assert!(
        texts.iter().any(|text| text.contains("Checked(")),
        "{texts:#?}"
    );
    assert!(
        texts.iter().any(|text| text.contains("Looked(")),
        "{texts:#?}"
    );
    for text in texts {
        let lower = text.to_lowercase();
        for part in ["chell", "johnson", "@"] {
            assert!(!lower.contains(part), "{part}: {text}");
        }
    }
}
