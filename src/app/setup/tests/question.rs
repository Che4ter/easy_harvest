//! People who use the app already and have no start day: a bar asks for it once. Whoever confirms
//! what is in the fields keeps every figure to the last bit, and whoever does not answer keeps
//! every file.

use super::people::{assert_figures, on_the_pages};
use super::*;
use crate::app::Topic;
use crate::app::harvest_stub::shown_year;
use crate::app::pensum::tests::{json, state_of};
use crate::app::tasks::{calculate_year, year_balance_and_holidays};
use crate::app::{ExtraVacationMsg, StatsMsg, VacationMsg};
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::stats::{YearOverview, balance_end};

mod back;
mod later;
mod whose;

const BAR: &str = "Easy Harvest does not know from when to count. Without that nothing is carried into a new year.";
const USED: &str = "The app has used these values until now.";
const FOLDER: &str = "These values are from the settings in this folder. If somebody else used them, enter your own.";
const EARLIER: &str = "Earlier years are not calculated any more.";
pub(super) const CHRISTMAS: (i32, u32, u32) = (2026, 12, 23);
const JANUARY: (i32, u32, u32) = (2027, 1, 4);
const PAGES: [Page; 8] = [
    Page::Day,
    Page::Vacation,
    Page::Stats,
    Page::Billable,
    Page::ProjectTracking,
    Page::Bookings,
    Page::Team,
    Page::Settings,
];

/// What v1.13.0 calculated into 2026 at 80 %: 17.6 h and 10 days.
pub(super) const CALCULATED: &str = r#""2025": { "holiday_hours": 13.12, "overtime_hours": 5.5, "is_user_defined": false },
    "2026": { "holiday_hours": 65.6, "overtime_hours": 17.6, "is_user_defined": false }"#;

/// A folder as v1.13.0 leaves it, without a first work day.
pub(super) fn write_old_folder(dir: &Path, share: f64, carryover: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let settings = format!(
        r#"{{
  "account_id": "10254",
  "total_weekly_hours": 41.0,
  "work_percentage": {share:?},
  "default_break_minutes": 60,
  "total_holiday_days_per_year": 25,
  "carryover": {{ {carryover} }},
  "holiday_task_ids": [7]
}}"#
    );
    std::fs::write(dir.join("settings.json"), settings).unwrap();
}

/// A computer of Chell, who has booked 80 % of every year with a few hours more, and 5 days off.
pub(super) fn computer_with_bookings() -> Computer {
    let computer = Computer::new().connected();
    let part = hours(41.0, 80.0);
    let mut entries = Vec::new();
    for year in [2024, 2025, 2026] {
        entries.extend(booked(&part, d(year, 1, 1), d(year, 12, 31), 5));
        let evening = d(year, 3, 3);
        entries.push((evening, entry_json(1, &evening.iso(), 1.37, 1, false)));
    }
    entries.extend(booked(&part, d(2027, 1, 1), d(2027, 1, 4), 0));
    computer.book(entries);
    computer
}

/// The app in `dir` on `day`, with everything a start loads.
pub(super) async fn on(computer: &mut Computer, dir: &Path, day: (i32, u32, u32)) -> EasyHarvest {
    computer.day = d(day.0, day.1, day.2);
    let mut app = computer.begin(dir, true);
    assert_eq!((app.setup.step, &app.page), (None, &Page::Day));
    run(&mut app, Message::LoadProfile).await;
    assert_eq!(app.notices.text(), None);
    app
}

/// The figures of `year` on the overtime and the vacation page and what they are calculated from.
/// The text of a number names each of its bits.
async fn figures(app: &mut EasyHarvest, year: i32) -> Vec<String> {
    let mut messages = vec![Message::Nav(NavMsg::PageChanged(Page::Stats))];
    for _ in year..app.overtime_year {
        messages.push(Message::Stats(StatsMsg::YearPrev));
    }
    messages.push(Message::Nav(NavMsg::PageChanged(Page::Vacation)));
    for _ in year..app.vacation.year {
        messages.push(Message::Vacation(VacationMsg::YearPrev));
    }
    for message in messages {
        run(app, message).await;
    }
    assert_eq!((app.overtime_year, app.vacation.year), (year, year));
    let inputs = app.year_inputs(Person::Own, year).unwrap();
    let (_, holidays) = calculate_year(&app.vacation.entries, &inputs, app.now.date());
    // One that is not there counts as 0, like one that says so.
    let entry = app.settings.carryover.get(&year);
    let entry = entry.cloned().unwrap_or_default();
    let YearOverview { balance, months } = shown_year(app).unwrap();
    let found = vec![
        app.carried_vacation_text(Person::Own, year, &entry),
        format!("{:?}", entry.overtime_hours),
        format!("{balance:?}"),
        format!("{holidays:?}"),
        format!("{months:?}"),
        format!("{:?}", app.vacation.summary.as_ref().unwrap()),
        format!("{:?}", app.vacation_entitlement(Person::Own, year)),
        format!("{:?}", inputs.carried),
        format!("{:?}", inputs.hours),
        format!("{:?}", app.cached_expected_hours),
    ];
    // Back to this year, as after a start.
    let this = app.now.date().year();
    app.show_overtime_year(this);
    app.show_vacation_year(this);
    found
}

/// Presses "Answer", says "before" and goes to the last page.
async fn answer(app: &mut EasyHarvest) {
    for msg in [
        SetupMsg::AnswerStart,
        SetupMsg::Since(Since::Before),
        SetupMsg::Next,
    ] {
        send(app, msg).await;
    }
    let start = &app.setup.start;
    assert_eq!(app.setup.step, Some(SetupStep::Check), "{start:?}");
}

async fn finish_question(app: &mut EasyHarvest) {
    send(app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), app.setup.step), (None, None));
    assert_eq!(app.notices.text(), None);
}

fn typed(app: &EasyHarvest) -> [&str; 2] {
    let start = &app.setup.start;
    [&start.overtime_input, &start.vacation_input]
}

/// Every way the figures of 2026 can begin after v1.13.0, at 80 % and at 100 %.
fn old_folders() -> Vec<(&'static str, f64, String, [&'static str; 2])> {
    let into_2026 = |values: &str| format!(r#""2026": {{ {values} }}"#);
    let typed =
        r#""holiday_hours": 33.33, "overtime_hours": 12.345678901, "is_user_defined": true"#;
    let odd = r#""holiday_hours": 77.777777, "overtime_hours": -2058.2000000000003, "is_user_defined": false"#;
    let owed = r#""holiday_hours": -20.123, "overtime_hours": -0.1, "is_user_defined": false"#;
    let in_days = r#""holiday_days": 3.0, "overtime_hours": 1.5, "is_user_defined": false"#;
    vec![
        ("calculated", 0.8, CALCULATED.into(), ["17.6", "10"]),
        ("typed", 0.8, into_2026(typed), ["12.3457", "5.0808"]),
        ("full time", 1.0, into_2026(typed), ["12.3457", "4.0646"]),
        (
            "beyond the range",
            0.8,
            into_2026(odd),
            ["-2058.2", "11.8564"],
        ),
        ("a third", 1.0 / 3.0, into_2026(odd), ["-2058.2", "28.4553"]),
        ("owed", 0.8, into_2026(owed), ["-0.1", "-3.0675"]),
        ("in days", 0.8, into_2026(in_days), ["1.5", "3"]),
        ("nothing", 0.8, String::new(), ["0", "0"]),
    ]
}

/// The heart of the matter, with the same folder beside it where nobody ever answers.
#[tokio::test]
async fn whoever_confirms_the_fields_keeps_every_figure_to_the_last_bit() {
    for (name, share, carryover, fields) in old_folders() {
        let mut computer = computer_with_bookings();
        let [silent, dir] = ["silent", "Portal"].map(|dir| computer.root.path().join(dir));
        for dir in [&silent, &dir] {
            write_old_folder(dir, share, &carryover);
        }
        let before = figures(&mut on(&mut computer, &silent, CHRISTMAS).await, 2026).await;
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        assert_eq!(
            figures(&mut app, 2026).await,
            before,
            "{name}: the same folder"
        );
        assert_shown(&app, BAR).await;

        answer(&mut app).await;
        assert_eq!(typed(&app), fields, "{name}");
        let texts = page(&app).await;
        let is_same = |text: &String| {
            text.starts_with("By yesterday that gives ")
                && text.contains(" h overtime, as until now. ")
        };
        assert!(texts.iter().any(is_same), "{name}: {texts:?}");
        finish_question(&mut app).await;
        assert_not_shown(&app, BAR).await;
        assert_eq!(figures(&mut app, 2026).await, before, "{name}: at once");
        let saved = settings_file::read(&dir).unwrap();
        assert_eq!(saved.first_work_day, Some(d(2026, 1, 1)));
        assert_eq!(saved.holiday_task_ids, [7]);
        assert_eq!(saved.work_percentage, share, "{name}");

        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        assert_eq!(figures(&mut app, 2026).await, before, "{name}: restarted");

        // The year is over: the two are still the same, and now it is carried on.
        let last = figures(&mut on(&mut computer, &silent, JANUARY).await, 2026).await;
        let mut app = on(&mut computer, &dir, JANUARY).await;
        assert_eq!(figures(&mut app, 2026).await, last, "{name}: in January");
        let own = app.person_pensum(Person::Own).unwrap();
        let carried = Carried::from(&own.carryover[&2027]);
        let into_2027 = app.year_inputs(Person::Own, 2027).unwrap().carried;
        assert_eq!(into_2027, carried, "{name}");
        let end = format!("total_balance: {:?} }}", carried.overtime_hours);
        assert!(last[2].ends_with(&end), "{name}: {end} {}", last[2]);
        let left = format!("days_remaining: {:?},", carried.vacation_days);
        assert!(last[3].contains(&left), "{name}: {left} {}", last[3]);
    }
}

/// Years this version has calculated itself, with extra days and a payout: last year is read again
/// at every start, and the answer keeps what it left.
#[tokio::test]
async fn calculated_years_extra_days_and_adjustments_stay_too() {
    let mut computer = computer_with_bookings();
    let [silent, dir] = ["silent", "Portal"].map(|dir| computer.root.path().join(dir));
    let payout = r#"{"next_id":1,"years":{"2026":[{"id":0,"date":"2026-10-01","hours":-4.3,"reason":"Paid in cake"}]}}"#;
    let mut before = Vec::new();
    for dir in [&silent, &dir] {
        write_old_folder(dir, 0.8, CALCULATED);
        std::fs::write(dir.join("overtime_adjustments.json"), payout).unwrap();
        let mut app = on(&mut computer, dir, CHRISTMAS).await;
        run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Vacation))).await;
        for msg in [
            ExtraVacationMsg::Open(Person::Own),
            ExtraVacationMsg::DaysChanged("2.5".into()),
            ExtraVacationMsg::NoteChanged("Test subject of the year".into()),
            ExtraVacationMsg::Save,
        ] {
            run(&mut app, Message::ExtraVacation(msg)).await;
        }
        let reset = Message::Settings(SettingsMsg::CarryoverReset);
        run(&mut app, reset).await;
        let own = app.person_pensum(Person::Own).unwrap();
        assert!(!own.carryover[&2026].adopted);
        let shown = figures(&mut app, 2026).await;
        assert!(before.is_empty() || before == shown);
        before = shown;
    }
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    answer(&mut app).await;
    finish_question(&mut app).await;
    assert_eq!(figures(&mut app, 2026).await, before);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    assert_eq!(figures(&mut app, 2026).await, before);
    let last = figures(&mut on(&mut computer, &silent, JANUARY).await, 2026).await;
    let mut app = on(&mut computer, &dir, JANUARY).await;
    assert_eq!(figures(&mut app, 2026).await, last);
}

/// The figures of the walk in words: 80 % since long ago, with 17.6 h and 10 days from 2025.
#[tokio::test]
async fn from_v1_13_0_to_the_next_year() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    send(&mut app, SetupMsg::AnswerStart).await;
    assert_eq!(
        (app.setup.step, &app.page),
        (Some(SetupStep::Start), &Page::Settings)
    );
    for text in ["Before 2026", "In 2026 or later", "Day", "Settings"] {
        assert_shown(&app, text).await;
    }
    for text in ["Step 4 of 5", BAR, USED, EARLIER] {
        assert_not_shown(&app, text).await;
    }
    send(&mut app, SetupMsg::Since(Since::Before)).await;
    for text in [
        "The app counts from 1 January 2026. What did you have left on 31 December 2025?",
        USED,
        EARLIER,
    ] {
        assert_shown(&app, text).await;
    }
    assert_eq!(fields(&app).await, ["17.6", "10"]);
    send(&mut app, SetupMsg::Next).await;
    for text in [
        "The app counts from 1 January 2026, with 17.6 h overtime and 10 vacation days from before.",
        "By yesterday that gives +18.97 h overtime, as until now. 5 vacation days are booked this year, 30 are left.",
    ] {
        assert_shown(&app, text).await;
    }
    // Something else is compared with what it was.
    send(&mut app, SetupMsg::Back).await;
    send(&mut app, SetupMsg::OvertimeChanged("5".into())).await;
    send(&mut app, SetupMsg::Next).await;
    assert_shown(
        &app,
        "By yesterday that gives +6.37 h overtime. Until now it was +18.97 h. 5 vacation days are booked this year, 30 are left.",
    )
    .await;
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.step, &app.page), (None, &Page::Day));
    let own = &json(&dir, "pensum_history.json")["own"];
    let days = own["typed_vacation"]["2026"]["vacation_days"].as_f64();
    assert!((days.unwrap() - 10.0).abs() < 1e-9, "{days:?}");

    let mut app = on(&mut computer, &dir, JANUARY).await;
    assert_figures(on_the_pages(&mut app).await, 6.37, 30.0 + 25.0);
    assert_not_shown(&app, BAR).await;
}

/// This version ran in 2026 already, and nothing was carried on: 2026 is the year to ask for.
#[tokio::test]
async fn whoever_answers_in_january_gets_the_year_before_carried_on() {
    for (carryover, fields, overtime, days) in [
        (CALCULATED, ["17.6", "10"], 18.97, 30.0),
        ("", ["0", "0"], 1.37, 20.0),
    ] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, carryover);
        drop(on(&mut computer, &dir, CHRISTMAS).await);
        let mut app = on(&mut computer, &dir, JANUARY).await;
        assert_figures(on_the_pages(&mut app).await, 0.0, 25.0);
        let before = figures(&mut app, 2026).await;
        answer(&mut app).await;
        assert_eq!((app.setup.start.year, typed(&app)), (2026, fields));
        let texts = page(&app).await;
        let is_compared = |text: &String| text.contains("Until now it was 0.0 h.");
        assert!(texts.iter().any(is_compared), "{texts:?}");
        finish_question(&mut app).await;
        assert_eq!(figures(&mut app, 2026).await, before);
        assert_figures(on_the_pages(&mut app).await, overtime, days + 25.0);
    }
}

/// Something is carried into 2027 already, by v1.13.0 or typed: it stays as it is.
#[tokio::test]
async fn a_figure_of_the_new_year_is_the_one_that_is_asked_for() {
    for is_typed in [false, true] {
        let entry = format!(
            r#"{CALCULATED}, "2027": {{ "holiday_hours": 98.4, "overtime_hours": 7.77, "is_user_defined": {is_typed} }}"#
        );
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, &entry);
        // Otherwise 2026 would be asked for, the year in which this version ran first.
        drop(on(&mut computer, &dir, CHRISTMAS).await);
        let mut app = on(&mut computer, &dir, JANUARY).await;
        let before = figures(&mut app, 2027).await;
        answer(&mut app).await;
        assert_eq!((app.setup.start.year, typed(&app)), (2027, ["7.77", "15"]));
        finish_question(&mut app).await;
        assert_eq!(figures(&mut app, 2027).await, before, "typed: {is_typed}");
        let mut app = on(&mut computer, &dir, JANUARY).await;
        assert_eq!(figures(&mut app, 2027).await, before, "typed: {is_typed}");
    }
}

/// Every way out that is no answer.
#[tokio::test]
async fn whoever_does_not_answer_changes_no_file() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let shown = figures(&mut app, 2026).await;
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Stats))).await;
    let before = state_of(&dir);
    let left = |app: &EasyHarvest, page: Page| {
        assert_eq!((step(app), &app.page), ((None, SetupReason::Login), &page));
        assert_eq!(state_of(&dir), before);
    };

    // Back from the first page leads to where the bar was pressed.
    send(&mut app, SetupMsg::AnswerStart).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    send(&mut app, SetupMsg::Back).await;
    left(&app, Page::Stats);
    assert_shown(&app, BAR).await;

    // Through both pages, with other values, and page 3 behind the link.
    send(&mut app, SetupMsg::AnswerStart).await;
    say_before(&mut app, "5", "3").await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    for msg in [
        SetupMsg::ChangeOn(SetupStep::Work),
        SetupMsg::WeekChanged("30".into()),
        SetupMsg::Back,
    ] {
        send(&mut app, msg).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_shown(&app, "You work 32.8 h a week: 80 % of 41 h.").await;
    assert_eq!(state_of(&dir), before);
    send(&mut app, SetupMsg::Back).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    send(&mut app, SetupMsg::Back).await;
    left(&app, Page::Stats);

    // Another page, the settings among them.
    for page in PAGES {
        for msg in [SetupMsg::AnswerStart, SetupMsg::Since(Since::ThisYear)] {
            send(&mut app, msg).await;
        }
        run(&mut app, Message::Nav(NavMsg::PageChanged(page.clone()))).await;
        left(&app, page);
        assert_shown(&app, BAR).await;
    }

    // What was typed is not in the fields the next time.
    send(&mut app, SetupMsg::AnswerStart).await;
    assert_eq!(app.setup.start.since, Since::Open);
    assert_eq!(typed(&app), ["17.6", "10"]);
    send(&mut app, SetupMsg::Back).await;

    send(&mut app, SetupMsg::CloseStartQuestion).await;
    for page in PAGES {
        run(&mut app, Message::Nav(NavMsg::PageChanged(page.clone()))).await;
        left(&app, page);
        assert_not_shown(&app, BAR).await;
    }
    assert_eq!(figures(&mut app, 2026).await, shown);
    assert_eq!(state_of(&dir), before);
    let app = on(&mut computer, &dir, CHRISTMAS).await;
    assert_shown(&app, BAR).await;
}

#[tokio::test]
async fn the_bar_is_only_for_somebody_without_a_start_day() {
    // Somebody with one.
    let folder = old_folder();
    let computer = Computer::new().connected();
    let mut app = computer.begin(folder.path(), true);
    for page in PAGES {
        run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
        assert_not_shown(&app, BAR).await;
        send(&mut app, SetupMsg::AnswerStart).await;
        assert_eq!(app.setup.step, None);
    }

    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    for page in PAGES {
        run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
        for text in [BAR, "Answer", "×"] {
            assert_shown(&app, text).await;
        }
    }
    // The data of a member.
    app.team_settings
        .members
        .push(crate::app::tests::team_member(9, "Wheatley"));
    app.impersonating = Some(9);
    app.page = Page::Stats;
    assert_not_shown(&app, BAR).await;
    app.impersonating = None;
    assert_shown(&app, BAR).await;
    // The setup, or nobody is connected.
    app.setup.step = Some(SetupStep::Work);
    assert_not_shown(&app, BAR).await;
    app.setup.step = None;
    run(&mut app, Message::Settings(SettingsMsg::Disconnect)).await;
    assert_not_shown(&app, BAR).await;

    // The files say nothing: the history is damaged, or the settings are.
    write_old_folder(&dir, 0.8, CALCULATED);
    for file in ["pensum_history.json", "settings.json"] {
        std::fs::write(dir.join(file), "{ \"own\": ").unwrap();
        let mut app = computer.begin(&dir, true);
        app.client = Some(client("http://127.0.0.1:9"));
        app.setup.step = None;
        assert_not_shown(&app, BAR).await;
        write_old_folder(&dir, 0.8, CALCULATED);
        drop(std::fs::remove_file(dir.join("pensum_history.json")));
    }
}

/// Another computer has answered while the pages are open here: its answer stays.
#[tokio::test]
async fn an_answer_of_another_computer_wins() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    answer(&mut app).await;
    let mut other = on(&mut computer, &dir, CHRISTMAS).await;
    send(&mut other, SetupMsg::AnswerStart).await;
    say_before(&mut other, "3", "2").await;
    finish_question(&mut other).await;
    let before = json(&dir, "settings.json");
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!(step(&app), (None, SetupReason::Login));
    assert_eq!(json(&dir, "settings.json"), before);
    assert_not_shown(&app, BAR).await;
    assert_eq!(app.settings.carryover[&2026].overtime_hours, 3.0);
}

/// Nobody is asked for the vacation task, and none is lost: one that is not in the list any more,
/// and none at all.
#[tokio::test]
async fn the_vacation_task_stays_as_it_is() {
    for (known, line) in [
        (
            vec![4321],
            "You have 25 vacation days a year. Your vacation task stays as it is.",
        ),
        (
            vec![],
            "You have 25 vacation days a year. Choose your vacation task later in Settings → Vacation task.",
        ),
    ] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        let mut settings = json(&dir, "settings.json");
        settings["holiday_task_ids"] = known.clone().into();
        std::fs::write(dir.join("settings.json"), settings.to_string()).unwrap();
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        assert!(!app.settings_form.cached_task_list.is_empty());
        answer(&mut app).await;
        assert_shown(&app, line).await;
        // A look at page 3 chooses none either.
        send(&mut app, SetupMsg::ChangeOn(SetupStep::Work)).await;
        send(&mut app, SetupMsg::Back).await;
        assert_shown(&app, line).await;
        finish_question(&mut app).await;
        let saved = settings_file::read(&dir).unwrap();
        assert_eq!(saved.holiday_task_ids, known);
    }
}

/// The links of the last page: the week is corrected on page 3, which leads back over page 4.
#[tokio::test]
async fn a_wrong_week_is_corrected_on_the_way() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    answer(&mut app).await;
    for msg in [
        SetupMsg::ChangeOn(SetupStep::Work),
        SetupMsg::WeekChanged("40".into()),
        SetupMsg::FitsMe,
    ] {
        send(&mut app, msg).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    assert_eq!(typed(&app), ["17.6", "10"]);
    send(&mut app, SetupMsg::Next).await;
    assert_shown(&app, "You work 32 h a week: 80 % of 40 h.").await;
    finish_question(&mut app).await;
    let saved = settings_file::read(&dir).unwrap();
    assert_eq!(saved.total_weekly_hours, 40.0);
    assert_eq!(saved.carryover[&2026].overtime_hours, 17.6);
}

/// Somebody else connects from the last page: that is a log in like any other.
#[tokio::test]
async fn not_you_leads_to_the_token() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    answer(&mut app).await;
    send(&mut app, SetupMsg::NotMe).await;
    assert_eq!(step(&app), (Some(SetupStep::Connect), SetupReason::Login));
}

/// Whoever logs in without a start day has the same values in the fields.
#[tokio::test]
async fn the_values_are_there_after_a_log_in_too() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let before = figures(&mut app, 2026).await;
    run(&mut app, Message::Settings(SettingsMsg::Disconnect)).await;
    connect(&mut app).await;
    for msg in [SetupMsg::FitsMe, SetupMsg::Since(Since::Before)] {
        send(&mut app, msg).await;
    }
    assert_eq!(typed(&app), ["17.6", "10"]);
    assert_shown(&app, FOLDER).await;
    send(&mut app, SetupMsg::Next).await;
    finish_question(&mut app).await;
    assert_eq!(figures(&mut app, 2026).await, before);
    // They have confirmed them.
    assert_eq!(app.setup.figures_of, FiguresOf::User);
}

/// Nothing is saved, so everything is as before, on the page and in the files.
#[tokio::test]
async fn a_save_that_fails_leaves_the_figures() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let before = figures(&mut app, 2026).await;
    let history = json(&dir, "pensum_history.json");
    answer(&mut app).await;
    let settings = std::fs::read(dir.join("settings.json")).unwrap();
    std::fs::remove_file(dir.join("settings.json")).unwrap();
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    drop(app.save_setup());
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert!(app.setup.error.is_some());
    assert_eq!(json(&dir, "pensum_history.json"), history);
    std::fs::remove_dir(dir.join("settings.json")).unwrap();
    std::fs::write(dir.join("settings.json"), settings).unwrap();
    for msg in [SetupMsg::Back, SetupMsg::Back] {
        send(&mut app, msg).await;
    }
    app.notices.clear();
    assert_eq!(figures(&mut app, 2026).await, before);
    assert_shown(&app, BAR).await;
}

/// Another computer has planned a pensum since the page was opened: only the answer is taken back.
#[tokio::test]
async fn a_save_that_fails_leaves_what_another_computer_planned() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    answer(&mut app).await;
    let planned = plan_60_percent(&dir);
    std::fs::remove_file(dir.join("settings.json")).unwrap();
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    drop(app.save_setup());
    assert!(app.setup.error.is_some());
    assert_eq!(json(&dir, "pensum_history.json"), planned);
}

/// The bar with an error and an update that is ready, also above the smallest window: the page is
/// still there, and the buttons at the right end are in one line.
#[tokio::test]
async fn several_bars_leave_room_for_the_page() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let error = "Could not load the bookings: Harvest does not answer.";
    let is_ready = "The update is ready. Close the form on Settings";
    app.notices.add(Topic::Files, error);
    app.template_form.open = true;
    crate::app::leaving::tests::download(&mut app);
    for (width, height) in [(480.0, 480.0), (520.0, 720.0)] {
        let size = iced::Size::new(width, height);
        for (page, first) in [
            (Page::Day, "Today"),
            (Page::Settings, "Harvest Web Address"),
        ] {
            app.page = page;
            let texts = drawn_on(app.view(iced::window::Id::unique()), size).await.0;
            let place = |start: &str| {
                let found = texts.iter().find(|(text, _)| text.starts_with(start));
                found.unwrap_or_else(|| panic!("{start}: {texts:?}")).1
            };
            for (text, button) in [(BAR, "Answer"), (is_ready, "Restart now")] {
                let (text, button) = (place(text), place(button));
                assert!(text.x + text.width <= button.x, "{text:?} {button:?}");
            }
            let top = place(first).y;
            let crosses = texts.iter().filter(|(text, at)| text == "×" && at.y < top);
            let ends: Vec<_> = crosses.map(|(_, at)| at.x + at.width).collect();
            assert_eq!(ends.len(), 2, "{texts:?}");
            assert_eq!(ends[0], ends[1]);
            let release = place("View release");
            assert!(release.x + release.width <= width, "{release:?}");
            for above in [place(BAR), place(error), place(is_ready)] {
                assert!(above.y + above.height < top, "{texts:?}");
            }
            assert!(top < 300.0, "{top}");
        }
    }
}

/// What is typed there is not saved before the last button, so a restart would lose it.
#[tokio::test]
async fn an_update_waits_until_the_pages_of_the_question_are_left() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    for ends in [SetupMsg::Back, SetupMsg::Finish] {
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        send(&mut app, SetupMsg::AnswerStart).await;
        send(&mut app, SetupMsg::Since(Since::Before)).await;
        crate::app::leaving::tests::download(&mut app);
        assert!(!app.is_installing(), "{ends:?}");
        let texts = crate::app::drawn::shown(&app).await;
        let waits = "The update is ready. Close the form on Settings";
        assert!(
            texts.iter().any(|text| text.starts_with(waits)),
            "{texts:?}"
        );
        if matches!(ends, SetupMsg::Finish) {
            send(&mut app, SetupMsg::Next).await;
        }
        assert!(!app.is_installing(), "{ends:?}");
        // Not `send`: that would run the installation.
        drop(app.update(Message::Setup(ends)));
        assert!(app.is_installing());
    }
}

/// A member has a start day of their own, or none.
#[tokio::test]
async fn a_member_is_not_touched_by_the_answer() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let team = r#"{ "members": [ { "harvest_user_id": 9, "display_name": "Wheatley", "work_percentage": 0.5,
        "total_holiday_days_per_year": 20, "holiday_task_ids": [],
        "carryover": { "2026": { "holiday_hours": 12.3, "overtime_hours": -7.7, "is_user_defined": false } } } ] }"#;
    std::fs::write(dir.join("team_settings.json"), team).unwrap();
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    let entry: TimeEntry =
        serde_json::from_str(&entry_json(1, "2026-05-05", 3.3, 7, false)).unwrap();
    let of_wheatley = |app: &EasyHarvest| {
        let inputs = app.year_inputs(Person::Member(9), 2026).unwrap();
        let end = balance_end(2026, app.now.date());
        let found = year_balance_and_holidays(std::slice::from_ref(&entry), end, &inputs);
        format!("{found:?}")
    };
    let before = of_wheatley(&app);
    answer(&mut app).await;
    finish_question(&mut app).await;
    assert_eq!(of_wheatley(&app), before);
}
