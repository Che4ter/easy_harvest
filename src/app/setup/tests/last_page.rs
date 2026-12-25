//! What changes while the last page is open, and when its button waits.

use super::people::{assert_figures, on_the_pages};
use super::second_computer::{HISTORY, SETTINGS, arrive, first_computer};
use super::*;

const ADJUSTMENTS: &str = "overtime_adjustments.json";
pub(super) const UNUSUAL: &str = "That is unusual. Check the start day, the hours and the pensum.";

fn tick() -> Message {
    Message::WorkDay(WorkDayMsg::Tick)
}

/// `hours` of overtime are paid out in cake on 1 October 2026.
pub(super) fn write_adjustment(dir: &Path, hours: f64) {
    let text = format!(
        r#"{{"next_id":1,"years":{{"2026":[{{"id":0,"date":"2026-10-01","hours":{hours:?},"reason":"Paid in cake"}}]}}}}"#
    );
    std::fs::write(dir.join(ADJUSTMENTS), text).unwrap();
}

fn overtime(app: &EasyHarvest) -> f64 {
    match &app.setup.preview {
        Preview::Known(balance) => balance.overtime,
        other => panic!("no balance: {other:?}"),
    }
}

#[track_caller]
fn assert_overtime(app: &EasyHarvest, expected: f64) {
    let found = overtime(app);
    assert!((found - expected).abs() < 1e-6, "{found}, not {expected}");
}

/// The last page of somebody who sets up `dir` anew. It has a pensum history of 60 %, and an
/// adjustment of `hours`. All of 2026 is booked exactly.
async fn anew(computer: &Computer, dir: &Path, hours_off: f64) -> EasyHarvest {
    let first = first_computer().await;
    arrive(&first, dir, &[HISTORY]);
    write_adjustment(dir, hours_off);
    let part = hours(41.0, 60.0);
    computer.book(booked(&part, d(2026, 1, 1), d(2026, 12, 23), 0));
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose_anew(&mut app, dir).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "0", "0").await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    app
}

/// The adjustments come with the looks into the folder. On a dead drive a read after every message
/// would stop the window.
#[tokio::test]
async fn the_adjustments_are_read_with_the_folder_only() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = anew(&computer, &dir, -4.0).await;
    assert_overtime(&app, -4.0);
    write_adjustment(&dir, -6.0);
    // Nothing of page 3 happens here.
    send(&mut app, SetupMsg::FitsMe).await;
    assert_overtime(&app, -4.0);
    run(&mut app, tick()).await;
    assert_overtime(&app, -6.0);
}

/// Files have arrived just before the button: the new balance is shown before it counts.
#[tokio::test]
async fn start_does_not_save_a_balance_nobody_has_seen() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = anew(&computer, &dir, -4.0).await;
    write_adjustment(&dir, -6.0);
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert!(!files(&dir).contains_key(SETTINGS));
    assert_overtime(&app, -6.0);
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
    assert_figures(on_the_pages(&mut app).await, -6.0, 25.0);
}

#[tokio::test]
async fn adjustments_of_a_folder_chosen_before_do_not_count() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = anew(&computer, &dir, -4.0).await;
    for _ in 0..3 {
        send(&mut app, SetupMsg::Back).await;
    }
    let other = computer.root.path().join("Aperture");
    choose(&mut app, &other).await;
    for msg in [SetupMsg::Change, SetupMsg::PensumChanged("60".into())] {
        send(&mut app, msg).await;
    }
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "0", "0").await;
    assert_overtime(&app, 0.0);
    send(&mut app, SetupMsg::Finish).await;
    assert_figures(on_the_pages(&mut app).await, 0.0, 25.0);
}

/// The page can stay open over night. Then yesterday is another day.
#[tokio::test]
async fn a_new_day_asks_for_the_balance_again() {
    let computer = Computer::new();
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    let full = hours(41.0, 100.0);
    computer.book(booked(&full, d(2026, 1, 1), d(2026, 12, 22), 0));
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "0", "0").await;
    assert_overtime(&app, 0.0);
    app.clock = Clock::Fixed(d(2026, 12, 24).at_noon());
    run(&mut app, tick()).await;
    // The 23rd was not booked.
    assert_overtime(&app, -8.2);
}

/// What another computer has saved is not asked about again.
#[tokio::test]
async fn a_second_computer_is_not_warned() {
    let first = first_computer().await;
    let computer = Computer::new();
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    assert!(overtime(&app) < -1000.0, "{}", overtime(&app));
    let texts = page(&app).await;
    assert!(texts.iter().any(|text| text.starts_with("By yesterday")));
    assert!(!has(&texts, UNUSUAL), "{texts:?}");
}

const LOADING: &str = "Loading your bookings from Harvest…";
const SLOW: &str = "Harvest answers slowly. You can start anyway.";

/// Harvest can take minutes: after a while nobody has to wait for it.
#[tokio::test]
async fn start_does_not_wait_forever_for_the_balance() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    send(&mut app, SetupMsg::FitsMe).await;
    for msg in [
        SetupMsg::Since(Since::Before),
        SetupMsg::OvertimeChanged("12.5".into()),
        SetupMsg::VacationChanged("3".into()),
    ] {
        send(&mut app, msg).await;
    }
    drop(app.update(Message::Setup(SetupMsg::Next)));
    assert!(!app.can_finish());
    assert_not_shown(&app, SLOW).await;
    // This one is about a balance that is not asked for any more.
    let number = app.setup.preview_gen;
    send(&mut app, SetupMsg::PreviewIsSlow(number - 1)).await;
    assert!(!app.can_finish());

    send(&mut app, SetupMsg::PreviewIsSlow(number)).await;
    assert_shown(&app, LOADING).await;
    assert_shown(&app, SLOW).await;
    assert!(app.can_finish());
    // The answer is still used.
    let balance = Balance {
        overtime: 1.0,
        until_now: None,
        booked_days: 0.0,
        days_left: 5.0,
    };
    send(&mut app, SetupMsg::Previewed(number, Ok(balance))).await;
    assert_not_shown(&app, SLOW).await;
    assert_overtime(&app, 1.0);
    // It comes too late to say anything about time.
    send(&mut app, SetupMsg::PreviewIsSlow(number)).await;
    assert_not_shown(&app, SLOW).await;

    drop(app.update(Message::Setup(SetupMsg::TryPreview)));
    let number = app.setup.preview_gen;
    send(&mut app, SetupMsg::PreviewIsSlow(number)).await;
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
    let saved = settings_file::read(&dir).unwrap();
    assert_eq!(saved.carryover[&2026].overtime_hours, 12.5);
}

/// Enter is the orange button, but nobody confirms values on page 3 without reading them.
#[tokio::test]
async fn enter_is_the_main_button_from_page_4_on() {
    let computer = Computer::new();
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    let at = |app: &EasyHarvest| (app.setup.step, app.is_next_on_enter());
    assert_eq!(at(&app), (Some(SetupStep::Work), false));
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(at(&app), (Some(SetupStep::Start), true));
    for msg in [
        SetupMsg::Since(Since::Before),
        SetupMsg::OvertimeChanged("12.5".into()),
        SetupMsg::VacationChanged("3".into()),
    ] {
        send(&mut app, msg).await;
    }
    let is_next = |messages: &[Message]| matches!(messages, [Message::Setup(SetupMsg::Next)]);
    for field in ["12.5", "3"] {
        let messages = enter_in(&app, field).await;
        assert!(is_next(&messages), "{field}: {messages:?}");
    }
    send(&mut app, SetupMsg::Since(Since::ThisYear)).await;
    send(&mut app, SetupMsg::StartDayChanged("01.07.2026".into())).await;
    let messages = enter_in(&app, "01.07.2026").await;
    assert!(is_next(&messages), "{messages:?}");

    send(&mut app, SetupMsg::Next).await;
    assert_eq!(at(&app), (Some(SetupStep::Check), true));
    send(&mut app, SetupMsg::Next).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
    assert_eq!(at(&app), (None, false));
}
