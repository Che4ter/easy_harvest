//! What the pages say when nothing was carried on, the year they ask for in January, and what
//! happens to an answer afterwards: an older version on another computer, the card of the
//! carryover, and the same day typed in the settings.

use super::*;

const NOTHING_LEFT: &str =
    "Nothing left: enter 0. Not known yet: enter 0 and correct it later in Settings → Carryover.";
const FIRST_OF_JANUARY: &str = "1 January keeps what is carried into that year. You can change or delete it under Carryover below.";

fn carried_nothing(year: i32) -> String {
    format!("Until now the app carried nothing into {year}. Enter what you had left, or 0.")
}

/// What this year starts with.
fn carried(app: &EasyHarvest) -> [f64; 2] {
    let year = app.now.date().year();
    let carried = app.year_inputs(Person::Own, year).unwrap().start;
    [carried.overtime_hours, carried.vacation_days]
}

async fn open_fields(app: &mut EasyHarvest) {
    for msg in [SetupMsg::AnswerStart, SetupMsg::Since(Since::Before)] {
        send(app, msg).await;
    }
}

/// v1.13.0 calculates a carryover only for somebody who opens a past year, so most have none.
#[tokio::test]
async fn the_page_says_whether_something_was_carried_on() {
    let days =
        r#""2026": { "holiday_hours": 13.12, "overtime_hours": 0.0, "is_user_defined": false }"#;
    for (carryover, day, year, has_figure) in [
        ("", CHRISTMAS, 2026, false),
        ("", JANUARY, 2027, false),
        (CALCULATED, CHRISTMAS, 2026, true),
        (days, CHRISTMAS, 2026, true),
    ] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, carryover);
        let mut app = on(&mut computer, &dir, day).await;
        open_fields(&mut app).await;
        assert_eq!(app.setup.start.year, year);
        assert_shown(&app, EARLIER).await;
        assert_not_shown(&app, NOTHING_LEFT).await;
        let texts = page(&app).await;
        assert_eq!(has(&texts, USED), has_figure, "{texts:?}");
        assert_eq!(
            has(&texts, &carried_nothing(year)),
            !has_figure,
            "{texts:?}"
        );
    }
}

/// v1.12.0 notes no first day of this version, so that is the day of the first start in January.
#[tokio::test]
async fn from_v1_12_0_in_january_the_year_with_the_figures_is_asked_for() {
    let typed_entry = CALCULATED.replace(
        "17.6, \"is_user_defined\": false",
        "17.6, \"is_user_defined\": true",
    );
    for carryover in [CALCULATED, &typed_entry] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, carryover);
        let mut app = on(&mut computer, &dir, JANUARY).await;
        let before = figures(&mut app, 2026).await;
        answer(&mut app).await;
        assert_eq!((app.setup.start.year, typed(&app)), (2026, ["17.6", "10"]));
        finish_question(&mut app).await;
        assert_eq!(figures(&mut app, 2026).await, before);
        assert_figures(on_the_pages(&mut app).await, 18.97, 55.0);
    }
}

/// Opens the folder again, or lets the running app find what another computer wrote.
async fn find(computer: &mut Computer, dir: &Path, app: EasyHarvest, runs: bool) -> EasyHarvest {
    let mut app = if runs {
        app
    } else {
        let day = app.now.date();
        drop(app);
        on(computer, dir, (day.year(), day.month(), day.day())).await
    };
    // A page is opened: what other computers wrote is taken over.
    for page in [Page::Day, Page::Stats] {
        run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
    }
    app
}

/// v1.13.0 on a second computer writes the whole `settings.json` it has in memory, which knows
/// neither the start day nor the typed carryover.
#[tokio::test]
async fn an_older_version_that_writes_its_settings_back_takes_no_figure_away() {
    for (figures_typed, runs) in [(None, false), (None, true), (Some(["12.5", "3"]), true)] {
        let case = format!("{figures_typed:?} {runs}");
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        let payout = r#"{"next_id":1,"years":{"2025":[{"id":0,"date":"2025-10-01","hours":-1.3,"reason":"Paid in cake"}]}}"#;
        std::fs::write(dir.join("overtime_adjustments.json"), payout).unwrap();
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        let before = figures(&mut app, 2026).await;
        let old_settings = std::fs::read(dir.join("settings.json")).unwrap();
        if let Some([overtime, vacation]) = figures_typed {
            send(&mut app, SetupMsg::AnswerStart).await;
            say_before(&mut app, overtime, vacation).await;
        } else {
            answer(&mut app).await;
        }
        finish_question(&mut app).await;
        let answered = figures(&mut app, 2026).await;
        assert_eq!(answered == before, figures_typed.is_none(), "{case}");
        let start = carried(&app);

        std::fs::write(dir.join("settings.json"), &old_settings).unwrap();
        let mut app = find(&mut computer, &dir, app, runs).await;
        assert_eq!(app.settings.first_work_day, None, "{case}");
        assert_eq!(
            carried(&app).map(f64::to_bits),
            start.map(f64::to_bits),
            "{case}"
        );
        assert_eq!(figures(&mut app, 2026).await[..4], answered[..4], "{case}");
        // Also after the next start, and in January.
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        assert_eq!(figures(&mut app, 2026).await[..4], answered[..4], "{case}");
        open_fields(&mut app).await;
        assert_shown(&app, USED).await;
        send(&mut app, SetupMsg::Next).await;
        finish_question(&mut app).await;
        assert_eq!(figures(&mut app, 2026).await, answered, "{case}");
    }
}

/// Then the years after the start day are not calculated until the same day is there again.
#[tokio::test]
async fn the_same_first_day_brings_the_years_back_that_an_older_version_took_away() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let old_settings = std::fs::read(dir.join("settings.json")).unwrap();
    answer(&mut app).await;
    finish_question(&mut app).await;
    let mut app = on(&mut computer, &dir, JANUARY).await;
    assert_figures(on_the_pages(&mut app).await, 18.97, 55.0);
    std::fs::write(dir.join("settings.json"), old_settings).unwrap();
    let mut app = find(&mut computer, &dir, app, true).await;
    assert_eq!(app.settings.first_work_day, None);
    type_start(&mut app, "01.01.2026").await;
    assert_figures(on_the_pages(&mut app).await, 18.97, 55.0);
}

/// What the older version took away is back, and then the first day is another one: a typed figure
/// stays with every day.
#[tokio::test]
async fn a_figure_that_came_back_stays_with_another_first_day() {
    for (day, is_in_settings, overtime, days_left) in [
        ("01.07.2026", false, 17.6, 17.6),
        ("01.05.2024", true, 18.97, 30.0),
    ] {
        for runs in [true, false] {
            let case = format!("{day}, runs: {runs}");
            let mut computer = computer_with_bookings();
            let dir = computer.root.path().join("Portal");
            write_old_folder(&dir, 0.8, CALCULATED);
            let mut app = on(&mut computer, &dir, CHRISTMAS).await;
            let old_settings = std::fs::read(dir.join("settings.json")).unwrap();
            answer(&mut app).await;
            finish_question(&mut app).await;
            std::fs::write(dir.join("settings.json"), old_settings).unwrap();
            let mut app = find(&mut computer, &dir, app, runs).await;
            assert_eq!(carried(&app).map(f64::round), [18.0, 10.0], "{case}");
            if is_in_settings {
                type_start(&mut app, day).await;
            } else {
                for msg in [
                    SetupMsg::AnswerStart,
                    SetupMsg::Since(Since::ThisYear),
                    SetupMsg::StartDayChanged(day.into()),
                    SetupMsg::Next,
                ] {
                    send(&mut app, msg).await;
                }
                finish_question(&mut app).await;
            }
            let shown = on_the_pages(&mut app).await;
            assert!((shown.0 - overtime).abs() < 0.01, "{case}: {shown:?}");
            assert!((shown.1 - days_left).abs() < 0.05, "{case}: {shown:?}");
            let mut app = on(&mut computer, &dir, CHRISTMAS).await;
            assert_eq!(on_the_pages(&mut app).await, shown, "{case}");
        }
    }
}

/// The settings of the older version can hold another week too: then every year counts with it.
#[tokio::test]
async fn another_week_that_comes_with_the_old_settings_is_noticed() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let old_settings = std::fs::read_to_string(dir.join("settings.json")).unwrap();
    answer(&mut app).await;
    finish_question(&mut app).await;
    let mut app = on(&mut computer, &dir, JANUARY).await;
    assert_figures(on_the_pages(&mut app).await, 18.97, 55.0);
    let into_2027 = |app: &EasyHarvest| app.start_into(Person::Own, 2027).unwrap().overtime_hours;
    assert!((into_2027(&app) - 18.97).abs() < 0.01);
    let other_week = old_settings.replace("41.0", "40.0");
    assert_ne!(other_week, old_settings);
    std::fs::write(dir.join("settings.json"), other_week).unwrap();
    let mut app = find(&mut computer, &dir, app, true).await;
    type_start(&mut app, "01.01.2026").await;
    assert!(into_2027(&app) > 50.0, "{}", into_2027(&app));
}

/// What the user typed or deleted last counts, not what the app had calculated before.
#[tokio::test]
async fn a_figure_that_was_changed_or_deleted_does_not_come_back() {
    for is_deleted in [false, true] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        let old_settings = std::fs::read(dir.join("settings.json")).unwrap();
        answer(&mut app).await;
        finish_question(&mut app).await;
        let (messages, left) = if is_deleted {
            (vec![SettingsMsg::CarryoverDelete(2026)], [0.0, 0.0])
        } else {
            let edit = vec![
                SettingsMsg::CarryoverEdit(2026),
                SettingsMsg::CarryoverOvertimeChanged("5".into()),
                SettingsMsg::CarryoverHolidayChanged("2".into()),
                SettingsMsg::CarryoverSave,
            ];
            (edit, [5.0, 2.0])
        };
        for msg in messages {
            run(&mut app, Message::Settings(msg)).await;
        }
        assert_eq!(carried(&app), left);
        std::fs::write(dir.join("settings.json"), &old_settings).unwrap();
        for runs in [true, false] {
            app = find(&mut computer, &dir, app, runs).await;
            assert_eq!(app.settings.first_work_day, None);
            assert_eq!(carried(&app), left, "deleted: {is_deleted}, runs: {runs}");
        }
        // Also when it is deleted only now.
        let delete = SettingsMsg::CarryoverDelete(2026);
        run(&mut app, Message::Settings(delete)).await;
        for runs in [true, false] {
            app = find(&mut computer, &dir, app, runs).await;
            assert_eq!(carried(&app), [0.0, 0.0]);
        }
    }
}

/// Types `day` under "Counts from" in the settings.
async fn type_start(app: &mut EasyHarvest, day: &str) {
    run(app, Message::Nav(NavMsg::PageChanged(Page::Settings))).await;
    assert_shown_somewhere(app, FIRST_OF_JANUARY).await;
    for msg in [
        SettingsMsg::FirstWorkDayChanged(day.into()),
        SettingsMsg::SaveProfile,
    ] {
        run(app, Message::Settings(msg)).await;
    }
    assert_eq!(app.settings_form.profile_error, None);
    let texts = whole_page(app).await;
    assert!(!texts.iter().any(|text| text.contains(FIRST_OF_JANUARY)));
}

async fn whole_page(app: &EasyHarvest) -> Vec<String> {
    crate::app::drawn::shown(app).await
}

async fn assert_shown_somewhere(app: &EasyHarvest, part: &str) {
    let texts = whole_page(app).await;
    assert!(
        texts.iter().any(|text| text.contains(part)),
        "{part}: {texts:?}"
    );
}

/// The other way to answer keeps the same figures.
#[tokio::test]
async fn the_first_of_january_typed_in_the_settings_keeps_what_was_carried() {
    for (name, share, carryover, _) in old_folders() {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, share, &carryover);
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        let before = figures(&mut app, 2026).await;
        type_start(&mut app, "01.01.2026").await;
        assert_eq!(app.settings.first_work_day, Some(d(2026, 1, 1)));
        assert_eq!(figures(&mut app, 2026).await, before, "{name}");
        let is_typed = app.typed_before(2026).is_some();
        assert_eq!(is_typed, !carryover.is_empty(), "{name}: it can be edited");
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        assert_eq!(figures(&mut app, 2026).await, before, "{name}");
    }
}

/// Another day is as before: who joined in the middle of the year brings nothing along. Neither
/// does a day that replaces another one.
#[tokio::test]
async fn another_first_day_in_the_settings_brings_nothing_along() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    type_start(&mut app, "01.07.2026").await;
    assert_eq!(carried(&app), [0.0, 0.0]);
    assert_eq!(app.typed_before(2026), None);
}

/// An official figure can come from another computer while the page is open: a field nobody touched
/// follows.
#[tokio::test]
async fn a_field_that_nobody_touched_follows_the_figure() {
    for typed_days in [None, Some("4")] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        let mut there = on(&mut computer, &dir, CHRISTMAS).await;
        open_fields(&mut app).await;
        assert_eq!(typed(&app), ["17.6", "10"]);
        if let Some(days) = typed_days {
            send(&mut app, SetupMsg::VacationChanged(days.into())).await;
        }
        for msg in [
            SettingsMsg::CarryoverYearChanged("2026".into()),
            SettingsMsg::CarryoverHolidayChanged("8".into()),
            SettingsMsg::CarryoverOvertimeChanged("12.87".into()),
            SettingsMsg::CarryoverSave,
            SettingsMsg::CarryoverSave,
        ] {
            run(&mut there, Message::Settings(msg)).await;
        }
        run(&mut app, Message::TrayToggle).await;
        assert_eq!(typed(&app), ["12.87", typed_days.unwrap_or("8")]);
        send(&mut app, SetupMsg::Next).await;
        finish_question(&mut app).await;
        assert!((carried(&app)[0] - 12.87).abs() < 1e-9);
    }
}

/// The years from an earlier first day on are asked for once.
#[tokio::test]
async fn an_earlier_first_day_needs_one_request() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, JANUARY).await;
    for msg in [SetupMsg::AnswerStart, SetupMsg::Since(Since::ThisYear)] {
        send(&mut app, msg).await;
    }
    // One request can be for more than one year.
    let requests = |computer: &Computer| {
        let paths = computer.log.all().into_iter().map(|request| request.path);
        paths.filter(|path| path.contains("from=")).count()
    };
    let mut asked = (requests(&computer), computer.years_asked().len());
    for (day, more) in [
        ("01.01.2027", (1, 1)),
        ("01.07.2026", (1, 2)),
        ("01.09.2026", (0, 0)),
    ] {
        send(&mut app, SetupMsg::StartDayChanged(day.into())).await;
        send(&mut app, SetupMsg::Next).await;
        assert_eq!(app.setup.step, Some(SetupStep::Check), "{day}");
        assert!(matches!(app.preview(), Preview::Known(_)), "{day}");
        let now = (requests(&computer), computer.years_asked().len());
        assert_eq!((now.0 - asked.0, now.1 - asked.1), more, "{day}");
        asked = now;
        send(&mut app, SetupMsg::Back).await;
    }
}

/// The figures of the person before are no answer for somebody of another account.
#[tokio::test]
async fn somebody_of_another_account_finds_empty_fields() {
    let mut computer = Computer::with(
        vec![accounts(&[MESA])],
        vec![tasks(&[(1, "Testing"), (7, "Vacation")])],
    )
    .connected();
    computer.book(booked(&hours(41.0, 80.0), d(2026, 1, 1), d(2027, 1, 4), 5));
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    answer(&mut app).await;
    send(&mut app, SetupMsg::NotMe).await;
    connect(&mut app).await;
    assert_eq!(app.account_id_in_use(), "10255");
    for msg in [SetupMsg::FitsMe, SetupMsg::Since(Since::Before)] {
        send(&mut app, msg).await;
    }
    assert_eq!(typed(&app), ["", ""]);
    let texts = page(&app).await;
    assert!(has(&texts, NOTHING_LEFT) && !has(&texts, USED), "{texts:?}");
    say_before(&mut app, "4", "2").await;
    let texts = page(&app).await;
    assert!(
        !texts.iter().any(|text| text.contains("ntil now")),
        "{texts:?}"
    );
}

/// Joined in the middle of the year: the app has carried days that are not theirs.
#[tokio::test]
async fn the_bar_with_a_day_in_this_year_compares_hours_and_days() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    for msg in [
        SetupMsg::AnswerStart,
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged("01.07.2026".into()),
        SetupMsg::Next,
    ] {
        send(&mut app, msg).await;
    }
    let texts = page(&app).await;
    let balance = texts
        .iter()
        .find(|text| text.starts_with("By yesterday"))
        .unwrap();
    assert!(balance.contains("Until now it was +18.97 h."), "{balance}");
    assert!(
        balance.ends_with(" are left. Until now it was 30."),
        "{balance}"
    );
    finish_question(&mut app).await;
    assert_eq!(app.settings.first_work_day, Some(d(2026, 7, 1)));
    assert_eq!(carried(&app), [0.0, 0.0]);
    assert_not_shown(&app, BAR).await;
    let shown = on_the_pages(&mut app).await;
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    assert_figures(on_the_pages(&mut app).await, shown.0, shown.1);
}

/// Without Harvest the last page says so, and the answer counts all the same.
#[tokio::test]
async fn an_answer_without_a_network_keeps_the_figures() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let before = figures(&mut app, 2026).await;
    app.client = Some(harvest_stub::client(harvest_stub::NOBODY));
    answer(&mut app).await;
    let texts = page(&app).await;
    let cannot = "The balance cannot be calculated now";
    assert!(
        texts.iter().any(|text| text.starts_with(cannot)),
        "{texts:?}"
    );
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), app.setup.step), (None, None));
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    assert_eq!(app.settings.first_work_day, Some(d(2026, 1, 1)));
    assert_eq!(figures(&mut app, 2026).await, before);
}

/// Without an answer too: somebody types an official figure in place of the calculated one, and the
/// older version writes the calculated one back.
#[tokio::test]
async fn a_figure_typed_without_a_start_day_survives_an_older_version_too() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let old_settings = std::fs::read(dir.join("settings.json")).unwrap();
    for msg in [
        SettingsMsg::CarryoverYearChanged("2026".into()),
        SettingsMsg::CarryoverHolidayChanged("2".into()),
        SettingsMsg::CarryoverOvertimeChanged("5".into()),
        SettingsMsg::CarryoverSave,
        SettingsMsg::CarryoverSave,
    ] {
        run(&mut app, Message::Settings(msg)).await;
    }
    assert_eq!(carried(&app), [5.0, 2.0]);
    std::fs::write(dir.join("settings.json"), old_settings).unwrap();
    for runs in [true, false] {
        app = find(&mut computer, &dir, app, runs).await;
        assert!(app.typed_before(2026).is_some());
        assert_eq!(carried(&app), [5.0, 2.0], "runs: {runs}");
    }
}

/// An official figure for a later year than that of the start day.
#[tokio::test]
async fn a_figure_typed_for_a_later_year_survives_an_older_version_too() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let old_settings = std::fs::read(dir.join("settings.json")).unwrap();
    answer(&mut app).await;
    finish_question(&mut app).await;
    for msg in [
        SettingsMsg::CarryoverYearChanged("2027".into()),
        SettingsMsg::CarryoverHolidayChanged("1".into()),
        SettingsMsg::CarryoverOvertimeChanged("7".into()),
        SettingsMsg::CarryoverSave,
    ] {
        run(&mut app, Message::Settings(msg)).await;
    }
    let mut app = on(&mut computer, &dir, JANUARY).await;
    assert_eq!(carried(&app), [7.0, 1.0]);
    std::fs::write(dir.join("settings.json"), old_settings).unwrap();
    for runs in [true, false] {
        app = find(&mut computer, &dir, app, runs).await;
        assert_eq!(app.settings.first_work_day, None);
        assert_eq!(carried(&app), [7.0, 1.0], "runs: {runs}");
    }
}

/// "Recalculate All" does not count the change any more once the figure is typed.
#[tokio::test]
async fn an_answer_takes_the_line_about_a_change_that_does_not_count_away() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    app.follow_own_booking(d(2025, 12, 30));
    assert_shown_somewhere(
        &app,
        "Your change in 2025 is not in the carryover into 2026",
    )
    .await;
    answer(&mut app).await;
    finish_question(&mut app).await;
}

/// The figure comes back while Harvest does not answer, and then the same first day is entered
/// again: that is no other day, so the figure stays.
#[tokio::test]
async fn the_same_first_day_entered_again_keeps_a_figure_that_came_back() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let old_settings = std::fs::read(dir.join("settings.json")).unwrap();
    type_start(&mut app, "01.07.2026").await;
    for msg in [
        SettingsMsg::CarryoverYearChanged("2026".into()),
        SettingsMsg::CarryoverHolidayChanged("2".into()),
        SettingsMsg::CarryoverOvertimeChanged("5".into()),
        SettingsMsg::CarryoverSave,
        SettingsMsg::CarryoverSave,
    ] {
        run(&mut app, Message::Settings(msg)).await;
    }
    let into_2026 = |app: &EasyHarvest| {
        let carried = app.year_inputs(Person::Own, 2026).unwrap().start;
        [carried.overtime_hours, carried.vacation_days]
    };
    assert_eq!(into_2026(&app), [5.0, 2.0]);
    let mut app = on(&mut computer, &dir, JANUARY).await;
    let before = on_the_pages(&mut app).await;

    app.client = Some(harvest_stub::client(harvest_stub::NOBODY));
    std::fs::write(dir.join("settings.json"), old_settings).unwrap();
    let mut app = find(&mut computer, &dir, app, true).await;
    assert_eq!(app.settings.first_work_day, None);
    type_start(&mut app, "01.07.2026").await;
    assert_eq!(into_2026(&app), [5.0, 2.0]);
    let mut app = on(&mut computer, &dir, JANUARY).await;
    assert_eq!(into_2026(&app), [5.0, 2.0]);
    let after = on_the_pages(&mut app).await;
    assert_figures(after, before.0, before.1);
}
