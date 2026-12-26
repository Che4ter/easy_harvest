//! Bookings of a past year that come after its carryover was calculated: in Harvest, and with this
//! app.

use super::any_order::edit_file;
use super::late_files::{look, started};
use super::start_day_lost::lose_the_start_day;
use super::*;
use crate::app::harvest_stub::{Request, assignment, entry_msg};
use crate::app::{EntryMsg, VacationMsg};
use std::sync::Mutex;

/// The entries that came late, by the ID Harvest gave them.
type Late = Arc<Mutex<BTreeMap<i64, (String, f64, i64)>>>;

/// A Harvest where everyone worked exactly the target, with the entries in `late` on top. What the
/// app books, changes and deletes is there afterwards.
fn harvest(late: &Late) -> (String, Log) {
    let late = Arc::clone(late);
    let pensum = Pensum::constant(pct(100.0));
    stub(move |request, _| {
        let mut late = late.lock().unwrap();
        let id = || {
            let mut parts = request.path.rsplit('/');
            parts.find_map(|part| part.parse().ok()).unwrap()
        };
        let as_json = |id: i64, (date, hours, task): &(String, f64, i64)| {
            entry_json(id, date, *hours, *task, false)
        };
        match request.method.as_str() {
            "POST" => {
                let body = request.json();
                let new = (
                    body["spent_date"].as_str().unwrap().to_owned(),
                    body["hours"].as_f64().unwrap(),
                    body["task_id"].as_i64().unwrap(),
                );
                let id = 700 + i64::try_from(late.len()).unwrap();
                let json = as_json(id, &new);
                late.insert(id, new);
                (201, json)
            }
            "PATCH" => {
                let entry = late.get_mut(&id()).unwrap();
                if request.path.ends_with("/stop") {
                    entry.1 = 8.0;
                } else {
                    entry.1 = request.json()["hours"].as_f64().unwrap();
                }
                (200, as_json(id(), entry))
            }
            "DELETE" => {
                late.remove(&id());
                (200, String::new())
            }
            _ if request.path.starts_with("/users/me/project_assignments") => {
                (200, r#"{"project_assignments":[],"total_pages":1}"#.into())
            }
            _ if !request.path.contains("from=") => entry_list(&[]),
            _ => entry_list(&asked_for(request, &pensum, &late, as_json)),
        }
    })
}

/// Entries with exactly the hours expected of `pensum` in the whole `year`.
fn worked_all_year(pensum: &Pensum, year: i32) -> Vec<String> {
    let hours = WorkHours {
        weekly: 41.0,
        pensum: pensum.clone(),
    };
    let holidays = swiss_public_holidays(year);
    std::iter::successors(Some(d(year, 1, 1)), |day| day.add_days(1))
        .take_while(|day| day.year() == year)
        .map(|day| (day, hours.target(day, &holidays)))
        .filter(|(_, target)| *target > 0.0)
        .map(|(day, target)| entry_json(1, &day.iso(), target, 1, false))
        .collect()
}

fn asked_for(
    request: &Request,
    pensum: &Pensum,
    late: &BTreeMap<i64, (String, f64, i64)>,
    as_json: impl Fn(i64, &(String, f64, i64)) -> String,
) -> Vec<String> {
    let year = asked(request).1;
    let is_whole_year = request.path.contains("-12-31");
    let mut entries = Vec::new();
    if is_whole_year {
        entries = worked_all_year(pensum, year);
    }
    let of_year = late
        .iter()
        .filter(|(_, (date, ..))| date.starts_with(&year.to_string()));
    entries.extend(of_year.map(|(id, entry)| as_json(*id, entry)));
    entries
}

fn set_clock(app: &mut EasyHarvest, date: Date, minute: i8) {
    let time = Time::new(12, u8::try_from(minute).unwrap().into(), 0).unwrap();
    app.clock = Clock::Fixed(Zone::utc().instant(date, time, None).unwrap());
}

async fn tick(app: &mut EasyHarvest, date: Date, minute: i8) {
    set_clock(app, date, minute);
    run(app, Message::WorkDay(WorkDayMsg::Tick)).await;
}

/// A folder in which everybody counts from `first_year`.
fn folder(first_year: i32) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, first_year);
    app.settings.first_work_day = Date::new(first_year, 1, 1);
    easy_harvest_store::settings::save(&app.settings).unwrap();
    assert!(app.save_team_or_warn());
    dir
}

fn hours_into(app: &EasyHarvest, who: Person, year: i32) -> f64 {
    app.year_inputs(who, year).unwrap().carried.overtime_hours
}

fn assert_hours(app: &EasyHarvest, who: Person, year: i32, hours: f64) {
    let found = hours_into(app, who, year);
    assert!((found - hours).abs() < 0.01, "{who:?} into {year}: {found}");
}

/// The app stays in the tray since December; the last days of the year are booked in January.
#[tokio::test]
async fn a_new_day_counts_what_was_booked_late_for_last_year() {
    let late = Late::default();
    let (url, log) = harvest(&late);
    let dir = folder(2025);
    let mut app = started(dir.path(), &url, d(2025, 12, 31)).await;
    tick(&mut app, d(2026, 1, 1), 0).await;
    for who in BOTH {
        assert_hours(&app, who, 2026, 0.0);
    }
    let booked = ("2025-12-30".to_owned(), 8.0, 1);
    late.lock().unwrap().insert(700, booked);

    // After the weekend: the computer slept.
    let before = log.all().len();
    tick(&mut app, d(2026, 1, 5), 0).await;
    for who in BOTH {
        assert_hours(&app, who, 2026, 8.0);
    }
    assert_eq!(app.notices.text(), None);
    for minute in 1..10 {
        tick(&mut app, d(2026, 1, 5), minute).await;
    }
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Day))).await;
    let mut asked = years_asked(&log, before);
    asked.sort_unstable();
    assert_eq!(asked, [(1, 2025), (9, 2025)], "once for each person");
}

/// The first click of the day can start the jobs itself.
#[tokio::test]
async fn the_jobs_of_a_new_day_run_once_whatever_began_it() {
    let (url, log) = harvest(&Late::default());
    let dir = folder(2025);
    let mut app = started(dir.path(), &url, d(2026, 1, 4)).await;
    for (day, message) in [
        (5, Message::Nav(NavMsg::PageChanged(Page::Day))),
        (6, Message::TrayToggle),
        (7, Message::Settings(SettingsMsg::CarryoverReset)),
    ] {
        let before = log.all().len();
        set_clock(&mut app, d(2026, 1, day), 0);
        run(&mut app, message).await;
        let mut asked = years_asked(&log, before);
        asked.sort_unstable();
        assert_eq!(asked, [(1, 2025), (9, 2025)], "{day} January");
    }
}

/// A computer that wakes up on a new day often has no network yet.
#[tokio::test]
async fn a_job_that_failed_on_a_new_day_gets_a_second_try_a_little_later() {
    let is_offline = Arc::new(AtomicBool::new(false));
    let switch = Arc::clone(&is_offline);
    let (url, log) = stub(move |_, _| {
        if switch.load(Ordering::SeqCst) {
            (500, String::new())
        } else {
            entry_list(&[])
        }
    });
    let dir = folder(2025);
    let mut app = started(dir.path(), &url, d(2026, 1, 5)).await;
    for (day, minute, is_back, tries) in [
        (6, 0, false, 2),
        (6, 4, false, 0),
        (6, 5, true, 2),
        (6, 30, true, 0),
        (7, 0, false, 2),
        (7, 6, false, 2),
        (7, 59, false, 0),
        // The clock is set back after the first try: the wait begins again.
        (8, 50, false, 2),
        (8, 10, false, 0),
        (8, 14, false, 0),
        (8, 15, true, 2),
        (8, 30, true, 0),
    ] {
        is_offline.store(!is_back, Ordering::SeqCst);
        let before = log.all().len();
        tick(&mut app, d(2026, 1, day), minute).await;
        let count = years_asked(&log, before).len();
        assert_eq!(count, tries, "{day} January 12:{minute:02}");
        let own = app.notices.text_where(|topic| topic == Topic::OwnCarryover);
        let is_told = own.is_some();
        assert_eq!(is_told, !is_back, "{day} January 12:{minute:02}");
    }
}

async fn send(app: &mut EasyHarvest, messages: impl IntoIterator<Item = EntryMsg>) {
    for message in messages {
        run(app, entry_msg(message)).await;
    }
}

/// Shows the day page on `date`, with its entries.
async fn show_day(app: &mut EasyHarvest, date: Date) {
    run(app, Message::Nav(NavMsg::DatePickerSelect(date))).await;
}

async fn book(app: &mut EasyHarvest, date: Date, hours: &str) {
    show_day(app, date).await;
    let hours = EntryMsg::HoursChanged(hours.into());
    let form = [EntryMsg::ShowForm, EntryMsg::ProjectSelected(0), hours];
    send(app, form).await;
    send(app, [EntryMsg::Submit]).await;
    assert!(app.entry_form.is_none(), "not sent");
}

/// A day in a year that no start reads again.
const OLD: (i32, u32, u32) = (2024, 12, 30);

fn know_projects(app: &mut EasyHarvest) {
    app.assignments = vec![assignment(10, "Alpha", 1), assignment(20, "Off", VACATION)];
    app.recompute_project_options();
}

async fn started_in_2026(url: &str) -> (tempfile::TempDir, EasyHarvest) {
    let dir = folder(2024);
    let mut app = started(dir.path(), url, d(2026, 1, 5)).await;
    know_projects(&mut app);
    for year in [2025, 2026] {
        assert_hours(&app, Person::Own, year, 0.0);
    }
    (dir, app)
}

#[tokio::test]
async fn an_own_booking_in_an_older_year_reaches_the_carryovers_after_it() {
    let late = Late::default();
    let (url, _) = harvest(&late);
    let (_dir, mut app) = started_in_2026(&url).await;
    let old = d(OLD.0, OLD.1, OLD.2);
    let check = |app: &EasyHarvest, hours: f64, what: &str| {
        for year in [2025, 2026] {
            let found = hours_into(app, Person::Own, year);
            assert!((found - hours).abs() < 0.01, "{what} into {year}: {found}");
        }
        assert_eq!(app.carryover_note(Person::Own), None, "{what}");
        assert_eq!(app.notices.text(), None, "{what}");
        assert_hours(app, SAM, 2026, 0.0);
    };
    book(&mut app, old, "8").await;
    check(&app, 8.0, "a new entry");

    let id = *late.lock().unwrap().keys().next().unwrap();
    let changed = [EntryMsg::Edit(id), EntryMsg::HoursChanged("5".into())];
    send(&mut app, changed).await;
    send(&mut app, [EntryMsg::Submit]).await;
    check(&app, 5.0, "a change");

    // The answer comes when another day is shown.
    let delete = app.update(entry_msg(EntryMsg::Delete(id)));
    show_day(&mut app, d(2026, 1, 5)).await;
    finish(&mut app, delete).await;
    check(&app, 0.0, "a deletion");
}

#[tokio::test]
async fn a_timer_of_an_older_year_counts_when_it_is_stopped() {
    let late = Late::default();
    let (url, _) = harvest(&late);
    let (_dir, mut app) = started_in_2026(&url).await;
    let old = d(OLD.0, OLD.1, OLD.2);
    let running = (old.iso(), 0.0, 1);
    late.lock().unwrap().insert(700, running);
    show_day(&mut app, old).await;
    let stop = app.update(entry_msg(EntryMsg::TimerStop(700)));
    show_day(&mut app, d(2026, 1, 5)).await;
    finish(&mut app, stop).await;
    assert_hours(&app, Person::Own, 2026, 8.0);
}

/// Harvest stops the timer that runs when another one starts.
#[tokio::test]
async fn a_timer_since_an_older_year_counts_when_another_one_stops_it() {
    let late = Late::default();
    let (url, _) = harvest(&late);
    let (_dir, mut app) = started_in_2026(&url).await;
    app.running_since = Some(crate::app::RunningSince {
        date: d(OLD.0, OLD.1, OLD.2),
        project: "Test Chamber 17".into(),
        task: "Testing".into(),
    });
    let stopped = (d(OLD.0, OLD.1, OLD.2).iso(), 8.0, 1);
    late.lock().unwrap().insert(700, stopped);
    let new = crate::app::harvest_stub::entry(701, "2026-01-05", 0.0, 1, true);
    let started = EntryMsg::TimerStarted(new.id, Ok(new));
    run(&mut app, entry_msg(started)).await;
    assert_hours(&app, Person::Own, 2026, 8.0);
}

#[tokio::test]
async fn vacation_in_an_older_year_reaches_the_carryovers_after_it() {
    let late = Late::default();
    let (url, _) = harvest(&late);
    let (_dir, mut app) = started_in_2026(&url).await;
    let days_into = |app: &EasyHarvest| {
        let inputs = app.year_inputs(Person::Own, 2026).unwrap();
        inputs.carried.vacation_days
    };
    let before = days_into(&app);
    app.show_vacation_year(OLD.0);
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Vacation))).await;
    for message in [
        VacationMsg::ShowForm,
        VacationMsg::FromChanged("30.12.2024".into()),
        VacationMsg::FormSubmit,
    ] {
        run(&mut app, Message::Vacation(message)).await;
    }
    assert!(app.vacation.form.is_none(), "{:?}", app.vacation.form);
    assert!((before - days_into(&app) - 1.0).abs() < 1e-6);
    let id = *late.lock().unwrap().keys().next().unwrap();
    let delete = VacationMsg::DeleteEntry(id);
    run(&mut app, Message::Vacation(delete)).await;
    assert!((before - days_into(&app)).abs() < 1e-6);
}

/// The other computer read the bookings before this one was made, and its answer comes after.
#[tokio::test]
async fn a_booking_made_while_the_other_computer_calculates_is_counted_by_its_next_job() {
    let late = Late::default();
    let (url, _) = harvest(&late);
    let (dir, mut here) = started_in_2026(&url).await;
    let mut there = started(dir.path(), &url, d(2026, 1, 5)).await;
    let job = there.start_carryover_job(Person::Own);
    let answers = messages(job).await;

    let old = d(OLD.0, OLD.1, OLD.2);
    late.lock().unwrap().insert(700, (old.iso(), 8.0, 1));
    // It is closed before its own job has ended.
    drop(here.follow_own_booking(old));
    for answer in answers {
        run(&mut there, answer).await;
    }
    let look = there.follow_other_computers_on_page();
    finish(&mut there, look).await;
    for year in [2025, 2026] {
        assert_hours(&there, Person::Own, year, 8.0);
    }
    assert_eq!(there.carryover_note(Person::Own), None);
}

/// The owner decided that such a carryover changes only with "Recalculate All".
#[tokio::test]
async fn a_carryover_taken_over_stays_and_the_user_is_told_what_does_not_count() {
    let (url, log) = harvest(&Late::default());
    let (_dir, mut app) = started_in_2026(&url).await;
    let kept = [(2025, adopted(3.0, 40.0)), (2026, adopted(4.0, 50.0))];
    know(&mut app, Person::Own, &kept);
    let old = d(OLD.0, OLD.1, OLD.2);
    for _ in 0..2 {
        let before = log.all().len();
        book(&mut app, old, "4").await;
        assert_eq!(years_asked(&log, before), []);
        assert_carried(&app, Person::Own, 2025, 3.0, 40.0);
        assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
        assert_eq!(outdated_from(&app, Person::Own), None);
    }
    assert_eq!(
        app.notices.text().as_deref(),
        Some(
            "Your change in 2024 is not in the carryover into 2025, which was taken over from an older version. \u{201c}Recalculate All\u{201d} in the settings counts it and calculates all years again."
        )
    );
    // Last year is one of those too, on the day page and on a new day.
    tick(&mut app, d(2026, 1, 6), 0).await;
    assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
    book(&mut app, d(2025, 12, 30), "4").await;
    let banner = app.notices.text().unwrap();
    assert_eq!(banner.lines().count(), 2, "{banner}");

    run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
    assert_hours(&app, Person::Own, 2026, 12.0);
    assert_eq!(app.notices.text(), None);
}

/// The calculation that another change starts counts the booking too.
#[tokio::test]
async fn the_line_about_a_change_that_does_not_count_goes_once_it_does() {
    let (url, _) = harvest(&Late::default());
    let (_dir, mut app) = started_in_2026(&url).await;
    know(&mut app, Person::Own, &[(2026, adopted(4.0, 50.0))]);
    app.notices.add(Topic::Files, "Something else is wrong.");
    book(&mut app, d(2025, 12, 30), "4").await;
    assert_eq!(app.notices.text().as_ref().unwrap().lines().count(), 2);

    // The years of a member say nothing about it.
    calculate(&mut app, SAM).await;
    assert_eq!(app.notices.text().as_ref().unwrap().lines().count(), 2);

    let delete = SettingsMsg::CarryoverDelete(2026);
    run(&mut app, Message::Settings(delete)).await;
    assert_hours(&app, Person::Own, 2026, 4.0);
    let banner = app.notices.text();
    assert_eq!(banner.as_deref(), Some("Something else is wrong."));
}

/// Nothing was changed after 403; after 500 nobody knows.
#[tokio::test]
async fn a_deletion_that_harvest_refuses_says_nothing_about_the_carryover() {
    let denied = "A booking was not deleted: ";
    let open = "Harvest did not confirm that a booking was deleted, so it may be gone. (";
    for (status, told, count) in [(403, denied, 1), (500, open, 2)] {
        let (url, _) = stub(move |request, _| match request.method.as_str() {
            "DELETE" => (status, "{}".into()),
            _ if request.path.starts_with("/users/me/project_assignments") => {
                (200, r#"{"project_assignments":[],"total_pages":1}"#.into())
            }
            _ => entry_list(&[]),
        });
        let dir = folder(2025);
        let mut app = started(dir.path(), &url, d(2026, 1, 5)).await;
        know(&mut app, Person::Own, &[(2026, adopted(4.0, 50.0))]);
        let entry = crate::app::harvest_stub::entry(700, "2025-12-30", 8.0, 1, false);
        app.current_date = d(2025, 12, 30);
        app.vacation.entries = vec![entry.clone()];
        app.entries = vec![entry];
        for delete in [
            entry_msg(EntryMsg::Delete(700)),
            Message::Vacation(VacationMsg::DeleteEntry(700)),
        ] {
            app.notices.clear();
            run(&mut app, delete).await;
            let banner = app.notices.text().unwrap();
            assert!(banner.starts_with(told), "{banner}");
            assert_eq!(banner.lines().count(), count, "{status}: {banner}");
        }
    }
}

/// Nothing after a typed carryover changes, and the year before it ends with what was typed.
#[tokio::test]
async fn before_a_typed_carryover_and_in_this_year_nothing_is_calculated() {
    let (url, log) = harvest(&Late::default());
    let (_dir, mut app) = started_in_2026(&url).await;
    let typed = YearCarryover {
        holiday_hours: 8.2,
        overtime_hours: 100.0,
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2025, typed);
    app.save_settings_or_warn();
    calculate(&mut app, Person::Own).await;
    let before = log.all().len();
    for date in [d(OLD.0, OLD.1, OLD.2), d(2023, 5, 2), d(2026, 1, 5)] {
        book(&mut app, date, "4").await;
        assert_eq!(outdated_from(&app, Person::Own), None, "{date:?}");
    }
    assert_eq!(years_asked(&log, before), []);
    assert_eq!(app.notices.text(), None);
}

/// The user typed 5 hours and 2 days into 2026 over what an older version had calculated. Such a
/// version on another computer can write its settings back without them: the figure stays.
#[tokio::test]
async fn before_a_typed_figure_nothing_is_said_also_when_only_the_history_has_it() {
    for is_written_back in [false, true] {
        let late = Late::default();
        let (url, log) = harvest(&late);
        let (dir, mut app) = started_in_2026(&url).await;
        app.settings.first_work_day = None;
        app.save_settings_or_warn();
        let kept = [2024, 2025, 2026].map(|year| (year, adopted(4.0, 0.0)));
        know(&mut app, Person::Own, &kept);
        app.copy_pensum_to_old_fields();
        let settings = dir.path().join("settings.json");
        let old_settings = std::fs::read(&settings).unwrap();
        for message in [
            SettingsMsg::CarryoverYearChanged("2026".into()),
            SettingsMsg::CarryoverHolidayChanged("2".into()),
            SettingsMsg::CarryoverOvertimeChanged("5".into()),
            SettingsMsg::CarryoverSave,
            SettingsMsg::CarryoverSave,
        ] {
            run(&mut app, Message::Settings(message)).await;
        }
        if is_written_back {
            std::fs::write(&settings, old_settings).unwrap();
        }
        run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Day))).await;
        know_projects(&mut app);
        assert_eq!(app.typed_before(2026).is_none(), is_written_back);
        let check = |app: &EasyHarvest, asked: &[(i64, i32)], what: &str| {
            let what = format!("{what}, written back: {is_written_back}");
            let carried = app.year_inputs(Person::Own, 2026).unwrap().carried;
            assert_eq!(
                (carried.vacation_days, carried.overtime_hours),
                (2.0, 5.0),
                "{what}"
            );
            let own = asked.iter().filter(|(user, _)| *user == 1).count();
            assert_eq!(own, asked.len(), "{what}");
            assert_eq!(app.carryover_note(Person::Own), None, "{what}");
        };

        let before = log.all().len();
        book(&mut app, d(2025, 12, 30), "4").await;
        assert_eq!(app.notices.text(), None, "written back: {is_written_back}");
        check(&app, &years_asked(&log, before), "last year");
        assert_eq!(years_asked(&log, before), []);

        // The figure before it was taken over, and only that one is calculated.
        book(&mut app, d(OLD.0, OLD.1, OLD.2), "4").await;
        let banner = app.notices.text().unwrap();
        let line = "Your change in 2024 is not in the carryover into 2025, which was taken over";
        assert!(banner.starts_with(line), "{banner}");
        assert_eq!(banner.lines().count(), 1, "{banner}");
        let before = log.all().len();
        run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
        assert_eq!(app.notices.text(), None);
        assert_hours(&app, Person::Own, 2025, 4.0);
        assert_eq!(years_asked(&log, before), [(1, 2024)]);
        check(&app, &years_asked(&log, before), "all years");

        let before = log.all().len();
        book(&mut app, d(OLD.0, OLD.1, OLD.2), "2").await;
        assert_hours(&app, Person::Own, 2025, 6.0);
        assert_eq!(years_asked(&log, before), [(1, 2024)], "one job");
        check(&app, &years_asked(&log, before), "an older year");

        // Nothing calculates the year before it, so another pensum there outdates nothing.
        change(&mut app, Person::Own, |own| {
            own.pensum = reduced_in_july(80.0);
        });
        calculate(&mut app, Person::Own).await;
        check(&app, &[], "another pensum");
        assert_eq!(outdated_from(&app, Person::Own), None);
    }
}

/// Then "Recalculate All" does not calculate the year before the first known carryover, so the line
/// names what helps.
#[tokio::test]
async fn without_a_start_day_the_first_carryover_can_only_be_corrected_by_hand() {
    let (url, _) = harvest(&Late::default());
    let (_dir, mut app) = started_in_2026(&url).await;
    app.settings.first_work_day = None;
    app.save_settings_or_warn();
    know(&mut app, Person::Own, &[(2026, adopted(4.0, 50.0))]);
    let line = "Your change in 2025 is not in the carryover into 2026, which was taken over from an older version. Enter the right figure in the settings, under Carryover.";
    book(&mut app, d(2025, 12, 30), "4").await;
    assert_eq!(app.notices.text().as_deref(), Some(line));
    run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
    assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
    assert_eq!(app.notices.text().as_deref(), Some(line), "still true");
}

/// The booking reaches no further than the figure the user has typed: what was taken over behind it
/// stays and is not named, and the years before it are calculated.
#[tokio::test]
async fn a_change_before_a_typed_carryover_says_nothing_about_the_years_after_it() {
    let (url, _) = harvest(&Late::default());
    let (_dir, mut app) = started_in_2026(&url).await;
    app.settings.first_work_day = Some(d(2023, 1, 1));
    let typed = YearCarryover {
        holiday_hours: 16.0,
        overtime_hours: 5.0,
        is_user_defined: true,
        ..YearCarryover::default()
    };
    app.settings.carryover.insert(2025, typed);
    app.save_settings_or_warn();
    know(&mut app, Person::Own, &[(2026, adopted(4.0, 50.0))]);
    // At first the carryover into 2024 is missing, then it is known.
    for hours in [4.0, 8.0] {
        book(&mut app, d(2023, 3, 1), "4").await;
        assert_eq!(app.notices.text(), None);
        assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
        assert_hours(&app, Person::Own, 2024, hours);
    }

    // Without the typed one in between it is said.
    app.settings.carryover.remove(&2025);
    app.save_settings_or_warn();
    book(&mut app, d(2025, 12, 30), "4").await;
    assert!(app.notices.text().is_some());
}

/// Below a typed carryover lies the one from before it. Should the typed one go in some other way
/// than by its delete button, the old figure must not come back without the booking.
#[tokio::test]
async fn a_change_reaches_the_figure_below_a_typed_carryover() {
    for year in [2023, 2024] {
        let (url, _) = harvest(&Late::default());
        let (_dir, mut app) = started_in_2026(&url).await;
        app.settings.first_work_day = Some(d(2023, 1, 1));
        let typed = YearCarryover {
            overtime_hours: 5.0,
            is_user_defined: true,
            ..YearCarryover::default()
        };
        app.settings.carryover.insert(2025, typed);
        app.save_settings_or_warn();
        know(&mut app, Person::Own, &[(2025, adopted(4.0, 50.0))]);
        book(&mut app, d(year, 3, 1), "4").await;
        app.settings.carryover.remove(&2025);
        app.save_settings_or_warn();
        calculate(&mut app, Person::Own).await;
        assert_hours(&app, Person::Own, 2025, 4.0);
    }
}

/// The user started in 2023 and typed the carryover into 2025; the one into 2026 was taken over.
async fn typed_between(url: &str) -> (tempfile::TempDir, EasyHarvest) {
    let (dir, mut app) = started_in_2026(url).await;
    app.settings.first_work_day = Some(d(2023, 1, 1));
    let typed = YearCarryover {
        overtime_hours: 5.0,
        is_user_defined: true,
        ..YearCarryover::default()
    };
    app.settings.carryover.insert(2025, typed);
    app.save_settings_or_warn();
    let known = [(2024, result(1.0, 2.0)), (2026, adopted(4.0, 50.0))];
    know(&mut app, Person::Own, &known);
    (dir, app)
}

/// A typed carryover ends what an older year has to do with the years after it, whatever changed.
#[tokio::test]
async fn a_year_behind_a_typed_carryover_is_not_calculated_again_with_an_older_one() {
    type Change = fn(&mut EasyHarvest);
    let causes: [(&str, Change); 5] = [
        ("extra days", |app| {
            change(app, Person::Own, |own| {
                own.extra_vacation.add(2023, 1.0, String::new());
            });
        }),
        ("adjustment", |app| {
            assert!(app.stale_adjusted_year(Person::Own, 2023).is_some());
        }),
        ("deleted", |app| {
            drop(app.on_carryover_delete(Person::Own, 2024));
        }),
        ("typed", |app| {
            app.settings_form.carryover_year_input = "2024".into();
            app.settings_form.carryover_holiday_input = "3".into();
            app.settings_form.carryover_overtime_input = "7".into();
            app.settings_form.carryover_overwrite_confirm = Some(2024);
            drop(app.update(Message::Settings(SettingsMsg::CarryoverSave)));
            assert_eq!(app.settings_form.carryover_error, None);
            assert!(app.typed_before(2024).is_some());
        }),
        ("pensum of half a year", |app| {
            change(app, Person::Own, |own| {
                let before = own.pensum.initial;
                for (month, percentage) in [(3, pct(50.0)), (9, before)] {
                    let new = PensumChange { percentage };
                    own.pensum.changes.insert(d(2023, month, 1), new);
                }
            });
        }),
    ];
    for (cause, make) in causes {
        let (url, _) = harvest(&Late::default());
        let (_dir, mut app) = typed_between(&url).await;
        make(&mut app);
        calculate(&mut app, Person::Own).await;
        assert_eq!(outdated_from(&app, Person::Own), None, "{cause}");
        let into_2026 = &app.person_pensum(Person::Own).unwrap().carryover[&2026];
        assert!(into_2026.adopted, "{cause}: {into_2026:?}");
        assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
    }
}

/// That an older year waits for its calculation says nothing about the one behind the typed figure.
#[tokio::test]
async fn a_change_is_named_although_a_year_before_the_typed_carryover_is_outdated() {
    let (url, _) = harvest(&Late::default());
    let (_dir, mut app) = typed_between(&url).await;
    change(&mut app, Person::Own, |own| {
        own.extra_vacation.add(2023, 1.0, String::new());
    });
    assert_eq!(outdated_from(&app, Person::Own), Some(2023));
    drop(app.follow_own_booking(d(2025, 12, 30)));
    let line = "Your change in 2025 is not in the carryover into 2026, which was taken over";
    assert!(
        app.notices
            .text()
            .is_some_and(|text| text.starts_with(line))
    );
    calculate(&mut app, Person::Own).await;
    assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
}

/// An older version writes the settings without the start day and the typed carryover, which only the
/// history has from then on. Whatever changes until the same day is entered again, the figure stays;
/// "Recalculate All" gives it up.
#[tokio::test]
async fn a_typed_figure_stays_whatever_changes_while_the_start_day_is_lost() {
    for cause in [
        "nothing",
        "booking in 2024",
        "booking in 2023",
        "adjustment",
        "pensum",
        "all again",
    ] {
        let (url, _) = harvest(&Late::default());
        let (dir, mut app) = started_in_2026(&url).await;
        let first = Some(d(2023, 1, 1));
        app.settings.first_work_day = first;
        app.save_settings_or_warn();
        calculate(&mut app, Person::Own).await;
        app.settings_form.carryover_year_input = "2025".into();
        app.settings_form.carryover_holiday_input = "2".into();
        app.settings_form.carryover_overtime_input = "77".into();
        app.settings_form.carryover_overwrite_confirm = Some(2025);
        run(&mut app, Message::Settings(SettingsMsg::CarryoverSave)).await;
        assert_eq!(app.settings_form.carryover_error, None);

        lose_the_start_day(dir.path());
        edit_file(dir.path(), "settings.json", |settings| {
            settings["carryover"] = serde_json::json!({});
        });
        look(&mut app).await;
        assert_eq!(app.settings.first_work_day, None);
        assert_carried(&app, Person::Own, 2025, 2.0, 77.0);
        match cause {
            "booking in 2024" => book(&mut app, d(2024, 3, 1), "4").await,
            "booking in 2023" => book(&mut app, d(2023, 3, 1), "4").await,
            "adjustment" => {
                assert!(app.stale_adjusted_year(Person::Own, 2024).is_some());
            }
            "pensum" => change(&mut app, Person::Own, |own| {
                let before = own.pensum.initial;
                for (month, percentage) in [(3, pct(50.0)), (9, before)] {
                    let new = PensumChange { percentage };
                    own.pensum.changes.insert(d(2024, month, 1), new);
                }
            }),
            "all again" => run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await,
            _ => {}
        }
        calculate(&mut app, Person::Own).await;
        assert_carried(&app, Person::Own, 2025, 2.0, 77.0);

        app.settings.first_work_day = first;
        app.save_settings_or_warn();
        calculate(&mut app, Person::Own).await;
        let into_2025 = &app.person_pensum(Person::Own).unwrap().carryover[&2025];
        let is_kept = is_same(into_2025.overtime_hours, 77.0);
        assert_eq!(is_kept, cause != "all again", "{cause}: {into_2025:?}");
        assert_eq!(outdated_from(&app, Person::Own), None, "{cause}");
    }
}

/// A pensum that differs only before the first work day, or before the year that led to the first
/// known figure, changes no figure.
#[tokio::test]
async fn a_pensum_before_the_known_years_leaves_the_figures() {
    for (first, into, changed) in [(Some(d(2022, 1, 1)), 2023, 2021), (None, 2024, 2022)] {
        let (url, _) = harvest(&Late::default());
        let (_dir, mut app) = started_in_2026(&url).await;
        app.settings.first_work_day = first;
        app.save_settings_or_warn();
        change(&mut app, Person::Own, |own| own.carryover.clear());
        know(&mut app, Person::Own, &[(into, adopted(4.0, 50.0))]);
        change(&mut app, Person::Own, |own| {
            let before = own.pensum.initial;
            for (month, percentage) in [(3, pct(50.0)), (9, before)] {
                let new = PensumChange { percentage };
                own.pensum.changes.insert(d(changed, month, 1), new);
            }
        });
        let result = &app.person_pensum(Person::Own).unwrap().carryover[&into];
        assert!(!result.stale, "{first:?}");
    }
}
