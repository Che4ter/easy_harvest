use super::super::harvest_stub::{
    Log, NOBODY, asked, booked_json, by_year, connected, entry_json, entry_list, finish, messages,
    run, show_overtime_of, shown_year, stub, type_adjustment,
};
use super::super::pensum::entry_mut;
use super::super::pensum::tests::set_in_force;
use super::super::{
    AdjustmentMsg, Clock, Message, NavMsg, Page, SettingsMsg, StatsMsg, Task, TeamMsg, Topic,
    WorkDayMsg,
};
use super::*;
use easy_harvest_core::holidays::{YearCarryover, swiss_public_holidays};
use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage, WorkHours};
use easy_harvest_core::state::employment::{CarriedVacation, Figure};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::PersonPensum;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::stats::balance_end;
use easy_harvest_core::time::{Time, Zone};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

const SAM: Person = Person::Member(9);
const BOTH: [Person; 2] = [Person::Own, SAM];
const VACATION: i64 = 99;

fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

fn pct(percent: f64) -> Percentage {
    Percentage::new(percent / 100.0).unwrap()
}

/// `percent` before 1 July 2024, 80 % from then on.
fn reduced_in_july(percent: f64) -> Pensum {
    let mut pensum = Pensum::constant(pct(percent));
    let percentage = pct(80.0);
    let change = PensumChange { percentage };
    pensum.changes.insert(d(2024, 7, 1), change);
    pensum
}

/// Entries with exactly the hours expected of `pensum` in `year`, `extra` hours on top and
/// `days_off` days of vacation.
fn worked(pensum: &Pensum, year: i32, extra: f64, days_off: usize) -> Vec<String> {
    let hours = WorkHours {
        weekly: 41.0,
        pensum: pensum.clone(),
    };
    let holidays = swiss_public_holidays(year);
    let last = balance_end(year, d(2025, 1, 15));
    let days = std::iter::successors(Some(d(year, 1, 1)), |day| day.add_days(1));
    let mut entries: Vec<String> = days
        .take_while(|day| *day <= last)
        .map(|day| (day, hours.target(day, &holidays)))
        .filter(|(day, target)| (*target - hours.daily_hours(*day)).abs() < 1e-9)
        .enumerate()
        .map(|(n, (day, target))| {
            let task = if n < days_off { VACATION } else { 1 };
            booked_json(&day.iso(), target, task)
        })
        .collect();
    let halves = holidays.iter().filter(|h| h.half_day && h.date <= last);
    for holiday in halves {
        let target = hours.target(holiday.date, &holidays);
        entries.push(booked_json(&holiday.date.iso(), target, 1));
    }
    entries.push(booked_json(&format!("{year}-01-02"), extra, 1));
    entries
}

/// A Harvest where everyone works full time with one hour too much a year, and takes `days_off`
/// days of vacation.
fn one_hour_more(days_off: usize) -> (String, Log) {
    let full_time = Pensum::constant(pct(100.0));
    let years = (2020..=2025).map(|year| (year, worked(&full_time, year, 1.0, days_off)));
    let years: BTreeMap<_, _> = years.collect();
    stub(move |request, _| {
        by_year(request, |year| {
            years.get(&year).cloned().unwrap_or_default()
        })
    })
}

/// The app on 15 January 2025, connected to `url`: the user and Sam both started on 1 January
/// of `first_year` and have nothing stored.
fn app(dir: &Path, url: &str, first_year: i32) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.settings.team_lead_mode = true;
    app.settings.first_work_day = Date::new(first_year, 1, 1);
    app.settings.holiday_task_ids = vec![VACATION];
    app.team_settings.members.push(TeamMember {
        harvest_user_id: 9,
        display_name: "Sam".into(),
        work_percentage: 1.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![VACATION],
        first_work_day: Date::new(first_year, 1, 1),
        carryover: BTreeMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    });
    app
}

/// Changes the entry of `who` in the history and its file.
fn change(app: &mut EasyHarvest, who: Person, edit: impl FnOnce(&mut PersonPensum)) {
    app.change_history(|history| edit(entry_mut(history, who).unwrap()))
        .unwrap();
}

/// `figures` of `who`, the vacation days and the overtime, are taken over from an older version, and
/// there are no others.
fn take_over(app: &mut EasyHarvest, who: Person, figures: &[(i32, (f64, f64))]) {
    let imported = |&(into, (vacation_days, overtime_hours))| {
        let figure = Figure {
            origin: FigureOrigin::Imported,
            vacation: CarriedVacation::Days(vacation_days),
            overtime_hours,
        };
        (into, figure)
    };
    let mut known = app.employment_of(who).unwrap();
    known.figures = figures.iter().map(imported).collect();
    assert!(app.store_employment(who, &known));
}

/// Loads the past years that are missing or due to be read again.
async fn load_years(app: &mut EasyHarvest) {
    let task = app.load_missing_years();
    finish(app, task).await;
}

/// The app looks at the files, as with each page that is opened.
async fn look(app: &mut EasyHarvest) {
    let look = app.follow_other_computers_on_page();
    finish(app, look).await;
    load_years(app).await;
}

/// The figures in the fields that older versions read.
fn old_field(app: &EasyHarvest, who: Person) -> BTreeMap<i32, YearCarryover> {
    match who {
        Person::Own => app.settings.carryover.clone(),
        Person::Member(id) => app.team_settings.member(id).unwrap().carryover.clone(),
    }
}

fn is_same(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The vacation days and hours of overtime carried into 2022 to 2025.
fn carried(app: &EasyHarvest, who: Person) -> [(f64, f64); 4] {
    [2022, 2023, 2024, 2025].map(|year| into(app, who, year))
}

#[track_caller]
fn into(app: &EasyHarvest, who: Person, year: i32) -> (f64, f64) {
    let start = app.start_into(who, year);
    let start = start.unwrap_or_else(|| panic!("a year before {year} is not loaded"));
    (start.vacation_days, start.overtime_hours)
}

#[track_caller]
fn assert_carried(app: &EasyHarvest, who: Person, year: i32, days: f64, hours: f64) {
    let found = into(app, who, year);
    let is_right = is_same(found.0, days) && is_same(found.1, hours);
    assert!(is_right, "{who:?} into {year}: {found:?}");
}

#[track_caller]
fn assert_carried_into_all(app: &EasyHarvest, who: Person, expected: [(f64, f64); 4]) {
    let found = carried(app, who);
    let mut pairs = found.iter().zip(&expected);
    let is_right = pairs.all(|(a, b)| is_same(a.0, b.0) && is_same(a.1, b.1));
    assert!(is_right, "{who:?}: {found:?} instead of {expected:?}");
}

/// The user, the first and the last year of each request for whole years since `from` requests.
fn years_asked(log: &Log, from: usize) -> Vec<(i64, i32, i32)> {
    let requests = &log.all()[from..];
    let whole_years = requests.iter().filter(|r| r.path.contains("-12-31"));
    let asked = whole_years.map(asked);
    asked
        .map(|(user, years)| (user, *years.start(), *years.end()))
        .collect()
}

/// Changes `edit` in `file` alone, as v1.13.0 or a folder that is half synced has it.
fn edit_file(dir: &Path, file: &str, edit: impl FnOnce(&mut serde_json::Value)) {
    let path = dir.join(file);
    let mut json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut json);
    std::fs::write(path, json.to_string()).unwrap();
}

// ── What each year starts with ───────────────────────────────────────────────

/// 80 % since July with the bookings of 80 % is no overtime: at 100 % for the whole year it was a
/// deficit, at 80 % for the whole year about 200 hours of overtime.
#[tokio::test]
async fn a_change_in_july_of_last_year_leaves_a_balance_of_zero() {
    let dir = tempfile::tempdir().unwrap();
    let pensum = reduced_in_july(100.0);
    let (url, _) = stub({
        let pensum = pensum.clone();
        move |request, _| by_year(request, |year| worked(&pensum, year, 0.0, 15))
    });
    let mut app = app(dir.path(), &url, 2024);
    load_years(&mut app).await;
    for who in BOTH {
        assert!(into(&app, who, 2025).1 < -190.0);
        change(&mut app, who, |person| person.pensum = pensum.clone());
        assert_carried(&app, who, 2025, 10.0, 0.0);
    }
    assert_eq!(app.notices.text(), None);
    // The page shows the same.
    show_overtime_of(&mut app, 2024);
    run(&mut app, Message::Stats(StatsMsg::Refresh)).await;
    let balance = shown_year(&app).unwrap().balance.total_balance;
    assert!(balance.abs() < 1e-6, "{balance}");
}

#[tokio::test]
async fn ten_carried_days_stay_ten_after_a_change_on_1_january() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2024);
    for who in BOTH {
        take_over(&mut app, who, &[(2025, (10.0, 4.0))]);
        assert!((old_field(&app, who)[&2025].holiday_hours - 82.0).abs() < 1e-9);
        change(&mut app, who, |person| {
            let percentage = pct(50.0);
            let change = PensumChange { percentage };
            person.pensum.changes.insert(d(2025, 1, 1), change);
        });
        assert_carried(&app, who, 2025, 10.0, 4.0);
    }
}

fn typed_entry(holiday_hours: f64, overtime_hours: f64) -> YearCarryover {
    YearCarryover {
        holiday_hours,
        overtime_hours,
        is_user_defined: true,
        ..Default::default()
    }
}

/// `entry` is typed for `year` in the settings and on the card of Sam, as an older version saves it.
fn type_for_both(app: &mut EasyHarvest, year: i32, entry: &YearCarryover) {
    app.settings.carryover.insert(year, entry.clone());
    let sam = &mut app.team_settings.members[0].carryover;
    sam.insert(year, entry.clone());
}

#[tokio::test]
async fn each_year_continues_from_the_one_before_a_typed_one_included() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| {
        by_year(request, |year| {
            worked(
                &Pensum::constant(pct(100.0)),
                year,
                f64::from(year - 2020),
                20,
            )
        })
    });
    let mut app = app(dir.path(), &url, 2021);
    type_for_both(&mut app, 2024, &typed_entry(8.2, 100.0));
    load_years(&mut app).await;
    for who in BOTH {
        for (year, days, hours) in [
            (2022, 5.0, 1.0),
            (2023, 10.0, 3.0),
            (2024, 1.0, 100.0),
            (2025, 6.0, 104.0),
        ] {
            assert_carried(&app, who, year, days, hours);
        }
    }
}

/// The user and Sam have the same bookings, pensum and start.
#[tokio::test]
async fn the_user_and_a_member_get_the_same_numbers_for_the_same_data() {
    let dir = tempfile::tempdir().unwrap();
    let pensum = reduced_in_july(90.0);
    let (url, _) = stub({
        let pensum = pensum.clone();
        move |request, _| by_year(request, |year| worked(&pensum, year, 3.3, 7))
    });
    let mut app = app(dir.path(), &url, 2022);
    for who in BOTH {
        change(&mut app, who, |person| person.pensum = pensum.clone());
    }
    load_years(&mut app).await;
    let [own, sam] = BOTH.map(|who| carried(&app, who));
    assert_eq!(own, sam);
    assert!(own[3].1 > 9.0, "{own:?}");
}

#[tokio::test]
async fn a_members_years_are_calculated_with_their_own_pensum() {
    let dir = tempfile::tempdir().unwrap();
    let half = Pensum::constant(pct(50.0));
    let (url, _) = stub(move |request, _| by_year(request, |year| worked(&half, year, 10.0, 20)));
    let mut app = app(dir.path(), &url, 2024);
    app.team_settings.members[0].work_percentage = 0.5;
    load_years(&mut app).await;
    assert_carried(&app, SAM, 2025, 5.0, 10.0);
}

/// Nothing is carried into the first work year, whatever was calculated for it before.
#[tokio::test]
async fn another_first_work_day_calculates_from_its_year_on() {
    let full_time = Pensum::constant(pct(100.0));
    for (year, expected) in [(2021, 4.0), (2023, 2.0)] {
        let dir = tempfile::tempdir().unwrap();
        let full_time = full_time.clone();
        let (url, _) =
            stub(move |request, _| by_year(request, |year| worked(&full_time, year, 1.0, 25)));
        let mut app = app(dir.path(), &url, 2022);
        load_years(&mut app).await;
        for who in BOTH {
            assert_carried(&app, who, 2025, 0.0, 3.0);
        }
        let first = format!("01.01.{year}");
        app.fill_profile_form();
        app.settings_form.first_work_day_input = first.clone();
        run(&mut app, Message::Settings(SettingsMsg::SaveProfile)).await;
        app.team.first_work_day_inputs.insert(9, first);
        run(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9))).await;
        for who in BOTH {
            assert_carried(&app, who, year, 0.0, 0.0);
            assert_carried(&app, who, 2025, 0.0, expected);
        }
    }
}

#[tokio::test]
async fn a_detected_first_work_day_calculates_the_years_since() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| by_year(request, |year| worked(&full_time, year, 1.0, 25)));
    let mut app = app(dir.path(), &url, 2020);
    app.team_settings.members[0].first_work_day = None;
    type_for_both(&mut app, 2024, &typed_entry(0.0, 99.0));
    let detected = TeamMsg::FirstWorkDayDetected(9, Ok(Some(d(2023, 1, 1))));
    run(&mut app, Message::Team(detected)).await;
    assert_eq!(app.first_work_day(SAM), Some(d(2023, 1, 1)));
    assert_carried(&app, SAM, 2023, 0.0, 0.0);
    assert_carried(&app, SAM, 2024, 0.0, 99.0);
    assert_carried(&app, SAM, 2025, 0.0, 100.0);
}

/// Every balance is calculated with the full-time week of the settings.
#[tokio::test]
async fn other_weekly_hours_count_for_the_user_and_the_team_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, log) =
        stub(move |request, _| by_year(request, |year| worked(&full_time, year, 0.0, 25)));
    let mut app = app(dir.path(), &url, 2024);
    load_years(&mut app).await;
    for who in BOTH {
        assert_carried(&app, who, 2025, 0.0, 0.0);
    }
    let before = log.all().len();
    app.fill_profile_form();
    app.settings_form.weekly_hours_input = "40".into();
    run(&mut app, Message::Settings(SettingsMsg::SaveProfile)).await;
    for who in BOTH {
        let (_, hours) = into(&app, who, 2025);
        assert!(hours > 40.0, "{who:?}: {hours}");
    }
    assert_eq!(log.all().len(), before);
}

#[tokio::test]
async fn a_pensum_saved_in_the_list_calculates_the_years_it_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| {
        let eighty = Pensum::constant(pct(80.0));
        by_year(request, |year| worked(&eighty, year, 0.0, 25))
    });
    let mut app = app(dir.path(), &url, 2023);
    load_years(&mut app).await;
    for who in BOTH {
        assert!(into(&app, who, 2025).1 < -700.0);
        drop(set_in_force(&mut app, who, "80"));
        assert_carried(&app, who, 2025, 0.0, 0.0);
    }
}

/// Versions before 1.14 stored a zero when a request had failed.
#[tokio::test]
async fn a_stored_zero_is_calculated() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| by_year(request, |year| worked(&full_time, year, 1.0, 25)));
    let mut app = app(dir.path(), &url, 2021);
    let auto = |overtime_hours| YearCarryover {
        overtime_hours,
        ..Default::default()
    };
    let entries = [
        (2021, auto(0.0)),
        (2022, auto(3.0)),
        (2023, auto(0.0)),
        (2024, typed_entry(0.0, 0.0)),
        (2025, auto(0.0)),
    ];
    app.settings.carryover = entries.clone().into();
    app.team_settings.members[0].carryover = entries.into();
    load_years(&mut app).await;
    for is_taken_over in [false, true] {
        if is_taken_over {
            app.change_history(|_| {}).unwrap();
        }
        for who in BOTH {
            assert_carried(&app, who, 2022, 0.0, 3.0);
            assert_carried(&app, who, 2023, 0.0, 4.0);
            assert_carried(&app, who, 2024, 0.0, 0.0);
            assert_carried(&app, who, 2025, 0.0, 1.0);
        }
    }
}

mod adjusted;
mod any_order;
mod empty_years;
mod extra_vacation;
mod imported;
mod late_bookings;
mod late_files;
mod start_day;
mod two_computers;
mod typed;
mod typed_days;
mod vacation_days;
mod vacation_tasks;
