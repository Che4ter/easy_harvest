//! More walks from page 3 to the pages after "Start": cases that are easy to get wrong.

use super::last_page::UNUSUAL;
use super::people::{assert_figures, new_person, start_and_compare};
use super::second_computer::HISTORY;
use super::*;

/// Goes on with the usual values and enters `day` as the first one.
async fn begin_on(app: &mut EasyHarvest, day: &str) {
    for msg in [
        SetupMsg::FitsMe,
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged(day.into()),
        SetupMsg::Next,
    ] {
        send(app, msg).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Check), "{:?}", app.setup);
}

/// Three afternoons off and four whole days, with less than nothing left from before.
#[tokio::test]
async fn half_days_off_and_less_than_nothing_left_from_before() {
    let computer = Computer::new();
    let mut entries = booked(&hours(41.0, 100.0), d(2026, 1, 1), d(2026, 12, 23), 4);
    for day in [d(2026, 3, 3), d(2026, 3, 4), d(2026, 3, 5)] {
        entries.retain(|(booked, _)| *booked != day);
        for task in [1, VACATION] {
            entries.push((day, entry_json(1, &day.iso(), 4.1, task, false)));
        }
    }
    computer.book(entries);
    let (_dir, mut app) = new_person(&computer).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "-12.25", "-3.5").await;
    for text in [
        "The app counts from 1 January 2026, with -12.25 h overtime and -3.5 vacation days from before.",
        "By yesterday that gives -12.25 h overtime. 5.5 vacation days are booked this year, 16 are left.",
    ] {
        assert_shown(&app, text).await;
    }
    assert_not_shown(&app, UNUSUAL).await;
    assert_figures(start_and_compare(&mut app).await, -12.25, 16.0);
}

#[tokio::test]
async fn more_vacation_than_there_is() {
    let computer = Computer::new();
    let full = hours(41.0, 100.0);
    computer.book(booked(&full, d(2026, 1, 1), d(2026, 12, 23), 20));
    let (_dir, mut app) = new_person(&computer).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "0", "-10").await;
    assert_shown(&app, UNUSUAL).await;
    assert_figures(start_and_compare(&mut app).await, 0.0, -5.0);
}

/// Nothing is over yet, so there is only what was brought along and the days of the year.
#[tokio::test]
async fn somebody_who_starts_with_the_app_on_new_year() {
    let mut computer = Computer::new();
    computer.day = d(2027, 1, 1);
    let (_dir, mut app) = new_person(&computer).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "3", "2").await;
    assert_shown(
        &app,
        "The app counts from 1 January 2027, with 3 h overtime and 2 vacation days from before.",
    )
    .await;
    assert_figures(start_and_compare(&mut app).await, 3.0, 27.0);
}

/// The first day of work is today or still to come: nothing is missing before it.
#[tokio::test]
async fn somebody_who_has_not_started_yet() {
    for (today, first, days) in [
        (d(2027, 1, 1), d(2027, 1, 1), 25.0),
        // 25 × 362 ÷ 365.
        (d(2027, 1, 4), d(2027, 1, 4), 24.79),
        (d(2027, 1, 4), d(2027, 2, 1), 22.88),
        (d(2026, 12, 23), d(2027, 2, 1), 0.0),
        (d(2027, 1, 4), d(2028, 1, 3), 0.0),
    ] {
        let mut computer = Computer::new();
        computer.day = today;
        computer.book(booked(&hours(41.0, 100.0), first, today, 0));
        let (dir, mut app) = new_person(&computer).await;
        begin_on(&mut app, &first.swiss()).await;
        assert_not_shown(&app, UNUSUAL).await;
        assert_figures(start_and_compare(&mut app).await, 0.0, days);
        let saved = settings_file::read(&dir).unwrap();
        assert_eq!(saved.first_work_day, Some(first));
    }
}

/// The settings are lost. The history knows 100 % until June and 60 % since, and 4 h were paid out.
#[tokio::test]
async fn a_history_with_another_pensum_before_and_an_adjustment() {
    let computer = Computer::new();
    let mut entries = booked(&hours(41.0, 100.0), d(2026, 1, 1), d(2026, 6, 30), 0);
    entries.extend(booked(
        &hours(41.0, 60.0),
        d(2026, 7, 1),
        d(2026, 12, 23),
        0,
    ));
    computer.book(entries);
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir(&dir).unwrap();
    let history = r#"{"own":{"initial":1.0,"changes":{"2026-07-01":{"percentage":0.6}},"mirrored":0.6},"members":{}}"#;
    std::fs::write(dir.join(HISTORY), history).unwrap();
    super::last_page::write_adjustment(&dir, -4.0);
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "5", "3").await;
    assert_shown(&app, "You work 24.6 h a week: 60 % of 41 h.").await;
    assert_figures(start_and_compare(&mut app).await, 1.0, 28.0);
}

/// The folder of version 1.13.0, which stored a zero for a year whose request failed. The start
/// calculates such a year again, so page 5 does too.
#[tokio::test]
async fn a_second_computer_on_a_folder_with_a_zero_of_an_old_version() {
    let computer = Computer::new();
    let full = hours(41.0, 100.0);
    let mut entries = booked(&full, d(2025, 1, 1), d(2026, 12, 23), 5);
    entries.push((d(2025, 5, 3), entry_json(1, "2025-05-03", 2.0, 1, false)));
    computer.book(entries);
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir(&dir).unwrap();
    let settings = r#"{
  "account_id": "10254",
  "total_weekly_hours": 41.0,
  "work_percentage": 1.0,
  "default_break_minutes": 60,
  "total_holiday_days_per_year": 25,
  "carryover": {
    "2026": { "holiday_hours": 0.0, "overtime_hours": 0.0, "is_user_defined": false }
  },
  "holiday_task_ids": [7],
  "first_work_day": "2025-01-01"
}"#;
    std::fs::write(dir.join("settings.json"), settings).unwrap();
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose(&mut app, &dir).await;
    connect(&mut app).await;
    assert_figures(start_and_compare(&mut app).await, 2.0, 45.0);
}
