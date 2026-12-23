use super::super::harvest_stub::{
    Log, NO_ANSWER, NOBODY, Request, connected, entry_json, entry_list, finish, messages, run, stub,
};
use super::super::{Clock, NavMsg, PensumRow, SettingsMsg, TeamMsg, WorkDayMsg};
use super::*;
use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::state::pensum_history::ComputedCarryover;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::{Time, Zone};
use std::path::Path;
use std::sync::{Arc, Mutex};

const OWN: Person = Person::Own;
const SAM: Person = Person::Member(9);
const VACATION: i64 = 99;

fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

/// An entry as the stand-in for Harvest holds it.
#[derive(Debug, Clone)]
struct Held {
    id: i64,
    date: &'static str,
    hours: f64,
    task: i64,
    locked: bool,
    running: bool,
}

fn held(id: i64, date: &'static str, hours: f64) -> Held {
    Held {
        id,
        date,
        hours,
        task: VACATION,
        locked: false,
        running: false,
    }
}

type Entries = Arc<Mutex<Vec<Held>>>;

/// What the stand-in answers to a change of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fault {
    Refused,
    /// The change is made, but no answer arrives.
    Unanswered,
}

fn between<'a>(request: &'a Request, name: &str) -> &'a str {
    let mut parts = request.path.split(['?', '&']);
    parts.find_map(|part| part.strip_prefix(name)).unwrap()
}

/// A Harvest with `entries` that carries out changes; the one of entry `faulty` fails.
fn harvest(entries: &[Held], faulty: Option<(i64, Fault)>) -> (String, Log, Entries) {
    let entries: Entries = Arc::new(Mutex::new(entries.to_vec()));
    let store = Arc::clone(&entries);
    let (url, log) = stub(move |request, _| {
        let mut entries = store.lock().unwrap();
        let json = |e: &Held| {
            let json = entry_json(e.id, e.date, e.hours, e.task, e.running);
            json.replace(
                r#""is_locked":false"#,
                &format!(r#""is_locked":{}"#, e.locked),
            )
        };
        if request.method == "GET" {
            let range = between(request, "from=")..=between(request, "to=");
            let found = entries.iter().filter(|e| range.contains(&e.date));
            return entry_list(&found.map(json).collect::<Vec<_>>());
        }
        let id: i64 = request
            .path
            .rsplit('/')
            .next()
            .unwrap()
            .parse()
            .expect("only single entries are changed");
        let fault = faulty.filter(|(of, _)| *of == id).map(|(_, fault)| fault);
        if fault == Some(Fault::Refused) {
            return (422, "{}".to_owned());
        }
        let entry = entries.iter_mut().find(|e| e.id == id).unwrap();
        entry.hours = request.json()["hours"].as_f64().unwrap();
        if fault == Some(Fault::Unanswered) {
            return NO_ANSWER;
        }
        (200, json(entry))
    });
    (url, log, entries)
}

/// The app on 15 January 2025 at 100 % of 41 hours: the user and Sam work since 2024.
fn app(dir: &Path, url: &str) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.page = Page::Settings;
    app.settings.team_lead_mode = true;
    app.settings.first_work_day = Some(d(2024, 1, 1));
    app.settings.holiday_task_ids = vec![VACATION];
    app.settings.zero_carryovers_checked = Some(d(2025, 1, 1));
    app.team_settings.members.push(TeamMember {
        harvest_user_id: 9,
        display_name: "Sam".into(),
        work_percentage: 1.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![VACATION],
        first_work_day: Some(d(2024, 1, 1)),
        carryover: BTreeMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    });
    app
}

/// Enters a change in the list of `who` and returns the task of its save.
fn change(app: &mut EasyHarvest, who: Person, date: &str, percent: &str) -> Task<Message> {
    for msg in [
        PensumMsg::AddOpen(who),
        PensumMsg::DateChanged(date.into()),
        PensumMsg::PercentageChanged(percent.into()),
    ] {
        drop(app.update(Message::Pensum(msg)));
    }
    let task = app.update(Message::Pensum(PensumMsg::Save));
    assert!(app.pensum_form(who).is_none(), "saved");
    task
}

/// [`change`], with everything that follows.
async fn changed(app: &mut EasyHarvest, who: Person, date: &str, percent: &str) {
    let task = change(app, who, date, percent);
    finish(app, task).await;
}

async fn press(app: &mut EasyHarvest) {
    run(app, Message::Pensum(PensumMsg::CorrectBookings)).await;
}

fn lines(app: &EasyHarvest, who: Person) -> Vec<String> {
    app.pensum_follow_up(who)
        .map_or_default(|listed| listed.bookings)
}

/// The requests that change something: method, path and body, with its hours rounded.
fn sent(log: &Log) -> Vec<(String, serde_json::Value)> {
    let requests = log.all().into_iter().filter(|r| r.method != "GET");
    requests
        .map(|r| {
            let mut body = r.json();
            let hours = body["hours"].as_f64().unwrap();
            body["hours"] = ((hours * 1000.0).round() / 1000.0).into();
            (r.line(), body)
        })
        .collect()
}

fn patch(id: i64, hours: f64) -> (String, serde_json::Value) {
    let line = format!("PATCH /time_entries/{id}");
    (line, serde_json::json!({ "hours": hours }))
}

/// The ranges read for `user` that are not whole past years, which the carryover reads.
fn ranges(log: &Log, user: i64) -> Vec<(String, String)> {
    let user = user.to_string();
    let requests = log.all().into_iter().filter(|r| r.method == "GET");
    requests
        .filter(|r| between(r, "user_id=") == user)
        .map(|r| (between(&r, "from=").into(), between(&r, "to=").into()))
        .filter(|(from, to): &(String, String)| from != "2024-01-01" || to != "2024-12-31")
        .collect()
}

fn mark(app: &EasyHarvest) -> Option<i32> {
    app.person_pensum(OWN).unwrap().recalculate_from
}

// ── What is listed ───────────────────────────────────────────────────────────

/// Before the change, a week with a holiday, a half day, an entry of 3 hours, one of another
/// task, a locked one and a half holiday.
fn a_year() -> Vec<Held> {
    vec![
        held(1, "2024-06-28", 8.2),
        held(2, "2024-07-31", 8.2),
        held(3, "2024-08-02", 8.2),
        held(4, "2024-08-05", 8.2),
        held(5, "2024-08-07", 4.1),
        held(6, "2024-08-08", 3.0),
        Held {
            task: 1,
            ..held(7, "2024-08-09", 8.2)
        },
        Held {
            locked: true,
            ..held(8, "2024-09-10", 8.2)
        },
        held(9, "2024-12-24", 4.1),
        held(10, "2025-03-03", 8.2),
        held(11, "2026-03-03", 6.56),
    ]
}

const A_YEAR: [&str; 5] = [
    "31.07.2024 to 05.08.2024: 8.2 h per day, now 6.6 h",
    "07.08.2024: 4.1 h, now 3.3 h",
    "10.09.2024: 8.2 h, now 6.6 h (locked in Harvest)",
    "24.12.2024: 4.1 h, now 3.3 h",
    "03.03.2025: 8.2 h, now 6.6 h",
];

#[tokio::test]
async fn vacation_with_the_old_hours_is_listed_by_run_of_days() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&a_year(), None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let expected = ListedFollowUp {
        bookings: A_YEAR.map(String::from).to_vec(),
        correct: Some("Correct 6 bookings in Harvest".into()),
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));
    assert_eq!(app.pensum_follow_up(SAM), None);
    assert_eq!(sent(&log), [], "nothing is sent without the button");
}

fn stale(id: i64, date: Date, booked: f64, correct: f64) -> StaleBooking {
    StaleBooking {
        entry_id: id,
        date,
        booked,
        correct,
        is_locked: false,
    }
}

#[test]
fn a_run_ends_at_a_work_day_without_vacation_and_at_other_hours() {
    let full_time = WorkHours {
        weekly: 41.0,
        pensum: Pensum::constant(Percentage::FULL),
    };
    let on = |day, booked, correct| stale(1, d(2025, 3, day), booked, correct);
    let text = |bookings: &[StaleBooking]| booking_lines(bookings, &full_time);
    // Thursday, Friday, Monday, Wednesday.
    let days = [6, 7, 10, 12].map(|day| on(day, 8.2, 6.56));
    assert_eq!(
        text(&days),
        [
            "06.03.2025 to 10.03.2025: 8.2 h per day, now 6.6 h",
            "12.03.2025: 8.2 h, now 6.6 h",
        ]
    );
    let other = [on(6, 8.2, 6.56), on(7, 4.1, 3.28), on(10, 8.2, 6.56)];
    assert_eq!(text(&other).len(), 3);
    // Two halves on each day are two runs, not one with half the hours.
    let halves = [6, 6, 7, 7].map(|day| on(day, 4.1, 3.28));
    let run = "06.03.2025 to 07.03.2025: 4.1 h per day, now 3.3 h";
    assert_eq!(text(&halves), [run, run]);
    // 80 % to 81 %: one decimal does not tell them apart.
    let close = "06.03.2025: 6.56 h, now 6.64 h";
    assert_eq!(text(&[on(6, 6.56, 6.642)]), [close]);
}

#[tokio::test]
async fn each_year_up_to_next_year_is_read_once_from_the_first_changed_day() {
    let known = |app: &mut EasyHarvest, first_work_day| {
        app.settings.first_work_day = first_work_day;
        app.change_history(|history| {
            let own = history.own.as_mut().unwrap();
            own.carryover.insert(
                2023,
                ComputedCarryover {
                    vacation_days: 1.0,
                    overtime_hours: 1.0,
                    adopted: true,
                    vacation_days_per_year: None,
                },
            );
        })
        .unwrap();
    };
    let start = PensumMsg::EditOpen(OWN, PensumRow::Start);
    let add = PensumMsg::AddOpen(OWN);
    for (open, date, first_work_day, first_days) in [
        (&add, "01.07.2024", None, vec!["2024-07-01"]),
        (&start, "", Some(d(2024, 3, 1)), vec!["2024-03-01"]),
        // Without a beginning the year before the first carryover is the first.
        (&start, "", None, {
            vec!["2022-01-01", "2023-01-01", "2024-01-01"]
        }),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log, _) = harvest(&[], None);
        let mut app = app(dir.path(), &url);
        known(&mut app, first_work_day);
        for msg in [
            open.clone(),
            PensumMsg::DateChanged(date.into()),
            PensumMsg::PercentageChanged("80".into()),
            PensumMsg::Save,
        ] {
            drop(app.update(Message::Pensum(msg)));
        }
        // Without the job of the save only the search asks Harvest.
        let search = app.read_bookings(OWN);
        for message in messages(search).await {
            drop(app.update(message));
        }
        let requests = log.all();
        let read: Vec<_> = requests
            .iter()
            .map(|r| (between(r, "from="), between(r, "to=").to_owned()))
            .collect();
        let expected: Vec<_> = first_days
            .into_iter()
            .chain(["2025-01-01", "2026-01-01"])
            .map(|from| (from, format!("{}-12-31", from.split('-').next().unwrap())))
            .collect();
        assert_eq!(read, expected, "{date} {first_work_day:?}");
        assert_eq!(app.pensum_follow_up(OWN), None, "nothing found");
    }
}

#[tokio::test]
async fn nothing_is_shown_or_read_when_nothing_can_be_wrong() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&a_year(), None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "100").await;
    assert_eq!(app.pensum_follow_up(OWN), None, "the same pensum");
    changed(&mut app, OWN, "01.02.2027", "80").await;
    assert_eq!(app.pensum_follow_up(OWN), None, "after next year");
    app.settings.holiday_task_ids.clear();
    changed(&mut app, OWN, "01.08.2024", "80").await;
    assert_eq!(app.pensum_follow_up(OWN), None, "no vacation task");
    assert_eq!(ranges(&log, 1), []);
    // Other weekly hours are no change of the pensum.
    app.settings.holiday_task_ids = vec![VACATION];
    app.fill_profile_form();
    app.settings_form.weekly_hours_input = "40".into();
    run(&mut app, Message::Settings(SettingsMsg::SaveProfile)).await;
    assert_eq!(app.settings.total_weekly_hours, 40.0);
    assert_eq!(app.pensum_follow_up(OWN), None);
    assert_eq!(ranges(&log, 1), []);
}

#[tokio::test]
async fn editing_and_deleting_a_change_are_followed_too() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(
        &[held(1, "2024-08-05", 8.2), held(2, "2024-08-06", 6.56)],
        None,
    );
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    assert_eq!(lines(&app, OWN), ["05.08.2024: 8.2 h, now 6.6 h"]);
    let row = PensumRow::From(d(2024, 7, 1));
    run(&mut app, Message::Pensum(PensumMsg::EditOpen(OWN, row))).await;
    let percent = PensumMsg::PercentageChanged("50".into());
    run(&mut app, Message::Pensum(percent)).await;
    run(&mut app, Message::Pensum(PensumMsg::Save)).await;
    assert_eq!(lines(&app, OWN), ["06.08.2024: 6.6 h, now 4.1 h"]);

    changed(&mut app, OWN, "01.08.2024", "80").await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    let delete = Message::Pensum(PensumMsg::Delete(OWN, d(2024, 8, 1)));
    run(&mut app, delete.clone()).await;
    let expected = ["06.08.2024: 6.6 h, now 4.1 h"];
    assert_eq!(lines(&app, OWN), expected);
    run(&mut app, delete).await;
    assert_eq!(lines(&app, OWN), expected, "a second click changes nothing");
}

#[tokio::test]
async fn what_was_entered_by_hand_in_the_affected_years_is_named_with_year_and_value() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[], None);
    let mut app = app(dir.path(), &url);
    let typed = |holiday_hours, overtime_hours, is_user_defined| YearCarryover {
        holiday_hours,
        overtime_hours,
        is_user_defined,
        ..YearCarryover::default()
    };
    let adjusted = |hours, year| {
        let mut store = OvertimeAdjustmentStore::default();
        for (id, year) in [(1, year - 1), (2, year)] {
            store.adjustments_for_mut(year).push(OvertimeAdjustment {
                id,
                date: format!("{year}-12-31"),
                hours,
                reason: "Pensum".into(),
            });
        }
        store
    };
    *app.overtime_adjustments = adjusted(-12.5, 2024);
    app.settings.carryover = BTreeMap::from([
        (2023, typed(8.2, 1.0, true)),
        (2024, typed(16.4, 5.5, true)),
        (2025, typed(16.4, -3.0, true)),
    ]);
    let sam = &mut app.team_settings.members[0];
    sam.overtime_adjustments = adjusted(4.0, 2024);
    sam.carryover.insert(2025, typed(8.2, 1.0, false));

    changed(&mut app, OWN, "01.07.2024", "80").await;
    let expected = ListedFollowUp {
        by_hand: vec![
            "Adjustment of 31.12.2024: -12.50h (Pensum)".into(),
            "Carryover 2023 \u{2192} 2024: 2.00d (16.4h) vacation, +5.5h overtime".into(),
            "Carryover 2024 \u{2192} 2025: 2.50d (16.4h) vacation, -3.0h overtime".into(),
        ],
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));
    assert_eq!(app.overtime_adjustments.adjustments_total(2024), -12.5);
    assert!(app.settings.carryover[&2025].is_user_defined);

    changed(&mut app, SAM, "01.07.2024", "80").await;
    let sam = app.pensum_follow_up(SAM).unwrap();
    assert_eq!(sam.by_hand, ["Adjustment of 31.12.2024: +4.00h (Pensum)"]);
    assert_eq!(sent(&log), []);
}

// ── Correcting ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn the_button_sends_only_the_hours_of_the_open_bookings() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, entries) = harvest(&a_year(), None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    press(&mut app).await;
    let (day, half) = (6.56, 3.28);
    let expected = [
        patch(2, day),
        patch(3, day),
        patch(4, day),
        patch(5, half),
        patch(9, half),
        patch(10, day),
    ];
    assert_eq!(sent(&log), expected);
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert_eq!(listed.bookings, [A_YEAR[2]], "the locked one is left");
    assert_eq!((listed.correct, listed.problems), (None, vec![]));
    assert_eq!(app.error_banner, None);
    assert!((entries.lock().unwrap()[1].hours - day).abs() < 1e-9);

    press(&mut app).await;
    assert_eq!(
        sent(&log).len(),
        expected.len(),
        "a locked one is never sent"
    );
}

#[tokio::test]
async fn a_corrected_list_disappears() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let correct = app.pensum_follow_up(OWN).unwrap().correct;
    assert_eq!(correct.as_deref(), Some("Correct 1 booking in Harvest"));
    press(&mut app).await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    assert_eq!(sent(&log), [patch(1, 6.56)]);
}

#[tokio::test]
async fn bookings_that_changed_since_they_were_listed_are_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let days = [
        "2025-03-03",
        "2025-03-04",
        "2025-03-05",
        "2025-03-06",
        "2025-03-07",
        "2025-03-10",
        "2025-03-11",
    ];
    let listed: Vec<_> = (1..)
        .zip(days)
        .map(|(id, day)| held(id, day, 8.2))
        .collect();
    let (url, log, entries) = harvest(&listed, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    {
        let mut entries = entries.lock().unwrap();
        entries[1].hours = 4.1;
        entries[2].locked = true;
        entries[3].running = true;
        entries[4].date = "2025-04-07";
        entries[5].task = 1;
        entries.remove(6);
        entries.push(held(8, "2025-05-05", 8.2));
    };
    press(&mut app).await;
    assert_eq!(sent(&log), [patch(1, 6.56)]);
    let expected = [
        "04.03.2025: 4.1 h, now 3.3 h",
        "05.03.2025: 8.2 h, now 6.6 h (locked in Harvest)",
        "07.04.2025: 8.2 h, now 6.6 h",
        "05.05.2025: 8.2 h, now 6.6 h",
    ];
    assert_eq!(
        lines(&app, OWN),
        expected,
        "the list shows what is there now"
    );
}

#[tokio::test]
async fn an_error_in_the_second_of_three_leaves_two_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let days = ["2024-08-05", "2024-08-06", "2024-08-07"];
    let three: Vec<_> = (1..)
        .zip(days)
        .map(|(id, day)| held(id, day, 8.2))
        .collect();
    let (url, log, _) = harvest(&three, Some((2, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let jobs = app.carryover_jobs.last_number;
    press(&mut app).await;
    let day = 6.56;
    assert_eq!(sent(&log), [patch(1, day), patch(2, day)]);
    let expected = ListedFollowUp {
        bookings: vec!["06.08.2024 to 07.08.2024: 8.2 h per day, now 6.6 h".into()],
        problems: vec!["The correction stopped at 06.08.2024: API error (422)".into()],
        correct: Some("Correct 2 bookings in Harvest".into()),
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));
    assert_eq!(app.error_banner, None);
    // The first one is in a past year.
    assert_eq!(app.carryover_jobs.last_number, jobs + 1);
    assert_eq!(mark(&app), None, "calculated again");
}

/// At half the pensum the new full day is the old half day, and the other way round.
#[tokio::test]
async fn a_corrected_booking_is_never_corrected_again() {
    for (start, percent, booked, correct) in [("100", "50", 8.2, 4.1), ("50", "100", 2.05, 4.1)] {
        for fault in [
            None,
            Some((2, Fault::Unanswered)),
            Some((2, Fault::Refused)),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let two = [held(1, "2025-03-03", booked), held(2, "2025-03-04", booked)];
            let (url, log, _) = harvest(&two, fault);
            let mut app = app(dir.path(), &url);
            app.settings.work_percentage = start.parse::<f64>().unwrap() / 100.0;
            changed(&mut app, OWN, "01.02.2025", percent).await;
            press(&mut app).await;
            let once = [patch(1, correct), patch(2, correct)];
            assert_eq!(sent(&log), once);
            let left = app.pensum_follow_up(OWN);
            if fault == Some((2, Fault::Refused)) {
                assert_eq!(left.unwrap().bookings.len(), 1, "only the refused one");
                press(&mut app).await;
                assert_eq!(sent(&log)[2..], [patch(2, correct)]);
                assert_eq!(lines(&app, OWN).len(), 1, "also after a second press");
            } else {
                assert_eq!(left, None, "{start} to {percent}, {fault:?}");
            }
        }
    }
}

#[tokio::test]
async fn a_second_press_and_closing_do_nothing_while_it_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let first = app.update(Message::Pensum(PensumMsg::CorrectBookings));
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert_eq!(listed.running, Some("The bookings are being corrected"));
    assert_eq!(listed.correct, None);
    assert_eq!(listed.bookings, ["03.03.2025: 8.2 h, now 6.6 h"]);
    for msg in [
        PensumMsg::CorrectBookings,
        PensumMsg::ReadBookingsAgain(OWN),
        PensumMsg::CloseFollowUp(OWN),
    ] {
        assert_eq!(app.update(Message::Pensum(msg)).units(), 0);
        assert_eq!(app.pensum_follow_up(OWN).unwrap(), listed);
    }
    finish(&mut app, first).await;
    assert_eq!(sent(&log), [patch(1, 6.56)]);
}

#[tokio::test]
async fn nothing_is_ever_sent_for_a_member() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, SAM, "01.07.2024", "80").await;
    let expected = ListedFollowUp {
        bookings: vec!["03.03.2025: 8.2 h, now 6.6 h".into()],
        hint: Some("The app corrects only your own bookings."),
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(SAM), Some(expected));
    assert!(ranges(&log, 9).contains(&("2024-07-01".into(), "2024-12-31".into())));
    press(&mut app).await;
    let correction = Correction {
        sent: Vec::new(),
        stopped: None,
        left: Ok(Vec::new()),
    };
    let answer = PensumMsg::BookingsCorrected(app.follow_up_gen, correction);
    run(&mut app, Message::Pensum(answer)).await;
    assert_eq!(sent(&log), []);
    assert_eq!(lines(&app, SAM).len(), 1);
}

#[tokio::test]
async fn nothing_is_sent_while_a_member_is_viewed() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    app.impersonating = Some(9);
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert_eq!(listed.correct, None);
    assert_eq!(
        listed.hint,
        Some("Exit the read-only view to correct them.")
    );
    press(&mut app).await;
    assert_eq!(sent(&log), []);
}

// ── What follows a correction ────────────────────────────────────────────────

#[tokio::test]
async fn the_carryover_is_calculated_again_from_the_corrected_hours() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2024-08-05", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let days = |app: &EasyHarvest| {
        let person = app.person_pensum(OWN).unwrap();
        person.carryover[&2025].vacation_days
    };
    assert!((days(&app) - 23.75).abs() < 1e-9, "{}", days(&app));

    let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings));
    assert_eq!(mark(&app), Some(2024), "before anything is sent");
    assert_eq!(sent(&log), []);
    // A new job would count the old hours and remove the mark.
    assert_eq!(app.start_carryover_job(OWN).units(), 0);
    assert_eq!(mark(&app), Some(2024));
    let (stored, _) = easy_harvest_store::pensum_history::load(dir.path());
    let stored = stored.own.as_ref().unwrap().recalculate_from;
    assert_eq!(stored, Some(2024), "also after a restart");

    finish(&mut app, correction).await;
    assert_eq!(mark(&app), None);
    assert!((days(&app) - 24.0).abs() < 1e-9, "{}", days(&app));
}

/// The job of the save may still run when the button is pressed; it read the old hours.
#[tokio::test]
async fn a_carryover_calculated_before_the_correction_does_not_count() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2024-08-05", 8.2)], None);
    let mut app = app(dir.path(), &url);
    let save = change(&mut app, OWN, "01.07.2024", "80");
    let answers = messages(save).await;
    let (found, carryover): (Vec<_>, Vec<_>) = answers
        .into_iter()
        .partition(|m| matches!(m, Message::Pensum(PensumMsg::BookingsRead(..))));
    for message in found {
        drop(app.update(message));
    }
    let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings));
    assert_eq!(carryover.len(), 1);
    for message in carryover {
        drop(app.update(message));
    }
    assert_eq!(mark(&app), Some(2024));
    finish(&mut app, correction).await;
    assert_eq!(mark(&app), None);
}

#[tokio::test]
async fn a_member_who_is_added_again_starts_without_a_list() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    for msg in [
        PensumMsg::EditOpen(SAM, PensumRow::Start),
        PensumMsg::PercentageChanged("80".into()),
        PensumMsg::Save,
    ] {
        run(&mut app, Message::Pensum(msg)).await;
    }
    assert_eq!(lines(&app, SAM).len(), 1);
    drop(app.update(Message::Team(TeamMsg::RemoveMember(9))));
    for msg in [
        TeamMsg::NameChanged("Sam".into()),
        TeamMsg::HarvestIdChanged("9".into()),
        TeamMsg::PercentageChanged("80".into()),
        TeamMsg::AddMember,
    ] {
        drop(app.update(Message::Team(msg)));
    }
    assert!(app.team_settings.member(9).is_some());
    assert_eq!(app.pensum_follow_up(SAM), None);
}

#[tokio::test]
async fn a_correction_in_this_year_marks_no_year() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings));
    assert_eq!(mark(&app), None);
    finish(&mut app, correction).await;
    assert_eq!(app.pensum_follow_up(OWN), None);
}

#[tokio::test]
async fn a_correction_ended_by_another_save_leaves_its_years_to_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2024-08-05", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings));
    let later = change(&mut app, OWN, "01.03.2025", "60");
    assert!(messages(correction).await.is_empty(), "stopped");
    assert_eq!(sent(&log), []);
    assert_eq!(mark(&app), Some(2024));
    assert!(app.is_carryover_updating(OWN));
    finish(&mut app, later).await;
    assert_eq!(mark(&app), None);
}

#[tokio::test]
async fn the_pages_with_bookings_are_loaded_again() {
    for (page, reads) in [
        (Page::Settings, false),
        (Page::Vacation, true),
        (Page::Stats, true),
        (Page::Day, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log, _) = harvest(&[held(1, "2025-01-15", 8.2)], None);
        let mut app = app(dir.path(), &url);
        changed(&mut app, OWN, "01.01.2025", "80").await;
        app.vacation.stale = false;
        let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings));
        let before = app.vacation_gen + app.stats_gen + app.entries_gen;
        app.page = page.clone();
        finish(&mut app, correction).await;
        let after = app.vacation_gen + app.stats_gen + app.entries_gen;
        assert_eq!(after - before, u64::from(reads), "{page:?}");
        assert_eq!(app.vacation.stale, page != Page::Vacation, "{page:?}");
        assert_eq!(sent(&log).len(), 1);
    }
}

// ── Errors and answers that no longer count ──────────────────────────────────

#[tokio::test]
async fn an_error_while_reading_is_shown_at_the_list_and_can_be_tried_again() {
    let dir = tempfile::tempdir().unwrap();
    let offline = Arc::new(Mutex::new(true));
    let is_offline = Arc::clone(&offline);
    let (url, log) = stub(move |request, _| {
        // The carryover asks for whole years only.
        if *is_offline.lock().unwrap() && between(request, "from=") == "2024-07-01" {
            return (503, String::new());
        }
        let first = between(request, "from=") == "2024-07-01";
        let entry = entry_json(1, "2024-08-05", 8.2, VACATION, false);
        entry_list(&if first { vec![entry] } else { vec![] })
    });
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let failed = ListedFollowUp {
        problems: vec!["The booked vacation could not be read: API error (503)".into()],
        can_try_again: true,
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN).unwrap(), failed);
    assert_eq!(app.error_banner, None);
    press(&mut app).await;
    assert_eq!(app.pensum_follow_up(OWN).unwrap(), failed);

    *offline.lock().unwrap() = false;
    let again = Message::Pensum(PensumMsg::ReadBookingsAgain(OWN));
    run(&mut app, again.clone()).await;
    assert_eq!(lines(&app, OWN), ["05.08.2024: 8.2 h, now 6.6 h"]);
    // The entries cannot be read when the button is pressed: nothing is sent.
    *offline.lock().unwrap() = true;
    press(&mut app).await;
    assert_eq!(app.pensum_follow_up(OWN).unwrap(), failed);
    assert_eq!(sent(&log), []);
    assert_eq!(app.error_banner, None);
}

#[tokio::test]
async fn without_a_profile_the_list_says_so_and_asks_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY);
    app.harvest_user_id = None;
    let task = change(&mut app, OWN, "01.02.2025", "80");
    let listed = app.pensum_follow_up(OWN).unwrap();
    let text = "The booked vacation could not be read: Harvest is not connected yet";
    assert_eq!(listed.problems, [text]);
    assert!(listed.can_try_again);
    let sent = messages(task).await;
    assert!(sent.iter().any(|m| matches!(m, Message::LoadProfile)));
}

#[tokio::test]
async fn a_closed_list_is_gone() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    changed(&mut app, SAM, "01.07.2024", "80").await;
    // Another page and back keeps it.
    for page in [Page::Day, Page::Settings] {
        drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
    }
    assert_eq!(lines(&app, OWN).len(), 1);
    run(&mut app, Message::Pensum(PensumMsg::CloseFollowUp(OWN))).await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    assert_eq!(lines(&app, SAM).len(), 1);
}

/// What ends the search or a correction, and whose.
type End = (&'static str, Person, fn(&mut EasyHarvest, &Path));

const ENDS: [End; 7] = [
    ("a later save", OWN, |app, _| {
        drop(change(app, OWN, "01.02.2025", "60"));
    }),
    ("log out", OWN, |app, _| {
        drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    }),
    ("another folder", OWN, |app, other| {
        app.settings_form.data_dir_input = other.display().to_string();
        let change = app.change_data_folder(&other.join("bootstrap.json"));
        drop(change.unwrap());
    }),
    ("an unusable history", OWN, |app, _| {
        let file = app.settings.data_dir.join("pensum_history.json");
        std::fs::write(file, "{").unwrap();
        drop(app.update(Message::Pensum(PensumMsg::TryAgain)));
        assert!(!app.has_usable_history());
    }),
    ("other weekly hours", OWN, |app, _| {
        app.fill_profile_form();
        app.settings_form.weekly_hours_input = "40".into();
        drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    }),
    ("a change of another computer", OWN, |app, _| {
        let file = app.settings.data_dir.join("pensum_history.json");
        let text = std::fs::read_to_string(&file).unwrap();
        let mut history: serde_json::Value = serde_json::from_str(&text).unwrap();
        history["own"]["changes"]["2025-06-01"] = serde_json::json!({ "percentage": 0.5 });
        std::fs::write(file, history.to_string()).unwrap();
        app.reread_history().unwrap();
    }),
    ("removing the member", SAM, |app, _| {
        drop(app.update(Message::Team(TeamMsg::RemoveMember(9))));
    }),
];

#[tokio::test]
async fn an_answer_counts_only_for_the_person_and_the_change_it_was_read_for() {
    for (name, who, end) in ENDS {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut app = app(dir.path(), NOBODY);
        drop(change(&mut app, who, "01.07.2024", "80"));
        let running = Some("Looking for vacation with the old hours");
        assert_eq!(app.pensum_follow_up(who).unwrap().running, running);
        let number = app.follow_up_gen;
        end(&mut app, other.path());
        let found = Ok(vec![stale(1, d(2024, 8, 5), 8.2, 6.56)]);
        let answer = PensumMsg::BookingsRead(who, number, found);
        drop(app.update(Message::Pensum(answer)));
        assert!(lines(&app, who).is_empty(), "{name}");
    }
}

#[tokio::test]
async fn what_ends_a_correction_leaves_nothing_to_press() {
    for (name, who, end) in ENDS.into_iter().filter(|(_, who, _)| *who == OWN) {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (url, log, _) = harvest(&[held(1, "2024-08-05", 8.2)], None);
        let mut app = app(dir.path(), &url);
        changed(&mut app, who, "01.07.2024", "80").await;
        assert_eq!(lines(&app, who).len(), 1);
        end(&mut app, other.path());
        press(&mut app).await;
        assert_eq!(sent(&log), [], "{name}");
        assert!(lines(&app, who).is_empty(), "{name}");
    }
}

#[tokio::test]
async fn a_new_year_waits_for_the_correction() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings));
    let new_year = d(2026, 1, 1);
    let noon = Time::new(12, 0, 0).unwrap();
    app.clock = Clock::Fixed(Zone::utc().instant(new_year, noon, None).unwrap());
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    finish(&mut app, correction).await;
    // One day of vacation in 2025, at its new hours.
    let person = app.person_pensum(OWN).unwrap();
    let days = person.carryover[&2026].vacation_days - person.carryover[&2025].vacation_days;
    assert!((days - 24.0).abs() < 1e-9, "{days}");
}

/// A change on the first work day decides the pensum from then on, whatever the start is.
#[test]
fn a_change_that_differs_nowhere_after_the_first_work_day_is_not_followed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY);
    app.change_history(|history| {
        let percentage = Percentage::FULL;
        let changes = &mut history.own.as_mut().unwrap().pensum.changes;
        changes.insert(d(2024, 1, 1), PensumChange { percentage });
    })
    .unwrap();
    let start = PensumMsg::EditOpen(OWN, PensumRow::Start);
    drop(app.update(Message::Pensum(start)));
    drop(app.update(Message::Pensum(PensumMsg::PercentageChanged("50".into()))));
    drop(app.update(Message::Pensum(PensumMsg::Save)));
    assert_eq!(app.pensum_follow_up(OWN), None);
}
