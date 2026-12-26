//! One walk through the whole setup for each kind of person, with messages only. What page 5 says
//! has to be what the overtime and the vacation page show after "Start".

use super::question::{CALCULATED, computer_with_bookings, on, write_old_folder};
use super::*;
use crate::app::harvest_stub::{shown_vacation, shown_year, type_adjustment};
use crate::app::pensum::Row;
use crate::app::pensum::tests::json;
use crate::app::tasks::calculate_year;
use crate::app::{AdjustmentMsg, ExtraVacationMsg, StatsMsg, VacationMsg};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::pensum_history::Carried;

const JANUARY: (i32, u32, u32) = (2027, 1, 4);

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The overtime and the vacation days left on their pages, each loaded anew.
pub(super) async fn on_the_pages(app: &mut EasyHarvest) -> (f64, f64) {
    for message in [
        Message::Nav(NavMsg::PageChanged(Page::Stats)),
        Message::Stats(StatsMsg::Refresh),
        Message::Nav(NavMsg::PageChanged(Page::Vacation)),
        Message::Vacation(VacationMsg::Refresh),
    ] {
        run(app, message).await;
    }
    assert_eq!(app.notices.text(), None);
    let balance = shown_year(app).unwrap().balance.total_balance;
    let vacation = shown_vacation(app).unwrap().days_remaining;
    let inputs = app.year_inputs(Person::Own, app.vacation.year).unwrap();
    let booked = BookedHours::of(&app.vacation.entries);
    let (_, there) = calculate_year(&booked, &inputs, app.now.date());
    let there = there.days_remaining;
    assert!(close(vacation, there), "{vacation} {there}");
    (balance, vacation)
}

fn previewed(app: &EasyHarvest) -> Balance {
    match app.preview() {
        Preview::Known(balance) => balance,
        other => panic!("no balance: {other:?}"),
    }
}

/// Presses "Start" and compares the pages with page 5: today is booked exactly, so it changes
/// nothing. Returns what they show.
pub(super) async fn start_and_compare(app: &mut EasyHarvest) -> (f64, f64) {
    let said = previewed(app);
    send(app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), step(app).0), (None, None));
    let shown = on_the_pages(app).await;
    let is_same = close(said.overtime, shown.0) && close(said.days_left, shown.1);
    assert!(is_same, "page 5: {said:?}, the pages: {shown:?}");
    shown
}

pub(super) fn assert_figures(shown: (f64, f64), overtime: f64, days: f64) {
    let is_right = close(shown.0, overtime) && (shown.1 - days).abs() < 0.005;
    assert!(
        is_right,
        "{shown:?} instead of {overtime} h and {days} days"
    );
}

/// The app is started again on `day`; the figures of its pages.
async fn again_on(computer: &mut Computer, dir: &Path, day: (i32, u32, u32)) -> (f64, f64) {
    computer.day = d(day.0, day.1, day.2);
    let mut app = computer.begin(dir, true);
    assert!(!app.is_setup_open());
    run(&mut app, Message::LoadProfile).await;
    on_the_pages(&mut app).await
}

/// What Chell enters on pages 1 and 2.
pub(super) async fn new_person(computer: &Computer) -> (std::path::PathBuf, EasyHarvest) {
    let dir = computer.root.path().join("Portal");
    let app = computer.at_work(&dir).await;
    (dir, app)
}

#[tokio::test]
async fn somebody_new_this_year() {
    let mut computer = Computer::new();
    computer.book(booked(&hours(41.0, 100.0), d(2026, 7, 1), d(2027, 1, 4), 0));
    let (dir, mut app) = new_person(&computer).await;
    for msg in [
        SetupMsg::FitsMe,
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged("01.07.2026".into()),
        SetupMsg::Next,
    ] {
        send(&mut app, msg).await;
    }
    assert_shown(&app, "The app counts from 1 July 2026.").await;
    assert_shown(
        &app,
        "By yesterday that gives 0.0 h overtime. 0 vacation days are booked this year, 12.6 are left.",
    )
    .await;
    // 25 × 184 ÷ 365.
    assert_figures(start_and_compare(&mut app).await, 0.0, 12.60);
    let saved = settings_file::read(&dir).unwrap();
    assert_eq!(saved.first_work_day, Some(d(2026, 7, 1)));
    assert!(!saved.carryover.values().any(|entry| entry.is_user_defined));
    assert_eq!(json(&dir, "pensum_history.json")["own"]["initial"], 1.0);

    let shown = again_on(&mut computer, &dir, JANUARY).await;
    assert_figures(shown, 0.0, 37.60);
}

/// 60 % is right for today; that it was 100 % until June is added later.
#[tokio::test]
async fn somebody_whose_pensum_changed_this_year() {
    let mut computer = Computer::new();
    let mut entries = booked(&hours(42.0, 100.0), d(2026, 1, 1), d(2026, 6, 30), 0);
    entries.extend(booked(&hours(42.0, 60.0), d(2026, 7, 1), d(2027, 1, 4), 0));
    computer.book(entries);
    let (dir, mut app) = new_person(&computer).await;
    for msg in [
        SetupMsg::Change,
        SetupMsg::WeekChanged("42".into()),
        SetupMsg::PensumChanged("60".into()),
        SetupMsg::FitsMe,
    ] {
        send(&mut app, msg).await;
    }
    say_before(&mut app, "12.5", "3").await;
    assert_shown(&app, "You work 25.2 h a week: 60 % of 42 h.").await;
    start_and_compare(&mut app).await;

    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Settings))).await;
    for msg in [
        PensumMsg::EditOpen(Person::Own, Row::Start),
        PensumMsg::PercentageChanged("100".into()),
        PensumMsg::Save,
        PensumMsg::AddOpen(Person::Own),
        PensumMsg::DateChanged("01.07.2026".into()),
        PensumMsg::PercentageChanged("60".into()),
        PensumMsg::Save,
    ] {
        run(&mut app, Message::Pensum(msg)).await;
    }
    assert_figures(on_the_pages(&mut app).await, 12.5, 28.0);
    let own = &json(&dir, "pensum_history.json")["own"];
    assert_eq!(own["initial"], 1.0);
    assert_eq!(own["typed_vacation"]["2026"]["vacation_days"], 3.0);

    let shown = again_on(&mut computer, &dir, JANUARY).await;
    assert_figures(shown, 12.5, 53.0);
}

/// Chell since 2012, with bookings since 2024 and 5 days off this year, at the end of the setup.
async fn long_time_employee(computer: &Computer) -> (std::path::PathBuf, EasyHarvest) {
    let full = hours(41.0, 100.0);
    let mut entries = booked(&full, d(2024, 1, 1), d(2025, 12, 31), 25);
    entries.extend(booked(&full, d(2026, 1, 1), d(2027, 1, 4), 5));
    computer.book(entries);
    let (dir, mut app) = new_person(computer).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "17.6", "10").await;
    (dir, app)
}

#[tokio::test]
async fn somebody_who_is_there_for_a_long_time() {
    let mut computer = Computer::new();
    let (dir, mut app) = long_time_employee(&computer).await;
    for text in [
        "The app counts from 1 January 2026, with 17.6 h overtime and 10 vacation days from before.",
        "By yesterday that gives +17.6 h overtime. 5 vacation days are booked this year, 30 are left.",
    ] {
        assert_shown(&app, text).await;
    }
    assert_figures(start_and_compare(&mut app).await, 17.6, 30.0);
    let saved = settings_file::read(&dir).unwrap();
    assert_eq!(saved.carryover[&2026].overtime_hours, 17.6);
    assert!(saved.carryover[&2026].is_user_defined);

    let shown = again_on(&mut computer, &dir, JANUARY).await;
    assert_figures(shown, 17.6, 55.0);
    let asked = computer.years_asked();
    assert!(asked.iter().all(|year| *year >= 2026), "{asked:?}");
}

/// For somebody new, on a second computer, and for somebody who answers in the settings.
#[tokio::test]
async fn the_last_page_shows_what_the_pages_show_after_saving() {
    let first = Computer::new();
    let (dir, mut app) = long_time_employee(&first).await;
    assert_figures(start_and_compare(&mut app).await, 17.6, 30.0);
    drop(app);

    let second = Computer::new();
    second.book(booked(&hours(41.0, 100.0), d(2026, 1, 1), d(2027, 1, 4), 5));
    let default = second.root.path().join("default");
    let mut app = second.start(&default, false).await;
    choose(&mut app, &dir).await;
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_figures(start_and_compare(&mut app).await, 17.6, 30.0);

    let mut third = computer_with_bookings();
    let dir = third.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut third, &dir, (2026, 12, 23)).await;
    send(&mut app, SetupMsg::AnswerStart).await;
    say_before(&mut app, "12.5", "3").await;
    assert_figures(start_and_compare(&mut app).await, 12.5 + 1.37, 23.0);
}

#[tokio::test]
async fn somebody_who_starts_with_the_app_in_january() {
    let mut computer = Computer::new();
    computer.day = d(2027, 1, 4);
    computer.book(booked(&hours(41.0, 100.0), d(2026, 1, 1), d(2027, 1, 4), 5));
    let (dir, mut app) = new_person(&computer).await;
    send(&mut app, SetupMsg::FitsMe).await;
    assert_shown(&app, "Before 2027").await;
    send(&mut app, SetupMsg::Since(Since::Before)).await;
    assert_shown(
        &app,
        "The app counts from 1 January 2027. What did you have left on 31 December 2026?",
    )
    .await;
    say_before(&mut app, "-4.5", "3").await;
    assert_shown(
        &app,
        "The app counts from 1 January 2027, with -4.5 h overtime and 3 vacation days from before.",
    )
    .await;
    assert_figures(start_and_compare(&mut app).await, -4.5, 28.0);
    let saved = settings_file::read(&dir).unwrap();
    assert_eq!(saved.first_work_day, Some(d(2027, 1, 1)));
    let asked = computer.years_asked();
    assert!(asked.iter().all(|year| *year == 2027), "{asked:?}");
}

/// The first computer knows an adjustment and extra days too: page 5 of the second one has them.
#[tokio::test]
async fn a_second_computer() {
    let mut first = Computer::new();
    let (dir, mut app) = long_time_employee(&first).await;
    send(&mut app, SetupMsg::Finish).await;
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Stats))).await;
    let payout = ["31.03.2026", "-16", "Overtime payout (paid in cake)"];
    type_adjustment(&mut app, Person::Own, payout);
    run(
        &mut app,
        Message::Adjustment(Person::Own, AdjustmentMsg::Save),
    )
    .await;
    for msg in [
        ExtraVacationMsg::Open(Person::Own),
        ExtraVacationMsg::DaysChanged("2".into()),
        ExtraVacationMsg::NoteChanged("Test subject of the year".into()),
        ExtraVacationMsg::Save,
    ] {
        run(&mut app, Message::ExtraVacation(msg)).await;
    }
    drop(app);
    let shown = again_on(&mut first, &dir, (2026, 12, 23)).await;
    assert_figures(shown, 1.6, 32.0);
    let before = files(&dir);

    let second = Computer::new();
    second.book(booked(&hours(41.0, 100.0), d(2026, 1, 1), d(2027, 1, 4), 5));
    let mut app = second
        .start(&second.root.path().join("default"), false)
        .await;
    choose(&mut app, &dir).await;
    connect(&mut app).await;
    assert_eq!(
        step(&app),
        (Some(SetupStep::Check), SetupReason::SecondComputer)
    );
    for text in [
        "This folder is set up already.",
        "The app counts from 1 January 2026, with 17.6 h overtime and 10 vacation days from before.",
        "By yesterday that gives +1.6 h overtime. 5 vacation days are booked this year, 32 are left.",
    ] {
        assert_shown(&app, text).await;
    }
    assert_eq!(files(&dir), before);
    assert_figures(start_and_compare(&mut app).await, 1.6, 32.0);
    assert_eq!(files(&dir), before);
}

/// Bookings of last year that came late and an adjustment of 2024 that has just arrived are in the
/// balance.
#[tokio::test]
async fn a_second_computer_with_years_before() {
    let mut first = Computer::new();
    first.day = d(2024, 12, 20);
    let full = hours(41.0, 100.0);
    first.book(booked(&full, d(2024, 7, 1), d(2026, 12, 23), 40));
    let (dir, mut app) = new_person(&first).await;
    finish_from(&mut app, "01.07.2024").await;
    drop(app);
    again_on(&mut first, &dir, (2026, 12, 23)).await;
    let late = r#"{"next_id":1,"years":{"2024":[{"id":0,"date":"2024-10-01","hours":-4.0,"reason":"Paid in cake"}]}}"#;
    std::fs::write(dir.join("overtime_adjustments.json"), late).unwrap();

    let second = Computer::new();
    let mut entries = booked(&full, d(2024, 7, 1), d(2026, 12, 23), 40);
    entries.push((d(2025, 5, 3), booked_json("2025-05-03", 6.0, 1)));
    second.book(entries);
    let mut app = second
        .start(&second.root.path().join("default"), false)
        .await;
    choose(&mut app, &dir).await;
    connect(&mut app).await;
    assert_shown(&app, "The app counts from 1 July 2024.").await;
    let shown = start_and_compare(&mut app).await;
    // Half of 2024, a leap year.
    let first_days = 25.0 * 184.0 / 366.0;
    assert_figures(shown, 2.0, first_days + 50.0 - 40.0);
}

/// The settings are lost, the history of the years before is not: 60 % of 41 h, with 2 extra days.
#[tokio::test]
async fn somebody_who_sets_up_a_folder_with_a_history_anew() {
    let mut first = Computer::new();
    first.day = d(2025, 12, 19);
    let part = hours(41.0, 60.0);
    first.book(booked(&part, d(2025, 1, 1), d(2027, 1, 4), 5));
    let (dir, mut app) = new_person(&first).await;
    for msg in [SetupMsg::Change, SetupMsg::PensumChanged("60".into())] {
        send(&mut app, msg).await;
    }
    finish_from(&mut app, "01.01.2025").await;
    drop(app);
    first.day = d(2026, 12, 23);
    let mut app = first.begin(&dir, true);
    run(&mut app, Message::LoadProfile).await;
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Vacation))).await;
    for msg in [
        ExtraVacationMsg::Open(Person::Own),
        ExtraVacationMsg::DaysChanged("2".into()),
        ExtraVacationMsg::NoteChanged("For being such a good test subject".into()),
        ExtraVacationMsg::Save,
    ] {
        run(&mut app, Message::ExtraVacation(msg)).await;
    }
    drop(app);
    std::fs::remove_file(dir.join("settings.json")).unwrap();
    let before = files(&dir);

    let mut second = Computer::new();
    second.book(booked(&part, d(2026, 1, 1), d(2027, 1, 4), 5));
    let mut app = second
        .start(&second.root.path().join("default"), false)
        .await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    assert_shown(&app, "Yes, 60 % and 24.6 h a week").await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "12.5", "3").await;
    for look in [Message::WorkDay(WorkDayMsg::Tick), Message::TrayToggle] {
        run(&mut app, look).await;
        assert_eq!(step(&app), (Some(SetupStep::Check), SetupReason::First));
    }
    assert_shown(&app, "You work 24.6 h a week: 60 % of 41 h.").await;
    assert_eq!(files(&dir), before);
    assert_figures(start_and_compare(&mut app).await, 12.5, 25.0);
    let copy = "pensum_history.json.before-setup";
    assert_eq!(files(&dir)[copy], before["pensum_history.json"]);

    let shown = again_on(&mut second, &dir, JANUARY).await;
    assert_figures(shown, 12.5, 50.0);
}

#[tokio::test]
async fn somebody_who_makes_every_mistake() {
    let lookups = vec![
        accounts(&[(1, "Aperture", "forecast")]),
        accounts(&[SCIENCE]),
    ];
    let answer = tasks(&[(1, "Testing"), (7, "Vacation")]);
    let computer = Computer::with(lookups, vec![answer]);
    computer.book(booked(
        &hours(60.0, 42.0),
        d(2026, 7, 1),
        d(2026, 12, 23),
        0,
    ));
    let dir = computer.root.path().join("Portal");
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, &dir).await;

    // The account ID in the place of the token, then a token without Harvest.
    let id = ConnectMsg::TokenChanged(ApiToken::new("10254"));
    for msg in [id, ConnectMsg::Submit] {
        run(&mut app, Message::Connect(msg)).await;
    }
    assert_shown(&app, "This looks like the account ID. Paste the token.").await;
    connect_with(&mut app).await;
    let error = app.connect.error.clone().unwrap_or_default();
    let text = "This token belongs to an account without Harvest";
    assert!(error.starts_with(text), "{error}");
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));

    // Week and pensum mixed up: the line shows it.
    for msg in [
        SetupMsg::Change,
        SetupMsg::WeekChanged("60".into()),
        SetupMsg::PensumChanged("42".into()),
    ] {
        send(&mut app, msg).await;
    }
    assert_shown(&app, "You work 25.2 h a week: 42 % of 60 h.").await;
    for msg in [
        SetupMsg::WeekChanged("42".into()),
        SetupMsg::PensumChanged("60".into()),
        SetupMsg::FitsMe,
    ] {
        send(&mut app, msg).await;
    }

    // The app ends here and starts again: the token is known, the rest is asked again.
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    drop(app);
    assert!(files(&dir).is_empty());
    let mut app = computer.start(&dir, true).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    for msg in [
        SetupMsg::Next,
        SetupMsg::Change,
        SetupMsg::WeekChanged("42".into()),
        SetupMsg::PensumChanged("60".into()),
        SetupMsg::FitsMe,
    ] {
        send(&mut app, msg).await;
    }

    // Hired in July, but "Before 2026": the red line tells it.
    let unusual = "That is unusual. Check the start day, the hours and the pensum.";
    say_before(&mut app, "0", "0").await;
    assert_shown(&app, unusual).await;
    for msg in [
        SetupMsg::Back,
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged("01.07.2026".into()),
        SetupMsg::Next,
    ] {
        send(&mut app, msg).await;
    }
    assert_not_shown(&app, unusual).await;
    assert_figures(start_and_compare(&mut app).await, 0.0, 12.60);
    let saved = settings_file::read(&dir).unwrap();
    assert!(!saved.carryover.values().any(|entry| entry.is_user_defined));
}

/// Settings without a start day, but with a carryover into this year that was typed earlier: it
/// counts, also for "In 2026 or later", so page 5 says it. Its vacation is known in hours only, so
/// the days follow the week of page 3.
#[tokio::test]
async fn somebody_whose_carryover_was_typed_before_the_start_day() {
    for (week, brought, left) in [(41.0, 5, 17.60), (20.5, 10, 22.60)] {
        let folder = tempfile::tempdir().unwrap();
        let mut settings = Settings::new(folder.path().to_path_buf());
        settings.account_id = "999".into();
        let typed = Carried {
            vacation_days: 5.0,
            overtime_hours: 130.0,
        };
        let entry = YearCarryover::typed(2026, typed, &hours(41.0, 100.0));
        settings.carryover.insert(2026, entry);
        settings_file::save(&settings).unwrap();
        let computer = Computer::new();
        let full = hours(week, 100.0);
        computer.book(booked(&full, d(2026, 7, 1), d(2026, 12, 23), 0));
        let mut app = computer.start(folder.path(), true).await;
        connect(&mut app).await;
        for msg in [
            SetupMsg::Change,
            SetupMsg::WeekChanged(week.to_string()),
            SetupMsg::FitsMe,
            SetupMsg::Since(Since::ThisYear),
            SetupMsg::StartDayChanged("01.07.2026".into()),
            SetupMsg::Next,
        ] {
            send(&mut app, msg).await;
        }
        let text = format!(
            "The app counts from 1 July 2026, with 130 h overtime and {brought} vacation days from before."
        );
        assert_shown(&app, &text).await;
        let unusual = "That is unusual. Check the start day, the hours and the pensum.";
        assert_not_shown(&app, unusual).await;
        assert_figures(start_and_compare(&mut app).await, 130.0, left);
    }
}
