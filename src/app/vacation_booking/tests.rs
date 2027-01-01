use super::*;
use crate::app::harvest_stub::{
    Log, NO_ANSWER, NOBODY, client, connected, entry, entry_json, entry_list, no_entries, run,
    shown_vacation, stub,
};
use crate::app::tasks::year_balance_and_holidays;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage};
use std::sync::{Arc, Mutex};

const DAYS: [&str; 2] = ["2025-06-02", "2025-06-03"];

fn d(iso: &str) -> Date {
    Date::parse_iso(iso).unwrap()
}

fn two_days() -> VacationBooking {
    VacationBooking {
        entries: DAYS
            .into_iter()
            .map(|day| NewVacation {
                entry: CreateTimeEntry {
                    project_id: 10,
                    task_id: 1,
                    spent_date: day.to_owned(),
                    hours: Some(8.0),
                    notes: None,
                },
                limit: 8.0,
            })
            .collect(),
        user_id: 1,
        holiday_task_ids: vec![1],
        told_days: Vec::new(),
    }
}

/// A Harvest that keeps what is booked: the second POST is stored or not and answered with
/// `second`; a DELETE is answered with `delete`. The first entry has the id 41.
fn harvest(second: (u16, String), second_is_stored: bool, delete: u16) -> (String, Log) {
    let stored: Arc<Mutex<Vec<(i64, String)>>> = Arc::default();
    stub(move |r, n| {
        let mut stored = stored.lock().unwrap();
        match r.method.as_str() {
            "POST" => {
                let day = r.json()["spent_date"].as_str().unwrap().to_owned();
                let id = 40 + i64::try_from(n).unwrap();
                let json = entry_json(id, &day, 8.0, 1, false);
                if n == 1 || second_is_stored {
                    stored.push((id, json.clone()));
                }
                if n == 2 { second.clone() } else { (201, json) }
            }
            "DELETE" => {
                if delete == 200 {
                    stored.retain(|(id, _)| r.path != format!("/time_entries/{id}"));
                }
                (delete, "{}".into())
            }
            _ => entry_list(
                &stored
                    .iter()
                    .map(|(_, json)| json.clone())
                    .collect::<Vec<_>>(),
            ),
        }
    })
}

fn refused() -> (u16, String) {
    (422, "{}".into())
}

async fn failure(url: &str) -> VacationBookingError {
    book_all_or_undo(&client(url), &two_days(), &Steps::default())
        .await
        .unwrap_err()
}

/// Quitting waits longer after each of them.
#[tokio::test]
async fn every_day_booked_or_undone_is_a_step() {
    let booked = (201, entry_json(42, DAYS[1], 8.0, 1, false));
    for (second, delete, expected) in [(booked, 200, 2), (refused(), 200, 2), (refused(), 403, 1)] {
        let (url, _) = harvest(second, true, delete);
        let steps = Steps::default();
        drop(book_all_or_undo(&client(&url), &two_days(), &steps).await);
        assert_eq!(steps.count(), expected);
    }
}

#[tokio::test]
async fn a_refused_day_undoes_the_others() {
    let (url, log) = harvest(refused(), false, 200);
    assert_eq!(
        failure(&url).await,
        VacationBookingError::TakenBack {
            reason: "API error (422)".into(),
            days: vec![d(DAYS[0]), d(DAYS[1])],
        }
    );
    let undone: Vec<String> = log
        .all()
        .iter()
        .filter(|r| r.method == "DELETE")
        .map(|r| r.path.clone())
        .collect();
    assert_eq!(undone, ["/time_entries/41"]);
}

#[tokio::test]
async fn a_day_that_cannot_be_undone_is_named() {
    let (url, _) = harvest(refused(), false, 403);
    let text = failure(&url).await.to_string();
    assert!(text.contains("Still booked: 02.06.2025. "), "{text}");
}

/// The banner has no room for the reason, so the log is the only place where IT finds it.
#[test]
fn the_reason_why_a_day_could_not_be_undone_is_in_the_log() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (url, _) = harvest(refused(), false, NO_ANSWER.0);
    let log = crate::logging::capture::capture_log(|| {
        runtime.block_on(failure(&url));
    });
    let undo = |line: &&str| line.contains("could not undo a vacation day");
    let line = log.lines().find(undo).unwrap_or_default();
    assert!(
        line.contains("broke off. <- error sending request"),
        "{log}"
    );
}

#[tokio::test]
async fn a_day_whose_answer_was_lost_is_named_only_if_it_is_there() {
    let (url, _) = harvest(NO_ANSWER, true, 200);
    let err = failure(&url).await;
    let text = err.to_string();
    assert!(text.contains("broke off. Still booked: "), "{text}");
    let VacationBookingError::Leftovers { days, .. } = err else {
        panic!("the stored day is not named");
    };
    assert_eq!(days, vec![d(DAYS[1])]);

    let (url, _) = harvest(NO_ANSWER, false, 200);
    let err = failure(&url).await;
    assert!(
        matches!(err, VacationBookingError::TakenBack { .. }),
        "{err:?}"
    );
}

#[tokio::test]
async fn days_that_cannot_be_checked_are_named_as_possible() {
    let (url, _) = stub(|r, n| match (r.method.as_str(), n) {
        ("GET", 1) => no_entries(),
        _ => NO_ANSWER,
    });
    let VacationBookingError::Unchecked { days, .. } = failure(&url).await else {
        panic!("the unchecked day is not named");
    };
    assert_eq!(days, vec![d(DAYS[0])]);
}

/// The entries of `from` to `to` for someone with 41 hours a week.
fn built(from: &str, to: &str) -> Result<Vec<NewVacation>, VacationEntriesError> {
    let hours = WorkHours {
        weekly: 41.0,
        pensum: Pensum::constant(Percentage::FULL),
    };
    let rule = DayRule {
        hours: &hours,
        first_work_day: None,
        full_day: true,
    };
    build_vacation_entries(d(from), d(to), 2025, &rule, 1, 1)
}

#[test]
fn build_vacation_entries_skips_weekends_and_full_holidays() {
    // Monday to Sunday.
    assert_eq!(built("2025-06-16", "2025-06-22").unwrap().len(), 4); // 19 June is Fronleichnam
    // 1 August is the national day.
    let entries = built("2025-07-31", "2025-08-01").unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].entry.spent_date, "2025-07-31");
}

#[test]
fn vacation_entries_error_texts_are_unchanged() {
    let text = |from, to| built(from, to).unwrap_err().to_string();
    assert_eq!(
        text("2025-12-30", "2026-01-02"),
        "Dates must be in the year 2025."
    );
    assert_eq!(
        text("2025-06-09", "2025-06-06"),
        "From date must be before or equal to To date."
    );
    assert_eq!(
        text("2025-06-07", "2025-06-08"),
        "No workdays in selected range (weekends and holidays excluded)."
    );
}

#[test]
fn only_more_than_a_full_day_is_double() {
    let booking = two_days();
    let vacation = |hours| entry(1, DAYS[0], hours, 1, false);
    let work = entry(1, DAYS[0], 4.0, 2, false);
    assert_eq!(booking.double_days(&[vacation(4.0)]), vec![d(DAYS[0])]);
    assert_eq!(booking.double_days(&[work]), vec![]);

    let mut halves = two_days();
    for day in &mut halves.entries {
        day.entry.hours = Some(4.0);
    }
    assert_eq!(halves.double_days(&[vacation(4.01)]), vec![]);
}

/// The app with the vacation form filled in for 2 June.
fn with_form(dir: &std::path::Path, url: &str) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.settings.holiday_task_ids = vec![1];
    for msg in [
        VacationMsg::ShowForm,
        VacationMsg::FromChanged("02.06.2025".into()),
    ] {
        drop(app.update(Message::Vacation(msg)));
    }
    app
}

fn submit() -> Message {
    Message::Vacation(VacationMsg::FormSubmit)
}

#[tokio::test]
async fn half_days_are_sent_for_every_workday_of_the_range() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|r, _| match r.method.as_str() {
        "GET" => no_entries(),
        _ => (201, entry_json(2, DAYS[0], 4.1, 1, false)),
    });
    let mut app = with_form(dir.path(), &url);
    // Friday to Tuesday, over a weekend.
    for msg in [
        VacationMsg::FromChanged("13.06.2025".into()),
        VacationMsg::ToChanged("17.06.2025".into()),
        VacationMsg::DayTypeHalf,
    ] {
        drop(app.update(Message::Vacation(msg)));
    }
    run(&mut app, submit()).await;
    let half = 4.1;
    let booked: Vec<(String, f64)> = log
        .all()
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| {
            let body = r.json();
            assert_eq!(
                (&body["project_id"], &body["task_id"]),
                (&10.into(), &1.into())
            );
            let day = body["spent_date"].as_str().unwrap().to_owned();
            (day, body["hours"].as_f64().unwrap())
        })
        .collect();
    let days = ["2025-06-13", "2025-06-16", "2025-06-17"];
    assert_eq!(booked, days.map(|day| (day.to_owned(), half)));
    assert_eq!(half, 4.1);
}

#[tokio::test]
async fn a_booked_day_is_booked_again_only_after_a_second_press() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|r, _| match r.method.as_str() {
        "GET" => entry_list(&[entry_json(1, DAYS[0], 8.2, 1, false)]),
        _ => (201, entry_json(2, DAYS[0], 8.2, 1, false)),
    });
    let mut app = with_form(dir.path(), &url);
    run(&mut app, submit()).await;
    assert_eq!(log.count("POST"), 0);
    let form = app.vacation.form.as_ref().unwrap();
    assert!(!form.told_days.is_empty() && !form.submitting);
    let error = form.error.clone().unwrap();
    assert!(error.contains("already booked on 02.06.2025"), "{error}");

    // Another range is a new question.
    let to = VacationMsg::ToChanged("02.06.2025".into());
    drop(app.update(Message::Vacation(to)));
    run(&mut app, submit()).await;
    assert_eq!(log.count("POST"), 0);

    run(&mut app, submit()).await;
    assert_eq!(log.count("POST"), 1);
    assert!(app.vacation.form.is_none());
}

#[test]
fn one_booking_runs_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_form(dir.path(), NOBODY);
    assert!(app.update(submit()).units() > 0);
    drop(app.update(Message::Vacation(VacationMsg::HideForm)));
    assert!(app.vacation.form.is_some(), "the form waits for its result");

    // The year arrows close the form; the booking still runs.
    drop(app.update(Message::Vacation(VacationMsg::YearNext)));
    drop(app.update(Message::Vacation(VacationMsg::ShowForm)));
    let day = VacationMsg::FromChanged("02.06.2026".into());
    drop(app.update(Message::Vacation(day)));
    assert_eq!(app.update(submit()).units(), 0);
    let form = app.vacation.form.as_ref().unwrap();
    assert!(form.error.clone().unwrap().contains("still running"));

    // The first result does not close the second form, and frees the way.
    let booked = VacationMsg::EntriesCreated(Ok(vec![entry(1, DAYS[0], 8.2, 1, false)]));
    drop(app.update(Message::Vacation(booked)));
    assert!(app.vacation.form.is_some());
    assert!(app.update(submit()).units() > 0);
}

#[test]
fn a_failed_booking_reloads_the_list_when_days_may_be_left() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_form(dir.path(), NOBODY);
    drop(app.update(submit()));
    let failed = VacationMsg::EntriesCreated(Err(VacationBookingError::Leftovers {
        reason: "x".into(),
        days: vec![d(DAYS[0])],
    }));
    let task = app.update(Message::Vacation(failed));
    assert!(task.units() > 0);
    let form = app.vacation.form.as_ref().unwrap();
    assert!(!form.submitting && form.error.is_some());
}

/// The new days alone would look like the vacation of the whole year.
#[test]
fn a_booking_is_not_added_to_a_list_that_could_not_be_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_form(dir.path(), NOBODY);
    let booked = || vec![entry(1, DAYS[0], 8.2, 1, false)];
    drop(app.update_vacation(VacationMsg::EntriesLoaded(Err("no answer".into()))));
    drop(app.update_vacation(VacationMsg::EntriesCreated(Ok(booked()))));
    assert!(app.vacation.entries.is_empty());
    assert!(shown_vacation(&app).is_none());
    assert!(app.vacation.stale, "it is loaded again");

    // An empty list is one too, also when a later answer does not come.
    drop(app.update_vacation(VacationMsg::EntriesLoaded(Ok(Vec::new()))));
    drop(app.update_vacation(VacationMsg::EntriesCreated(Ok(booked()))));
    assert_eq!(app.vacation.entries.len(), 1);
    drop(app.update_vacation(VacationMsg::EntriesLoaded(Err("no answer".into()))));
    let next = vec![entry(2, DAYS[1], 8.2, 1, false)];
    drop(app.update_vacation(VacationMsg::EntriesCreated(Ok(next))));
    assert_eq!(app.vacation.entries.len(), 2);
}

// ── Half holidays ───────────────────────────────────────────────────────────

/// The app with the form filled in for `from` to `to` of 2026, and a Harvest that holds `booked`
/// and stores whatever is posted.
fn form_2026(dir: &std::path::Path, from: &str, to: &str, booked: &[String]) -> (EasyHarvest, Log) {
    let booked = booked.to_vec();
    let (url, log) = stub(move |r, n| {
        if r.method == "GET" {
            return entry_list(&booked);
        }
        let day = r.json()["spent_date"].as_str().unwrap().to_owned();
        let hours = r.json()["hours"].as_f64().unwrap();
        let id = 100 + i64::try_from(n).unwrap();
        (201, entry_json(id, &day, hours, 1, false))
    });
    let mut app = with_form(dir, &url);
    app.vacation.year = 2026;
    for msg in [
        VacationMsg::FromChanged(from.into()),
        VacationMsg::ToChanged(to.into()),
    ] {
        drop(app.update(Message::Vacation(msg)));
    }
    (app, log)
}

/// The day and hours of every posted entry.
fn posted(log: &Log) -> Vec<(String, f64)> {
    log.all()
        .iter()
        .filter(|r| r.method == "POST")
        .map(|r| {
            let body = r.json();
            let day = body["spent_date"].as_str().unwrap().to_owned();
            (day, body["hours"].as_f64().unwrap())
        })
        .collect()
}

fn assert_booked(log: &Log, expected: &[(&str, f64)]) {
    let booked = posted(log);
    assert_eq!(booked.len(), expected.len(), "{booked:?}");
    for ((day, hours), (expected_day, expected_hours)) in booked.iter().zip(expected) {
        assert_eq!(day, expected_day, "{booked:?}");
        assert!((hours - expected_hours).abs() < 1e-9, "{booked:?}");
    }
}

/// "20.01.26" would be a day of the year 26.
#[tokio::test]
async fn a_day_has_a_year_with_four_digits() {
    const NO_DAY: &str = "Enter valid dates in DD.MM.YYYY format. From must be \u{2264} To.";
    for typed in ["20.01.26", "26-01-20"] {
        for (from, to) in [(typed, ""), ("19.01.2026", typed)] {
            let dir = tempfile::tempdir().unwrap();
            let (mut app, log) = form_2026(dir.path(), from, to, &[]);
            assert!(app.planned_vacation().is_none(), "{from} {to}");
            run(&mut app, Message::Vacation(VacationMsg::FormSubmit)).await;
            let error = app.vacation.form.as_ref().and_then(|f| f.error.clone());
            assert_eq!(error.as_deref(), Some(NO_DAY), "{from} {to}");
            assert_booked(&log, &[]);
        }
    }
}

/// Both forms of a day, with spaces around.
#[test]
fn the_vacation_form_takes_both_forms_of_a_day() {
    for typed in ["20.01.2026", " 20.1.2026 ", "2026-01-20", " 2026-1-20 "] {
        let form = VacationForm {
            from_input: typed.into(),
            ..VacationForm::new()
        };
        assert_eq!(form.first_day(), Some(d("2026-01-20")), "{typed}");
    }
}

#[tokio::test]
async fn a_half_holiday_is_booked_with_half_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = form_2026(dir.path(), "23.12.2026", "28.12.2026", &[]);
    run(&mut app, submit()).await;
    // 25 December is a holiday, 26 and 27 a weekend.
    assert_booked(
        &log,
        &[
            ("2026-12-23", 8.2),
            ("2026-12-24", 4.1),
            ("2026-12-28", 8.2),
        ],
    );
}

/// 1 May is a Friday in 2026.
#[tokio::test]
async fn the_first_of_may_is_booked_with_half_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = form_2026(dir.path(), "30.04.2026", "04.05.2026", &[]);
    run(&mut app, submit()).await;
    let days = [
        ("2026-04-30", 8.2),
        ("2026-05-01", 4.1),
        ("2026-05-04", 8.2),
    ];
    assert_booked(&log, &days);
}

#[tokio::test]
async fn a_half_day_on_a_half_holiday_is_the_same_half_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = form_2026(dir.path(), "23.12.2026", "24.12.2026", &[]);
    drop(app.update(Message::Vacation(VacationMsg::DayTypeHalf)));
    run(&mut app, submit()).await;
    assert_booked(&log, &[("2026-12-23", 4.1), ("2026-12-24", 4.1)]);
}

#[tokio::test]
async fn each_day_of_a_range_has_the_hours_of_its_pensum() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = form_2026(dir.path(), "30.06.2026", "01.07.2026", &[]);
    let from = d("2026-07-01");
    let percentage = Percentage::new(0.8).unwrap();
    app.write_facts_with(|history| {
        let own = history.own.as_mut().unwrap();
        own.pensum.changes.insert(from, PensumChange { percentage });
    })
    .unwrap();
    run(&mut app, submit()).await;
    assert_booked(&log, &[("2026-06-30", 8.2), ("2026-07-01", 6.56)]);
}

#[tokio::test]
async fn days_before_the_first_work_day_are_not_booked() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = form_2026(dir.path(), "23.12.2026", "28.12.2026", &[]);
    app.own_mut().first_work_day = Some(d("2026-12-24"));
    run(&mut app, submit()).await;
    assert_booked(&log, &[("2026-12-24", 4.1), ("2026-12-28", 8.2)]);
}

#[tokio::test]
async fn a_booked_half_holiday_is_full_with_half_a_day() {
    let dir = tempfile::tempdir().unwrap();
    let booked = [entry_json(1, "2026-12-24", 4.1, 1, false)];
    let (mut app, log) = form_2026(dir.path(), "24.12.2026", "24.12.2026", &booked);
    drop(app.update(Message::Vacation(VacationMsg::DayTypeHalf)));
    run(&mut app, submit()).await;
    assert_eq!(log.count("POST"), 0);
    let error = app.vacation.form.as_ref().unwrap().error.clone().unwrap();
    assert!(error.contains("already booked on 24.12.2026"), "{error}");
}

#[tokio::test]
async fn a_range_with_a_half_holiday_counts_half_a_day_less_and_leaves_no_balance() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = form_2026(dir.path(), "23.12.2026", "28.12.2026", &[]);
    app.own_mut().first_work_day = Some(d("2026-12-23"));
    run(&mut app, submit()).await;
    let booked = posted(&log);
    let entries: Vec<TimeEntry> = booked
        .iter()
        .zip(1..)
        .map(|((day, hours), id)| entry(id, day, *hours, 1, false))
        .collect();

    let inputs = app.year_inputs(Person::Own, 2026).unwrap();
    let (balance, holidays) =
        year_balance_and_holidays(&BookedHours::of(&entries), d("2026-12-28"), &inputs);
    assert!(balance.period.balance_hours.abs() < 1e-9, "{balance:?}");
    assert!((holidays.days_taken - 2.5).abs() < 1e-9, "{holidays:?}");
    let remaining = holidays.total_days - 2.5;
    assert!(
        (holidays.days_remaining - remaining).abs() < 1e-9,
        "{holidays:?}"
    );
    // The whole year, as the next one starts with it.
    let (balance, holidays) =
        year_balance_and_holidays(&BookedHours::of(&entries), d("2026-12-31"), &inputs);
    let missing = -8.2 * 2.5; // 29 and 30 December and half of the 31st
    assert!(
        (balance.total_balance - missing).abs() < 1e-9,
        "{balance:?}"
    );
    assert!(
        (holidays.days_remaining - remaining).abs() < 1e-9,
        "{holidays:?}"
    );

    app.vacation.entries = entries;
    app.vacation.is_loaded = true;
    let summary = shown_vacation(&app).unwrap();
    let days = summary.used_days + summary.booked_days;
    assert!((days - 2.5).abs() < 1e-9, "{summary:?}");
}

#[test]
fn the_form_announces_what_will_be_booked() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = form_2026(dir.path(), "23.12.2026", "28.12.2026", &[]);
    let text = |app: &EasyHarvest| app.planned_vacation().map(|p| p.to_string());
    assert_eq!(
        text(&app).unwrap(),
        "Books 2.50 days (20.50h) in 3 entries."
    );
    drop(app.update(Message::Vacation(VacationMsg::DayTypeHalf)));
    assert_eq!(
        text(&app).unwrap(),
        "Books 1.50 days (12.30h) in 3 entries."
    );
    for msg in [
        VacationMsg::FromChanged("24.12.2026".into()),
        VacationMsg::ToChanged(String::new()),
        VacationMsg::DayTypeFull,
    ] {
        drop(app.update(Message::Vacation(msg)));
    }
    assert_eq!(text(&app).unwrap(), "Books 0.50 days (4.10h) in 1 entry.");
    // A weekend books nothing.
    let saturday = VacationMsg::FromChanged("26.12.2026".into());
    drop(app.update(Message::Vacation(saturday)));
    assert_eq!(text(&app), None);
}

/// The labels of the two buttons with `from` to `to` of 2026 in the form.
fn labels(app: &mut EasyHarvest, from: &str, to: &str) -> (String, String) {
    for msg in [
        VacationMsg::FromChanged(from.into()),
        VacationMsg::ToChanged(to.into()),
    ] {
        drop(app.update(Message::Vacation(msg)));
    }
    app.day_type_labels()
}

fn with_hours(full: &str, half: &str) -> (String, String) {
    (
        format!("Full day  ({full}h)"),
        format!("Half day  ({half}h)"),
    )
}

fn without_hours() -> (String, String) {
    ("Full day".to_owned(), "Half day".to_owned())
}

#[test]
fn the_buttons_show_the_hours_of_a_single_booked_date() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = form_2026(dir.path(), "", "", &[]);
    assert_eq!(
        labels(&mut app, "23.12.2026", ""),
        with_hours("8.20", "4.10")
    );
    assert_eq!(
        labels(&mut app, "24.12.2026", "24.12.2026"),
        with_hours("4.10", "4.10")
    );
    // A Sunday, a holiday and a day before the first work day book nothing.
    assert_eq!(labels(&mut app, "27.12.2026", ""), without_hours());
    assert_eq!(labels(&mut app, "25.12.2026", ""), without_hours());
    app.own_mut().first_work_day = Some(d("2026-06-02"));
    assert_eq!(labels(&mut app, "01.06.2026", ""), without_hours());
    assert_eq!(labels(&mut app, "", ""), without_hours());
}

#[test]
fn the_buttons_of_a_range_show_no_hours() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = form_2026(dir.path(), "", "", &[]);
    let percentage = Percentage::new(0.8).unwrap();
    app.write_facts_with(|history| {
        let own = history.own.as_mut().unwrap();
        let change = PensumChange { percentage };
        own.pensum.changes.insert(d("2026-06-01"), change);
    })
    .unwrap();
    // Saturday before the change to Wednesday after it: every booked day has 6.56h.
    assert_eq!(
        labels(&mut app, "30.05.2026", "03.06.2026"),
        without_hours()
    );
    // Starting on a half holiday, and with only one day of the range booked.
    assert_eq!(
        labels(&mut app, "24.12.2026", "28.12.2026"),
        without_hours()
    );
    assert_eq!(
        labels(&mut app, "25.12.2026", "28.12.2026"),
        without_hours()
    );
}

#[test]
fn a_range_before_the_first_work_day_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = form_2026(dir.path(), "01.06.2026", "03.06.2026", &[]);
    app.own_mut().first_work_day = Some(d("2026-06-04"));
    drop(app.update(submit()));
    assert_eq!(
        app.vacation.form.as_ref().unwrap().error.as_deref(),
        Some("The selected range lies before your first work day (04.06.2026).")
    );
    assert_eq!(log.count("POST"), 0);
}

/// Whoever booked and went to another page would else hear nothing before they come back.
#[test]
fn a_failed_booking_is_told_on_the_page_that_is_open() {
    use crate::app::{NavMsg, Page};
    let text = "The vacation was not booked: Harvest did not answer.";
    for (page, told) in [(Page::Day, Some(text)), (Page::Vacation, None)] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.settings.holiday_task_ids = vec![1];
        app.page = Page::Vacation;
        for message in [
            VacationMsg::ShowForm,
            VacationMsg::FromChanged("16.01.2025".into()),
            VacationMsg::FormSubmit,
        ] {
            drop(app.update(Message::Vacation(message)));
        }
        assert!(app.vacation.booking);
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
        let failure = VacationBookingError::NotBooked("Harvest did not answer.".into());
        let answer = VacationMsg::EntriesCreated(Err(failure));
        drop(app.update(Message::Vacation(answer)));
        assert_eq!(app.notices.text().as_deref(), told);
        let form = app.vacation.form.as_ref().unwrap();
        assert_eq!(form.error.as_deref(), Some(text));
    }
}

/// The line is about the last try of the form, on another page or for who wants to quit. That is
/// over with the next try of the same form, but not with one of another.
#[test]
fn a_failure_in_the_banner_goes_with_the_next_try_of_that_form() {
    use crate::app::{LeavingMsg, Page};
    let text = "The vacation was not booked: Harvest did not answer.";
    let failure = || VacationBookingError::NotBooked("Harvest did not answer.".into());
    let fill = [
        VacationMsg::ShowForm,
        VacationMsg::FromChanged("16.01.2025".into()),
    ];
    for (is_same_form, quits) in [(true, true), (true, false), (false, true), (false, false)] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.settings.holiday_task_ids = vec![1];
        app.page = Page::Vacation;
        for message in fill.clone() {
            drop(app.update(Message::Vacation(message)));
        }
        // Two failures, each told in the banner.
        for _ in 0..2 {
            drop(app.update(Message::Vacation(VacationMsg::FormSubmit)));
            assert!(app.vacation.booking);
            if quits {
                drop(app.update(Message::QuitApp));
            } else {
                app.page = Page::Day;
            }
            let answer = VacationMsg::EntriesCreated(Err(failure()));
            drop(app.update(Message::Vacation(answer)));
            drop(app.update(Message::Leaving(LeavingMsg::Finished(Change::Vacation))));
            assert_eq!(app.notices.text().as_deref(), Some(text));
            app.page = Page::Vacation;
        }
        if !is_same_form {
            drop(app.update(Message::Vacation(VacationMsg::HideForm)));
            for message in fill.clone() {
                drop(app.update(Message::Vacation(message)));
            }
        }
        drop(app.update(Message::Vacation(VacationMsg::FormSubmit)));
        let left = (!is_same_form).then_some(text);
        assert_eq!(app.notices.text().as_deref(), left, "quits: {quits}");
    }
}

/// Days that stayed in Harvest are still there after the next try, however that ends.
#[test]
fn days_that_are_still_booked_stay_told_after_the_next_try() {
    let days = || vec![d("2025-01-16")];
    let cause = || "Harvest did not answer.".to_owned();
    for left in [
        VacationBookingError::Leftovers {
            days: days(),
            reason: cause(),
        },
        VacationBookingError::Unchecked {
            days: days(),
            reason: cause(),
        },
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.settings.holiday_task_ids = vec![1];
        for message in [
            VacationMsg::ShowForm,
            VacationMsg::FromChanged("16.01.2025".into()),
            VacationMsg::FormSubmit,
        ] {
            drop(app.update(Message::Vacation(message)));
        }
        let failed = VacationMsg::EntriesCreated(Err(left));
        drop(app.update(Message::Vacation(failed)));
        let told = app.notices.text();
        assert!(told.is_some());
        drop(app.update(Message::Vacation(VacationMsg::FormSubmit)));
        assert!(app.vacation.booking);
        assert_eq!(app.notices.text(), told);
    }
}
