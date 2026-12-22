use super::*;
use crate::app::Person;
use crate::app::harvest_stub::{
    Log, NO_ANSWER, NOBODY, client, connected, entry, entry_json, entry_list, no_entries, run, stub,
};
use std::sync::{Arc, Mutex};

const DAYS: [&str; 2] = ["2025-06-02", "2025-06-03"];

fn d(iso: &str) -> Date {
    Date::parse_iso(iso).unwrap()
}

fn two_days() -> VacationBooking {
    VacationBooking {
        entries: DAYS
            .into_iter()
            .map(|day| CreateTimeEntry {
                project_id: 10,
                task_id: 1,
                spent_date: day.to_owned(),
                hours: Some(8.0),
                notes: None,
            })
            .collect(),
        user_id: 1,
        holiday_task_ids: vec![1],
        full_day_hours: 8.0,
        allow_double: false,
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
    book_all_or_undo(&client(url), &two_days())
        .await
        .unwrap_err()
}

#[tokio::test]
async fn a_refused_day_undoes_the_others() {
    let (url, log) = harvest(refused(), false, 200);
    assert_eq!(
        failure(&url).await,
        VacationBookingError::NotBooked("API error (422)".into())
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

#[tokio::test]
async fn a_day_whose_answer_was_lost_is_named_only_if_it_is_there() {
    let (url, _) = harvest(NO_ANSWER, true, 200);
    let VacationBookingError::Leftovers { days, .. } = failure(&url).await else {
        panic!("the stored day is not named");
    };
    assert_eq!(days, vec![d(DAYS[1])]);

    let (url, _) = harvest(NO_ANSWER, false, 200);
    let err = failure(&url).await;
    assert!(matches!(err, VacationBookingError::NotBooked(_)), "{err:?}");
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

#[test]
fn only_more_than_a_full_day_is_double() {
    let booking = two_days();
    let vacation = |hours| entry(1, DAYS[0], hours, 1, false);
    let work = entry(1, DAYS[0], 4.0, 2, false);
    assert_eq!(booking.double_days(&[vacation(4.0)]), vec![d(DAYS[0])]);
    assert_eq!(booking.double_days(&[work]), vec![]);

    let mut halves = two_days();
    for day in &mut halves.entries {
        day.hours = Some(4.0);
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
    let friday = Date::new(2025, 6, 13).unwrap();
    let half = app.work_hours(Person::Own).daily_hours(friday) / 2.0;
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
    assert!(form.allow_double && !form.submitting);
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
