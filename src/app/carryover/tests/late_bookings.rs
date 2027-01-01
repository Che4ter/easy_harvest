//! Bookings of a past year that come after it was loaded: in Harvest, and with this app.

use super::late_files::started;
use super::*;
use crate::app::harvest_stub::{Request, assignment, entry_msg};
use crate::app::vacation_booking::VacationBookingError;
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
        .map(|(day, target)| booked_json(&day.iso(), target, 1))
        .collect()
}

fn asked_for(
    request: &Request,
    pensum: &Pensum,
    late: &BTreeMap<i64, (String, f64, i64)>,
    as_json: impl Fn(i64, &(String, f64, i64)) -> String,
) -> Vec<String> {
    let years = asked(request).1;
    let is_whole_year = request.path.contains("-12-31");
    let mut entries = Vec::new();
    if is_whole_year {
        entries.extend(years.clone().flat_map(|year| worked_all_year(pensum, year)));
    }
    let asked_for = late
        .iter()
        .filter(|(_, (date, ..))| years.contains(&Date::parse_iso(date).unwrap().year()));
    entries.extend(asked_for.map(|(id, entry)| as_json(*id, entry)));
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
    app.own_mut().first_work_day = Date::new(first_year, 1, 1);
    easy_harvest_store::settings::save(&app.settings).unwrap();
    assert!(app.save_team_or_warn());
    app.write_facts();
    dir
}

#[track_caller]
fn assert_hours(app: &EasyHarvest, who: Person, year: i32, hours: f64) {
    let (_, found) = into(app, who, year);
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
    assert_eq!(
        asked,
        [(1, 2025, 2025), (9, 2025, 2025)],
        "once for each person"
    );
}

/// The first click of the day can ask for them itself.
#[tokio::test]
async fn on_a_new_day_the_past_years_are_read_once_whatever_began_it() {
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
        assert_eq!(asked, [(1, 2025, 2025), (9, 2025, 2025)], "{day} January");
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

/// A day in the first of two past years.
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
            let (_, found) = into(app, Person::Own, year);
            assert!((found - hours).abs() < 0.01, "{what} into {year}: {found}");
        }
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
    let days_into = |app: &EasyHarvest| into(app, Person::Own, 2026).0;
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

/// The past years can be read in the seconds in which some of the days were there.
#[tokio::test]
async fn vacation_that_was_taken_back_no_longer_counts_in_an_older_year() {
    let late = Late::default();
    let (url, _) = harvest(&late);
    let (_dir, mut app) = started_in_2026(&url).await;
    let old = d(OLD.0, OLD.1, OLD.2);
    late.lock().unwrap().insert(700, (old.iso(), 8.0, 1));
    app.follow_own_booking(old);
    let read = app.load_missing_years();
    finish(&mut app, read).await;
    assert_hours(&app, Person::Own, 2026, 8.0);

    late.lock().unwrap().clear();
    let taken_back = VacationBookingError::TakenBack {
        reason: "The project is archived.".into(),
        days: vec![old],
    };
    let answer = VacationMsg::EntriesCreated(Err(taken_back));
    run(&mut app, Message::Vacation(answer)).await;
    assert_hours(&app, Person::Own, 2026, 0.0);
}

/// The bookings are on their way when a new one is made. That answer may be without it.
#[tokio::test]
async fn a_booking_made_while_the_past_years_are_read_is_counted() {
    let late = Late::default();
    let (url, _) = harvest(&late);
    let (_dir, mut app) = started_in_2026(&url).await;
    let old = d(OLD.0, OLD.1, OLD.2);
    app.read_past_years_again(Person::Own);
    let answers = messages(app.load_missing_years()).await;
    late.lock().unwrap().insert(700, (old.iso(), 8.0, 1));
    app.follow_own_booking(old);
    let again = app.load_missing_years();
    for answer in answers {
        run(&mut app, answer).await;
    }
    finish(&mut app, again).await;
    for year in [2025, 2026] {
        assert_hours(&app, Person::Own, year, 8.0);
    }
}

/// Such a carryover changes only with "Recalculate All" or its delete button.
#[tokio::test]
async fn a_carryover_taken_over_stays_and_the_user_is_told_what_does_not_count() {
    let (url, _) = harvest(&Late::default());
    let (_dir, mut app) = started_in_2026(&url).await;
    take_over(
        &mut app,
        Person::Own,
        &[(2025, (3.0, 40.0)), (2026, (4.0, 50.0))],
    );
    app.notices.add(Topic::Files, "Something else is wrong.");
    let old = d(OLD.0, OLD.1, OLD.2);
    for _ in 0..2 {
        book(&mut app, old, "4").await;
        assert_carried(&app, Person::Own, 2025, 3.0, 40.0);
        assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
        let banner = app.notices.text().unwrap();
        assert_eq!(banner.lines().count(), 2, "{banner}");
    }
    // Last year is one of those too, on the day page and on a new day.
    tick(&mut app, d(2026, 1, 6), 0).await;
    assert_carried(&app, Person::Own, 2026, 4.0, 50.0);
    book(&mut app, d(2025, 12, 30), "4").await;
    let banner = app.notices.text().unwrap();
    assert_eq!(banner.lines().count(), 3, "{banner}");

    // The years of a member say nothing about it.
    app.on_carryover_reset(SAM);
    assert_eq!(app.notices.text(), Some(banner));

    run(&mut app, Message::Settings(SettingsMsg::CarryoverReset)).await;
    assert_hours(&app, Person::Own, 2026, 12.0);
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
        take_over(&mut app, Person::Own, &[(2026, (4.0, 50.0))]);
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
async fn before_a_typed_carryover_and_in_this_year_a_booking_changes_no_figure() {
    let (url, _) = harvest(&Late::default());
    let (_dir, mut app) = started_in_2026(&url).await;
    app.put_old_figure(Person::Own, 2025, typed_entry(8.2, 100.0));
    app.save_settings_or_warn();
    let before = into(&app, Person::Own, 2026);
    for date in [d(OLD.0, OLD.1, OLD.2), d(2023, 5, 2), d(2026, 1, 5)] {
        book(&mut app, date, "4").await;
        assert_eq!(into(&app, Person::Own, 2026), before, "{date:?}");
        assert_eq!(app.notices.text(), None, "{date:?}");
    }
}
