//! Bookings and deletions on the Vacation page while the form, the list or Harvest changes. Today is Wednesday, 15 January 2025.

use super::*;
use crate::app::harvest_stub::{
    Log, NO_ANSWER, Request, asked, assignment, connected, entry_json, entry_list, finish, run,
    stub,
};
use crate::app::{NavMsg, SettingsMsg};
use std::sync::{Arc, Mutex};

const MONDAY: &str = "2025-06-02";
const TUESDAY: &str = "2025-06-03";

/// The entries in Harvest: whose, ID, date and hours. All are on task 1.
type Stored = Arc<Mutex<Vec<(i64, i64, String, f64)>>>;

/// How Harvest answers a change instead of making it; `None` makes it.
type Refusal = fn(&Request) -> Option<(u16, String)>;

const NEVER: Refusal = |_| None;

fn put(stored: &Stored, who: i64, id: i64, date: &str) {
    let mut stored = stored.lock().unwrap();
    stored.push((who, id, date.to_owned(), 8.2));
}

/// A Harvest that keeps what is booked. The first new entry has the ID 101.
fn harvest(refusal: Refusal) -> (String, Log, Stored) {
    let stored = Stored::default();
    let inside = Arc::clone(&stored);
    let (url, log) = stub(move |request, count| {
        let mut stored = inside.lock().unwrap();
        if let Some(answer) = refusal(request) {
            return answer;
        }
        match request.method.as_str() {
            "POST" => {
                let body = request.json();
                let day = body["spent_date"].as_str().unwrap().to_owned();
                let hours = body["hours"].as_f64().unwrap();
                let id = 100 + i64::try_from(count).unwrap();
                let json = entry_json(id, &day, hours, body["task_id"].as_i64().unwrap(), false);
                stored.push((1, id, day, hours));
                (201, json)
            }
            "DELETE" => {
                let before = stored.len();
                stored.retain(|(_, id, ..)| request.path != format!("/time_entries/{id}"));
                let status = if stored.len() < before { 200 } else { 404 };
                (status, "{}".into())
            }
            // Nobody has a timer running.
            _ if request.path.contains("is_running=true") => entry_list(&[]),
            _ if request.path.starts_with("/time_entries?") => {
                let day = |name: &str| {
                    let mut parts = request.path.split(['?', '&']);
                    let day = parts.find_map(|part| part.strip_prefix(name));
                    day.unwrap().to_owned()
                };
                let (from, to) = (day("from="), day("to="));
                let who = asked(request).0;
                let found = stored
                    .iter()
                    .filter(|(of, _, date, _)| *of == who && (&from..=&to).contains(&date))
                    .map(|(_, id, date, hours)| entry_json(*id, date, *hours, 1, false));
                entry_list(&found.collect::<Vec<_>>())
            }
            _ => (
                200,
                r#"{"project_assignments":[],"total_pages":1}"#.to_owned(),
            ),
        }
    });
    (url, log, stored)
}

fn vacation(msg: VacationMsg) -> Message {
    Message::Vacation(msg)
}

fn open(page: Page) -> Message {
    Message::Nav(NavMsg::PageChanged(page))
}

/// The Vacation page of 2025 with what Harvest has.
async fn opened(dir: &std::path::Path, url: &str) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.settings.holiday_task_ids = vec![1];
    run(&mut app, open(Page::Vacation)).await;
    assert!(app.vacation.is_loaded);
    app
}

/// Opens the form and types the range.
fn fill(app: &mut EasyHarvest, from: &str, to: &str) {
    for msg in [
        VacationMsg::ShowForm,
        VacationMsg::FromChanged(from.into()),
        VacationMsg::ToChanged(to.into()),
    ] {
        drop(app.update(vacation(msg)));
    }
}

fn listed(app: &EasyHarvest) -> Vec<(i64, &str)> {
    let entries = app.vacation.entries.iter();
    entries.map(|e| (e.id, e.spent_date.as_str())).collect()
}

/// The dates of all entries that were sent.
fn posted(log: &Log) -> Vec<String> {
    let all = log.all();
    let posts = all.iter().filter(|r| r.method == "POST");
    posts
        .map(|r| r.json()["spent_date"].as_str().unwrap().to_owned())
        .collect()
}

/// Harvest deletes the day, but its answer is lost. The open page shows what is really booked.
#[tokio::test]
async fn after_a_deletion_without_an_answer_the_open_list_is_read_again() {
    let (url, _, stored) = harvest(|r| (r.method == "DELETE").then_some(NO_ANSWER));
    put(&stored, 1, 5, MONDAY);
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    let deletion = app.update(vacation(VacationMsg::DeleteEntry(5)));
    stored.lock().unwrap().clear();
    finish(&mut app, deletion).await;
    let told = app.notices.text().unwrap();
    assert!(told.contains("so it may be gone"), "{told}");
    assert_eq!(app.page, Page::Vacation);
    assert_eq!(listed(&app), [], "Harvest has no vacation any more");
}

/// The page is refreshed while the days are booked one by one. Then the second day is refused, and
/// the first one is taken back.
#[tokio::test]
async fn a_day_that_was_taken_back_does_not_stay_in_a_list_read_meanwhile() {
    let (url, log, stored) = harvest(|r| {
        let is_refused = r.method == "POST" && r.json()["spent_date"] == TUESDAY;
        is_refused.then(|| (422, "{}".into()))
    });
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    fill(&mut app, MONDAY, TUESDAY);
    let booking = app.update(vacation(VacationMsg::FormSubmit));
    // What Harvest has between the two days: the first one, with the ID it is about to get.
    put(&stored, 1, 101, MONDAY);
    run(&mut app, vacation(VacationMsg::Refresh)).await;
    assert_eq!(listed(&app), [(101, MONDAY)]);
    stored.lock().unwrap().clear();

    finish(&mut app, booking).await;
    assert!(stored.lock().unwrap().is_empty(), "nothing is left");
    assert_eq!(log.count("DELETE"), 1);
    let error = app.vacation.form.as_ref().unwrap().error.clone().unwrap();
    assert!(
        error.starts_with("The vacation was not booked: "),
        "{error}"
    );
    assert_eq!(listed(&app), [], "the page shows a day that is not booked");
}

/// The fields can be changed while a booking runs. What Harvest says then is about the range that
/// was sent, so nobody was asked about the new one.
#[tokio::test]
async fn a_range_typed_while_another_is_checked_is_not_booked_twice_without_a_question() {
    let (url, log, stored) = harvest(NEVER);
    put(&stored, 1, 5, MONDAY);
    put(&stored, 1, 6, TUESDAY);
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    fill(&mut app, MONDAY, "");
    let first = app.update(vacation(VacationMsg::FormSubmit));
    drop(app.update(vacation(VacationMsg::FromChanged(TUESDAY.into()))));
    finish(&mut app, first).await;
    assert_eq!(log.count("POST"), 0);
    let error = app.vacation.form.as_ref().unwrap().error.clone().unwrap();
    assert!(error.contains("already booked on 02.06.2025. "), "{error}");

    run(&mut app, vacation(VacationMsg::FormSubmit)).await;
    let is_doubled = posted(&log).iter().any(|day| day == TUESDAY);
    assert!(!is_doubled, "Tuesday is booked twice, and nobody was told");
}

/// The text names a button, so it may stand there only as long as the button does.
#[tokio::test]
async fn the_advice_to_book_anyway_goes_with_its_button() {
    let changes = [
        VacationMsg::FromChanged(TUESDAY.into()),
        VacationMsg::ToChanged(TUESDAY.into()),
        VacationMsg::TaskSelected(1),
        VacationMsg::DayTypeHalf,
        VacationMsg::DayTypeFull,
    ];
    let mut wrong = Vec::new();
    for change in changes {
        let (url, _, stored) = harvest(NEVER);
        put(&stored, 1, 5, MONDAY);
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path(), &url).await;
        fill(&mut app, MONDAY, "");
        run(&mut app, vacation(VacationMsg::FormSubmit)).await;
        let on_page = |texts: &[String]| {
            let advice = texts.iter().any(|t| t.contains("Press \"Book anyway\""));
            (advice, texts.iter().any(|t| t == "Book anyway"))
        };
        assert_eq!(on_page(&shown(&app).await), (true, true));
        let name = format!("{change:?}");
        drop(app.update(vacation(change)));
        let (advice, button) = on_page(&shown(&app).await);
        if advice != button {
            wrong.push(name);
        }
    }
    assert_eq!(wrong, [""; 0], "the text stays without the button");
}

/// The vacation task is changed in the settings while the form is open. With one task the form
/// does not show on which one it books.
#[tokio::test]
async fn an_open_form_does_not_book_on_a_task_that_is_no_vacation_any_more() {
    let (url, log, _) = harvest(NEVER);
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    app.assignments.push(assignment(20, "Beta", 2));
    fill(&mut app, MONDAY, "");
    drop(app.update(open(Page::Settings)));
    for task in [1, 2] {
        drop(app.update(Message::Settings(SettingsMsg::HolidayTaskToggle(task))));
    }
    assert_eq!(app.settings.holiday_task_ids, [2]);
    run(&mut app, open(Page::Vacation)).await;
    run(&mut app, vacation(VacationMsg::FormSubmit)).await;
    let all = log.all();
    let posts = all.iter().filter(|r| r.method == "POST");
    let tasks: Vec<_> = posts.map(|r| r.json()["task_id"].clone()).collect();
    assert!(!tasks.contains(&1.into()), "booked on task 1: {tasks:?}");
}

/// The Day page is opened, and answers, while today is still being booked as vacation.
#[tokio::test]
async fn vacation_of_the_shown_day_that_is_booked_late_is_on_the_day_page() {
    let (url, _, _) = harvest(NEVER);
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    fill(&mut app, "15.01.2025", "");
    let booking = app.update(vacation(VacationMsg::FormSubmit));
    run(&mut app, open(Page::Day)).await;
    assert!(app.is_day_known() && app.entries.is_empty());
    finish(&mut app, booking).await;
    let day: Vec<_> = app.entries.iter().map(|e| e.id).collect();
    assert_eq!(day, [101], "the open day does not show its vacation");
}

/// The form names Monday. Before "Book anyway" is pressed, Tuesday is booked on another computer.
#[tokio::test]
async fn book_anyway_counts_only_for_the_days_that_were_named() {
    let (url, log, stored) = harvest(NEVER);
    put(&stored, 1, 5, MONDAY);
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    fill(&mut app, MONDAY, TUESDAY);
    run(&mut app, vacation(VacationMsg::FormSubmit)).await;
    let error = app.vacation.form.as_ref().unwrap().error.clone().unwrap();
    assert!(error.contains("already booked on 02.06.2025. "), "{error}");

    put(&stored, 1, 6, TUESDAY);
    run(&mut app, vacation(VacationMsg::FormSubmit)).await;
    let is_doubled = posted(&log).iter().any(|day| day == TUESDAY);
    assert!(!is_doubled, "Tuesday is booked twice, and nobody was told");

    // Now both were named, so the next press books them.
    let error = app.vacation.form.as_ref().unwrap().error.clone().unwrap();
    let both = "already booked on 02.06.2025, 03.06.2025. ";
    assert!(error.contains(both), "{error}");
    run(&mut app, vacation(VacationMsg::FormSubmit)).await;
    assert_eq!(posted(&log), [MONDAY, TUESDAY]);
}

/// With several vacation tasks left nobody but the user knows which one is meant.
#[tokio::test]
async fn a_form_whose_task_is_gone_asks_which_of_the_others_it_is() {
    let (url, log, _) = harvest(NEVER);
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    app.assignments.push(assignment(20, "Beta", 2));
    app.assignments.push(assignment(30, "Gamma", 3));
    fill(&mut app, MONDAY, "");
    app.settings.holiday_task_ids = vec![2, 3];
    run(&mut app, vacation(VacationMsg::FormSubmit)).await;
    assert_eq!(log.count("POST"), 0);
    let form = app.vacation.form.as_ref().unwrap();
    assert_eq!(
        form.error.as_deref(),
        Some("Please select a vacation task.")
    );

    drop(app.update(vacation(VacationMsg::TaskSelected(3))));
    run(&mut app, vacation(VacationMsg::FormSubmit)).await;
    let all = log.all();
    let posts = all.iter().filter(|r| r.method == "POST");
    let tasks: Vec<_> = posts.map(|r| r.json()["task_id"].clone()).collect();
    assert_eq!(tasks, [3]);
}

/// The Day page is opened after Harvest has stored the first day and before it is taken back.
#[tokio::test]
async fn a_day_that_was_taken_back_does_not_stay_on_the_day_page() {
    let (url, _, stored) = harvest(|r| {
        let is_refused = r.method == "POST" && r.json()["spent_date"] == "2025-01-16";
        is_refused.then(|| (422, "{}".into()))
    });
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &url).await;
    fill(&mut app, "15.01.2025", "16.01.2025");
    let booking = app.update(vacation(VacationMsg::FormSubmit));
    put(&stored, 1, 101, "2025-01-15");
    run(&mut app, open(Page::Day)).await;
    assert_eq!(app.entries.len(), 1);
    stored.lock().unwrap().clear();
    finish(&mut app, booking).await;
    let day: Vec<_> = app.entries.iter().map(|e| e.id).collect();
    assert_eq!(day, [0; 0], "the day shows vacation that is not booked");
}
