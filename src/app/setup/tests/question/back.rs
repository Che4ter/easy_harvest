//! The page the question was opened on, once the pages of the question are left.

use super::*;
use crate::app::AccountRequest;
use crate::app::SchemaMsg;
use crate::app::harvest_stub::{answer_to, finish as finish_task, messages};

fn is_loaded(app: &EasyHarvest) -> bool {
    let is_there = match app.page {
        Page::Day => app.day_loaded.is_some(),
        Page::Stats => shown_year(app).is_some(),
        Page::Vacation => shown_vacation(app).is_some(),
        _ => false,
    };
    is_there && !app.is_loading(&app.page)
}

/// The app right after the start with `page` open and the question over it: Harvest says who the
/// user is while the question is open, at once or, when the first request fails, to the clock.
async fn question_before_the_user(
    computer: &mut Computer,
    dir: &Path,
    page: &Page,
    is_offline: bool,
) -> EasyHarvest {
    write_old_folder(dir, 0.8, CALCULATED);
    let (year, month, day) = CHRISTMAS;
    computer.day = d(year, month, day);
    let mut app = computer.begin(dir, true);
    let mut asked = app.update(Message::LoadProfile);
    if *page != Page::Day {
        asked = app.update(Message::Nav(NavMsg::PageChanged(page.clone())));
    }
    let answers = if is_offline {
        drop(asked);
        let failed = Message::CurrentUserLoaded(Err("Harvest cannot be reached.".into()));
        vec![answer_to(&app, AccountRequest::User, failed)]
    } else {
        messages(asked).await
    };
    send(&mut app, SetupMsg::AnswerStart).await;
    for answer in answers {
        run(&mut app, answer).await;
    }
    let zero = Timestamp::from_unix_seconds(0).unwrap();
    let at = app.now_stamp.seconds_since(zero) + 61;
    app.clock = Clock::Fixed(Timestamp::from_unix_seconds(at).unwrap());
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert!(app.harvest_user_id.is_some());
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    app
}

#[tokio::test]
async fn back_loads_the_page_when_the_user_became_known_meanwhile() {
    for page in [Page::Day, Page::Stats, Page::Vacation] {
        for is_offline in [false, true] {
            let mut computer = computer_with_bookings();
            let dir = computer.root.path().join("Portal");
            let mut app = question_before_the_user(&mut computer, &dir, &page, is_offline).await;
            send(&mut app, SetupMsg::Back).await;
            assert_eq!(app.page, page);
            assert!(is_loaded(&app), "{page:?}, offline at first: {is_offline}");
        }
    }
}

/// The pages close by themselves then, which has to load the page too.
#[tokio::test]
async fn an_answer_of_another_computer_loads_the_page_before() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    let mut app = question_before_the_user(&mut computer, &dir, &Page::Day, false).await;
    assert_eq!(app.day_loaded, None);
    app.own_mut().first_work_day = Some(d(2024, 5, 1));
    run(&mut app, Message::Setup(SetupMsg::Since(Since::Before))).await;
    assert_eq!((app.setup.step, &app.page), (None, &Page::Day));
    assert!(is_loaded(&app));
}

#[tokio::test]
async fn back_shows_what_was_read_meanwhile() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let overtime = |app: &EasyHarvest| shown_year(app).unwrap().balance.total_balance;
    let open = || Message::Nav(NavMsg::PageChanged(Page::Stats));
    run(&mut app, open()).await;
    let before = overtime(&app);
    let late = d(2026, 12, 5);
    let mut all = computer.bookings.lock().unwrap().clone().unwrap();
    all.push((late, booked_json(&late.iso(), 6.0, 1)));
    computer.book(all);
    let refresh = app.update(Message::Stats(StatsMsg::Refresh));
    send(&mut app, SetupMsg::AnswerStart).await;
    finish_task(&mut app, refresh).await;
    send(&mut app, SetupMsg::Back).await;
    let after = overtime(&app);
    assert!((after - before - 6.0).abs() < 1e-9, "{before} {after}");
    run(&mut app, open()).await;
    assert!((after - overtime(&app)).abs() < 1e-9);
}

/// Harvest answers for the balance while the page about the folder is shown.
#[tokio::test]
async fn the_last_page_has_its_balance_after_the_folder_was_closed() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    for msg in [SetupMsg::AnswerStart, SetupMsg::Since(Since::Before)] {
        send(&mut app, msg).await;
    }
    let asked = app.update(Message::Setup(SetupMsg::Next));
    assert!(!app.can_finish());

    let number = dir.join("schema.json");
    let of_this_version = std::fs::read(&number).unwrap();
    std::fs::write(&number, r#"{"version":2}"#).unwrap();
    run(&mut app, Message::TrayToggle).await;
    assert!(app.is_too_old());
    finish_task(&mut app, asked).await;

    std::fs::write(&number, of_this_version).unwrap();
    run(&mut app, Message::Schema(SchemaMsg::TryAgain)).await;
    assert!(!app.is_too_old());
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert!(
        matches!(app.preview(), Preview::Known(_)),
        "{:?}",
        app.preview()
    );
    assert!(app.can_finish());
    finish_question(&mut app).await;
}
