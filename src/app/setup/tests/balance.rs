//! Since when to count, the balance before anything is saved, and the end of the setup.

use super::people::{assert_figures, on_the_pages};
use super::second_computer::{arrive, first_computer};
use super::*;
use crate::app::pensum::tests::{json, state_of};

const LOADING: &str = "Loading your bookings from Harvest…";
const UNUSUAL: &str = "That is unusual. Check the start day, the hours and the pensum.";
const FACTS: &str = "employment.json";

/// Somebody new on page 4, on 23.12.2026.
async fn start_page() -> (Computer, std::path::PathBuf, EasyHarvest) {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start), "{:?}", app.setup);
    (computer, dir, app)
}

/// Chell at 41 h and 100 %, booked exactly from `start` to yesterday.
fn exactly_from(start: Date) -> Vec<(Date, String)> {
    booked(&hours(41.0, 100.0), start, d(2026, 12, 22), 0)
}

fn overtime(app: &EasyHarvest) -> f64 {
    match app.preview() {
        Preview::Known(balance) => balance.overtime,
        other => panic!("no balance: {other:?}"),
    }
}

// ── Page 4 ───────────────────────────────────────────────────────────────────

#[tokio::test]
async fn the_page_asks_when_somebody_started_and_then_for_what_is_needed() {
    let (_computer, dir, mut app) = start_page().await;
    for text in [
        "Step 4 of 5",
        "When did you start at this company?",
        "Before 2026",
        "In 2026 or later",
    ] {
        assert_shown(&app, text).await;
    }
    // Without an answer the button does nothing.
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    assert_not_shown(&app, "Your first work day").await;
    assert_not_shown(&app, "Overtime").await;

    send(&mut app, SetupMsg::Since(Since::Before)).await;
    for text in [
        "The app counts from 1 January 2026. What did you have left on 31 December 2025?",
        "Overtime",
        "hours",
        "Missing hours with a minus, for example -4.5",
        "Vacation",
        "days",
        "Nothing left: enter 0. Not known yet: enter 0 and correct it later in Settings → Carryover.",
    ] {
        assert_shown(&app, text).await;
    }
    send(&mut app, SetupMsg::Next).await;
    assert_shown(&app, "Enter the hours, or 0.").await;
    send(&mut app, SetupMsg::OvertimeChanged("12,5".into())).await;
    assert_not_shown(&app, "Enter the hours, or 0.").await;
    send(&mut app, SetupMsg::Next).await;
    assert_shown(&app, "Enter the days, or 0.").await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));

    // The error was about the other answer.
    send(&mut app, SetupMsg::Since(Since::ThisYear)).await;
    assert_not_shown(&app, "Enter the days, or 0.").await;
    assert_not_shown(&app, "Overtime").await;
    assert_shown(&app, "Your first work day").await;
    let text = "Overtime and your vacation days count from this day. Vacation booked earlier in that year is deducted too.";
    assert_shown(&app, text).await;
    send(&mut app, SetupMsg::StartDayChanged("31.12.2025".into())).await;
    send(&mut app, SetupMsg::Next).await;
    let text = "That is before 2026. Choose \"Before 2026\" above.";
    assert_shown(&app, text).await;
    assert!(files(&dir).is_empty(), "{:?}", files(&dir));
}

/// The rows of pixels the texts and the red border take on the page: first and last.
async fn rows(app: &EasyHarvest, texts: [&str; 2]) -> [(usize, usize); 3] {
    let view = app.view(iced::window::Id::unique());
    let (found, picture) = drawn_on(view, iced::Size::new(520.0, 1000.0)).await;
    let [label, sentence] = texts.map(|text| {
        let place = found.iter().find(|(shown, _)| shown == text);
        let place = place.unwrap_or_else(|| panic!("{text}: {found:?}")).1;
        let place = place.snap().unwrap();
        let row = |y: u32| usize::try_from(y).unwrap();
        (row(place.y), row(place.y + place.height))
    });
    let red = crate::ui::theme::DANGER.into_rgba8();
    // Between two rows of pixels the border is a part of its colour in each.
    let is_red = |dot: &[u8; 3]| dot.iter().zip(red).all(|(is, red)| is.abs_diff(red) < 60);
    // A border is a long line, a letter is not.
    let is_border = |row: &Vec<[u8; 3]>| row.split(|dot| !is_red(dot)).any(|run| run.len() > 40);
    let mut borders = (0..picture.len()).filter(|y| is_border(&picture[*y]));
    let first = borders.next().unwrap_or_else(|| panic!("no red border"));
    [label, sentence, (first, borders.next_back().unwrap())]
}

/// Both fields want a number, so the page shows which one is meant.
#[tokio::test]
async fn what_is_wrong_is_said_below_its_field() {
    let (_computer, _dir, mut app) = start_page().await;
    let hours = |v: &str| SetupMsg::OvertimeChanged(v.into());
    let days = |v: &str| SetupMsg::VacationChanged(v.into());
    let since = SetupMsg::Since;
    for (typed, sentence, below) in [
        (
            vec![since(Since::Before)],
            "Enter the hours, or 0.",
            "Overtime",
        ),
        (
            vec![hours("5000"), days("3")],
            "Enter -1000 to 1000 hours.",
            "Overtime",
        ),
        (
            vec![hours("12.5"), days("")],
            "Enter the days, or 0.",
            "Vacation",
        ),
        (vec![days("101")], "Enter -100 to 100 days.", "Vacation"),
        (
            vec![
                since(Since::ThisYear),
                SetupMsg::StartDayChanged("soon".into()),
            ],
            "Enter the day like 01.07.2026.",
            "Your first work day",
        ),
    ] {
        for msg in typed {
            send(&mut app, msg).await;
        }
        send(&mut app, SetupMsg::Next).await;
        let [label, sentence, border] = rows(&app, [below, sentence]).await;
        assert!(
            border.0 < label.0 && label.1 < border.1,
            "{below}: {border:?}"
        );
        assert!(border.1 - border.0 < 40, "one field: {border:?}");
        let gap = sentence.0.checked_sub(border.1);
        assert!(
            gap.is_some_and(|gap| gap < 10),
            "{below}: {border:?} {sentence:?}"
        );
    }
}

/// "Back" goes one page back and forgets nothing.
#[tokio::test]
async fn back_leads_through_the_pages_with_everything_typed() {
    let (_computer, _dir, mut app) = start_page().await;
    send(&mut app, SetupMsg::Back).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    for msg in [
        SetupMsg::Change,
        SetupMsg::PensumChanged("60".into()),
        SetupMsg::FitsMe,
    ] {
        send(&mut app, msg).await;
    }
    say_before(&mut app, "12.5", "3").await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    send(&mut app, SetupMsg::Back).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    assert_eq!(app.setup.start.overtime_input, "12.5");
    send(&mut app, SetupMsg::Back).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_shown(&app, "Yes, 60 % and 24.6 h a week").await;
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.start.vacation_input, "3");
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
}

/// The year is that of the opening: what was left at the end of 2025 is not from 2026.
#[tokio::test]
async fn midnight_does_not_change_the_year_of_the_page() {
    let (computer, dir, mut app) = start_page().await;
    let next = d(2027, 1, 1);
    app.clock = Clock::Fixed(next.at_noon());
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.now.date(), next);
    assert_shown(&app, "Before 2026").await;
    computer.book(booked(
        &hours(41.0, 100.0),
        d(2026, 1, 1),
        d(2026, 12, 31),
        5,
    ));
    say_before(&mut app, "12.5", "3").await;
    // The year that has ended is in it: 12.5 h, and 25 + 3 - 5 of its days beside the new 25.
    assert_shown(
        &app,
        "By yesterday that gives +12.5 h overtime. 0 vacation days are booked this year, 48 are left.",
    )
    .await;
    assert_eq!(computer.years_asked(), [2026, 2027]);
    send(&mut app, SetupMsg::Finish).await;
    let saved = own_in(&dir);
    assert_eq!(saved.first_work_day, Some(d(2026, 1, 1)));
    assert_eq!(saved.figures[&2026].origin, FigureOrigin::Typed);
    // The pages go with it. 1 January is a holiday, so today changes nothing.
    assert_eq!((app.stats.year(), app.vacation.year), (2027, 2027));
    assert_eq!((app.billable.year, app.project_tracking.year), (2027, 2027));
    assert_figures(on_the_pages(&mut app).await, 12.5, 48.0);

    // Whoever comes to the page again in the new year is asked for the new one.
    let (_computer, _dir, mut app) = start_page().await;
    send(&mut app, SetupMsg::Since(Since::Before)).await;
    send(&mut app, SetupMsg::Back).await;
    app.clock = Clock::Fixed(next.at_noon());
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.start.since, Since::Open);
    assert_shown(&app, "Before 2027").await;
}

// ── The balance ──────────────────────────────────────────────────────────────

#[tokio::test]
async fn everything_is_said_again_with_the_balance() {
    let (computer, _dir, mut app) = start_page().await;
    computer.book(booked(
        &hours(41.0, 100.0),
        d(2026, 1, 1),
        d(2026, 12, 22),
        10,
    ));
    say_before(&mut app, "12,5", "3").await;
    for text in [
        "Step 5 of 5",
        "Is this right?",
        "You work 41 h a week: 100 % of 41 h.",
        "You have 25 vacation days a year. You book them on \"Vacation\".",
        "The app counts from 1 January 2026, with 12.5 h overtime and 3 vacation days from before.",
        "By yesterday that gives +12.5 h overtime. 10 vacation days are booked this year, 18 are left.",
        "Start",
        "Back",
    ] {
        assert_shown(&app, text).await;
    }
    assert_not_shown(&app, UNUSUAL).await;
}

/// Today is not booked yet, so it does not count.
#[tokio::test]
async fn a_year_booked_exactly_until_yesterday_gives_nothing() {
    let (computer, _dir, mut app) = start_page().await;
    computer.book(exactly_from(d(2026, 1, 1)));
    say_before(&mut app, "0", "0").await;
    assert!(overtime(&app).abs() < 1e-6, "{}", overtime(&app));
    let texts = page(&app).await;
    let told = texts.iter().find(|text| text.starts_with("By yesterday"));
    assert!(
        told.unwrap()
            .starts_with("By yesterday that gives 0.0 h overtime. 0 vacation days are booked"),
        "{texts:?}"
    );
    assert_not_shown(&app, UNUSUAL).await;
}

/// Hired on 1 July, but "Before 2026" was chosen: half a year is missing.
#[tokio::test]
async fn a_wrong_start_day_shows_in_the_balance() {
    let (computer, _dir, mut app) = start_page().await;
    computer.book(exactly_from(d(2026, 7, 1)));
    say_before(&mut app, "0", "0").await;
    assert!((overtime(&app) + 1004.5).abs() < 1e-6, "{}", overtime(&app));
    assert_shown(&app, UNUSUAL).await;
    assert!(app.can_finish(), "it is a warning");

    send(&mut app, SetupMsg::Back).await;
    for msg in [
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged("01.07.2026".into()),
        SetupMsg::Next,
    ] {
        send(&mut app, msg).await;
    }
    assert!(overtime(&app).abs() < 1e-6, "{}", overtime(&app));
    assert_not_shown(&app, UNUSUAL).await;
    assert_shown(&app, "The app counts from 1 July 2026.").await;
}

#[tokio::test]
async fn many_hours_that_were_brought_along_are_not_unusual() {
    let (computer, _dir, mut app) = start_page().await;
    computer.book(exactly_from(d(2026, 1, 1)));
    say_before(&mut app, "150", "0").await;
    assert!((overtime(&app) - 150.0).abs() < 1e-6, "{}", overtime(&app));
    assert_not_shown(&app, UNUSUAL).await;
}

#[test]
fn more_than_100_hours_away_or_less_than_no_days_is_unusual() {
    let balance = |overtime, days_left| Balance {
        overtime,
        until_now: None,
        booked_days: 1.0,
        days_left,
    };
    for (overtime, days_left, brought, is_unusual) in [
        (100.0, 0.0, 0.0, false),
        (100.1, 0.0, 0.0, true),
        (-100.1, 5.0, 0.0, true),
        (250.0, 5.0, 150.0, false),
        (0.0, 5.0, 150.0, true),
        (0.0, -0.5, 0.0, true),
        // Rounding of the calculation.
        (0.0, -1e-12, 0.0, false),
    ] {
        let found = balance(overtime, days_left).is_unusual(brought);
        assert_eq!(found, is_unusual, "{overtime} {days_left} {brought}");
    }
    let one = balance(-4.25, 1.0).sentence();
    let text =
        "By yesterday that gives -4.25 h overtime. 1 vacation day is booked this year, 1 is left.";
    assert_eq!(one, text);
}

/// Hours and days are compared one by one, as they are shown.
#[test]
fn what_differs_from_until_now_is_named() {
    for (overtime, days_left, hours, days) in [
        (18.97, 30.0, ", as until now.", ""),
        (18.971, 29.999, ", as until now.", ""),
        (18.97, 23.0, ", as until now.", " Until now it was 23."),
        (5.0, 30.0, ". Until now it was +5.0 h.", ""),
        (
            5.0,
            7.6,
            ". Until now it was +5.0 h.",
            " Until now it was 7.6.",
        ),
    ] {
        let balance = Balance {
            overtime: 18.97,
            until_now: Some(UntilNow {
                overtime,
                days_left,
            }),
            booked_days: 5.0,
            days_left: 30.0,
        };
        let text = format!(
            "By yesterday that gives +18.97 h overtime{hours} 5 vacation days are booked this year, 30 are left.{days}"
        );
        assert_eq!(balance.sentence(), text);
    }
}

/// The answer to a request that was replaced is not used. One that is on its way stays right when
/// other figures are entered meanwhile.
#[tokio::test]
async fn a_late_answer_changes_nothing() {
    let (computer, _dir, mut app) = start_page().await;
    computer.book(exactly_from(d(2026, 1, 1)));
    for msg in [
        SetupMsg::Since(Since::Before),
        SetupMsg::OvertimeChanged("12.5".into()),
        SetupMsg::VacationChanged("3".into()),
    ] {
        send(&mut app, msg).await;
    }
    drop(app.update(Message::Setup(SetupMsg::Next)));
    let late = app.setup.balance.number;
    let bookings = app.update(Message::Setup(SetupMsg::TryPreview));
    assert_shown(&app, LOADING).await;
    assert!(!app.can_finish());
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    let nothing = [(2026, BookedHours::default())];
    let late = || SetupMsg::Previewed(late, Ok(nothing.clone().into()));
    send(&mut app, late()).await;
    assert_eq!(app.preview(), Preview::Loading);

    send(&mut app, SetupMsg::Back).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    send(&mut app, SetupMsg::OvertimeChanged("20".into())).await;
    drop(app.update(Message::Setup(SetupMsg::Next)));
    send(&mut app, late()).await;
    assert_eq!(app.preview(), Preview::Loading);
    finish(&mut app, bookings).await;
    assert!((overtime(&app) - 20.0).abs() < 1e-6, "{}", overtime(&app));
    assert!(app.can_finish());
}

/// Another pensum gives another balance from the same bookings.
#[tokio::test]
async fn other_numbers_need_no_new_request() {
    let (computer, _dir, mut app) = start_page().await;
    computer.book(exactly_from(d(2026, 1, 1)));
    say_before(&mut app, "0", "0").await;
    assert!(overtime(&app).abs() < 1e-6, "{}", overtime(&app));
    let asked = computer.years_asked();
    for msg in [
        SetupMsg::Back,
        SetupMsg::Back,
        SetupMsg::Change,
        SetupMsg::PensumChanged("50".into()),
        SetupMsg::FitsMe,
        SetupMsg::Next,
    ] {
        send(&mut app, msg).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert!(overtime(&app) > 900.0, "{}", overtime(&app));
    assert_eq!(computer.years_asked(), asked);
}

#[tokio::test]
async fn without_harvest_the_setup_can_be_finished_all_the_same() {
    let (computer, dir, mut app) = start_page().await;
    *computer.bookings.lock().unwrap() = Err(503);
    say_before(&mut app, "12.5", "3").await;
    let text = "The balance cannot be calculated now: Harvest reports a problem on its side: error 503. You can start anyway.";
    assert_shown(&app, text).await;
    assert_eq!(app.notices.text(), None, "said once");

    send(&mut app, SetupMsg::Back).await;
    send(&mut app, SetupMsg::Next).await;
    assert_shown(&app, text).await;
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
    assert_eq!(own_in(&dir).first_work_day, Some(d(2026, 1, 1)));
}

#[tokio::test]
async fn the_balance_can_be_tried_again() {
    let (computer, _dir, mut app) = start_page().await;
    *computer.bookings.lock().unwrap() = Err(503);
    say_before(&mut app, "12.5", "3").await;
    let text = "The balance cannot be calculated now: Harvest reports a problem on its side: error 503. You can start anyway.";
    assert_shown(&app, text).await;
    computer.book(exactly_from(d(2026, 1, 1)));
    send(&mut app, SetupMsg::TryPreview).await;
    assert_not_shown(&app, text).await;
    assert!((overtime(&app) - 12.5).abs() < 1e-6);
}

/// The user has not been loaded when the page opens, or that failed.
#[tokio::test]
async fn the_balance_does_not_wait_for_the_name_of_the_user() {
    let (computer, _dir, mut app) = start_page().await;
    computer.book(exactly_from(d(2026, 1, 1)));
    app.harvest_user_id = None;
    say_before(&mut app, "1", "0").await;
    assert!((overtime(&app) - 1.0).abs() < 1e-6);
}

// ── The end ──────────────────────────────────────────────────────────────────

#[tokio::test]
async fn nothing_is_written_before_the_last_button_and_then_everything() {
    let (computer, dir, mut app) = start_page().await;
    computer.book(exactly_from(d(2026, 1, 1)));
    let before = state_of(&dir);
    say_before(&mut app, "12.5", "3").await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(state_of(&dir), before);
    // What the balance was calculated from stays on its page.
    assert_eq!(app.first_work_day(Person::Own), None);
    assert!(app.settings.old_carryover.is_empty());
    assert!(app.facts_of(Person::Own).is_none());

    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), step(&app).0), (None, None));
    assert_eq!((&app.page, app.current_date), (&Page::Day, d(2026, 12, 23)));
    let saved = settings_file::read(&dir).unwrap();
    assert_eq!(saved.holiday_task_ids, [VACATION]);
    let own = &json(&dir, FACTS)["own"];
    assert_eq!(own["first_work_day"], "2026-01-01");
    assert_eq!(own["pensum"]["initial"], 1.0);
    let typed =
        serde_json::json!({ "origin": "typed", "vacation_days": 3.0, "overtime_hours": 12.5 });
    assert_eq!(own["figures"], serde_json::json!({ "2026": typed }));
    let start = app.year_inputs(Person::Own, 2026).unwrap().start;
    assert_eq!((start.vacation_days, start.overtime_hours), (3.0, 12.5));
}

/// The file with the settings cannot be written after the facts were: the folder is as before, and
/// one press saves everything as soon as it can be written.
#[tokio::test]
async fn a_save_that_fails_halfway_leaves_nothing_behind() {
    let (computer, dir, mut app) = start_page().await;
    say_before(&mut app, "12.5", "3").await;
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    drop(app.save_setup());
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    let error = app.setup.error.clone().unwrap_or_default();
    let is_told = error.starts_with("Could not save in this folder: ")
        && error.ends_with(". Check the folder, then press \"Start\" again.");
    assert!(is_told, "{error}");
    assert!(files(&dir).is_empty(), "{:?}", files(&dir));
    // Another answer is not mixed with the one that was not saved.
    assert!(app.settings.old_carryover.is_empty());
    assert_eq!(app.first_work_day(Person::Own), None);
    assert!(app.has_no_own_pensum(), "the pensum can still be corrected");
    // The reason stays, also after a look into the folder.
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_shown(&app, &error).await;
    std::fs::remove_dir(dir.join("settings.json")).unwrap();
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_shown(&app, &error).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));

    // Whoever starts the app again does not wait for files that do not come.
    let again = computer.start(&dir, true).await;
    assert_eq!(again.setup.folder, Some(FolderState::Empty));

    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
    assert_eq!(json(&dir, FACTS)["own"]["pensum"]["initial"], 1.0);
    assert_eq!(json(&dir, "settings.json")["account_id"], "10254");
}

/// Nothing of the app is in the folder after the failed save, only a file of the user.
#[tokio::test]
async fn a_save_that_fails_beside_other_files_can_be_tried_again() {
    let (_computer, dir, mut app) = start_page().await;
    std::fs::write(dir.join("notes.txt"), "The cake is a lie.").unwrap();
    say_before(&mut app, "12.5", "3").await;
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    drop(app.save_setup());
    let error = app.setup.error.clone().unwrap_or_default();
    assert!(
        error.starts_with("Could not save in this folder: "),
        "{error}"
    );
    std::fs::remove_dir(dir.join("settings.json")).unwrap();
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.setup.folder, Some(FolderState::Empty));
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_shown(&app, &error).await;

    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
    let own = &json(&dir, FACTS)["own"];
    assert_eq!(own["figures"]["2026"]["vacation_days"], 3.0);
}

/// Facts that come from another computer in the same moment are never removed.
#[tokio::test]
async fn facts_that_arrive_during_a_failed_save_stay() {
    let (_computer, dir, mut app) = start_page().await;
    say_before(&mut app, "12.5", "3").await;
    let first = first_computer().await;
    arrive(&first, &dir, &[FACTS]);
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    drop(app.save_setup());
    let of_first = json(first.path(), FACTS)["own"]["pensum"]["initial"].clone();
    assert_eq!(json(&dir, FACTS)["own"]["pensum"]["initial"], of_first);
    std::fs::remove_dir(dir.join("settings.json")).unwrap();
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder), "more may come");
}

/// The same over facts the user knows of: they are replaced first, and one press saves the rest.
#[tokio::test]
async fn a_save_over_known_facts_that_fails_halfway_goes_on_with_one_press() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    arrive(&first, &dir, &[FACTS]);
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "12.5", "3").await;
    let before = json(&dir, FACTS);
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    drop(app.save_setup());
    assert!(app.setup.error.is_some());
    assert_eq!(own_in(&dir).first_work_day, Some(d(2026, 1, 1)));
    assert_eq!(json(&dir, "employment.json.before-setup"), before);
    // The usual values in memory are again nobody's settings.
    assert!(!app.can_change_carryover());
    std::fs::remove_dir(dir.join("settings.json")).unwrap();
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
}

/// A pensum planned on another computer after the last look stays when the save fails halfway.
#[tokio::test]
async fn a_save_that_fails_halfway_leaves_a_pensum_that_arrived() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    arrive(&first, &dir, &[FACTS]);
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "12.5", "3").await;
    let planned = plan_60_percent(&dir);
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    drop(app.save_setup());
    assert!(app.setup.error.is_some());
    assert_eq!(json(&dir, FACTS)["own"]["pensum"], planned["own"]["pensum"]);
}

#[tokio::test]
async fn the_icon_is_explained_only_when_closing_hides_the_window() {
    let text = "Closing the window does not end Easy Harvest. Its icon stays beside the clock, perhaps behind the small arrow.";
    let (_computer, _dir, mut app) = start_page().await;
    say_before(&mut app, "0", "0").await;
    app.window.tray_available = false;
    assert_not_shown(&app, text).await;
    app.window.tray_available = true;
    assert_shown(&app, text).await;
}

// ── People who use the app already ───────────────────────────────────────────

/// Somebody else logs in where a start day is known: it stays, and the page says so. The figures of
/// the person before go, also the typed one, and a copy of them stays.
#[tokio::test]
async fn a_known_start_day_is_not_asked_for_after_a_log_in() {
    let folder = crate::app::pensum::tests::old_folder();
    let computer = Computer::new();
    let mut app = computer.start(folder.path(), true).await;
    connect(&mut app).await;
    assert_eq!(step(&app), (Some(SetupStep::Work), SetupReason::Login));
    assert_shown(&app, "The app counts from 1 March 2023.").await;
    let before = std::fs::read(folder.path().join(FACTS)).unwrap();
    assert_eq!(app.facts_of(Person::Own).unwrap().figures.len(), 2);
    app.setup.task = TaskChoice::NotInTheList;
    drop(app.update(Message::Setup(SetupMsg::FitsMe)));
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    assert_eq!(app.first_work_day(Person::Own), Some(d(2023, 3, 1)));
    let known = app.facts_of(Person::Own).unwrap();
    assert!(known.figures.is_empty(), "{known:?}");
    let copy = folder.path().join("employment.json.before-setup");
    assert_eq!(std::fs::read(copy).unwrap(), before);
}

/// Without one the two pages follow, beside the tabs.
#[tokio::test]
async fn a_missing_start_day_is_asked_for_after_a_log_in() {
    let folder = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(folder.path().to_path_buf());
    settings.account_id = "999".into();
    settings.total_weekly_hours = 42.0;
    settings_file::save(&settings).unwrap();
    let computer = Computer::new();
    let mut app = computer.start(folder.path(), true).await;
    connect(&mut app).await;
    assert_eq!(step(&app), (Some(SetupStep::Work), SetupReason::Login));
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    assert_tabs(&app, true).await;
    computer.book(booked(
        &hours(42.0, 100.0),
        d(2026, 1, 1),
        d(2026, 12, 22),
        0,
    ));
    let before = files(folder.path());
    say_before(&mut app, "12.5", "3").await;
    assert!((overtime(&app) - 12.5).abs() < 1e-6, "{}", overtime(&app));
    assert_eq!(files(folder.path()), before);
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    let saved = own_in(folder.path());
    assert_eq!(saved.first_work_day, Some(d(2026, 1, 1)));
    assert_eq!(saved.figures[&2026].overtime_hours, 12.5);
}
