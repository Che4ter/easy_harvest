use super::super::carryover::tests::outdated_from;
use super::super::harvest_stub::{
    Log, NO_ANSWER, NOBODY, Request, connected, entry_json, entry_list, finish, messages,
    messages_and_exit, run, stub,
};
use super::super::{Clock, NavMsg, PensumRow, SettingsMsg, TeamMsg, WorkDayMsg};
use super::listed::{UnsureGroup, booking_lines};
use super::*;
use easy_harvest_core::pensum::{CorrectHours, Pensum, PensumChange, Percentage};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::state::pensum_history::ComputedCarryover;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::{Time, Zone};
use std::path::Path;
use std::sync::{Arc, Mutex};

mod by_hand;
mod changed_settings;
mod interrupted;
mod random;

const OWN: Person = Person::Own;
const SAM: Person = Person::Member(9);
const VACATION: i64 = 99;
/// The common button.
const CORRECT: PensumMsg = PensumMsg::CorrectBookings(Group::Sure);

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

fn held_json(entry: &Held) -> String {
    let Held { id, hours, .. } = *entry;
    let json = entry_json(id, entry.date, hours, entry.task, entry.running);
    json.replace(
        r#""is_locked":false"#,
        &format!(r#""is_locked":{}"#, entry.locked),
    )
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
        if request.path.contains("is_running=true") {
            let running = entries.iter().filter(|e| e.running);
            return entry_list(&running.map(held_json).collect::<Vec<_>>());
        }
        if request.method == "GET" {
            let range = between(request, "from=")..=between(request, "to=");
            let found = entries.iter().filter(|e| range.contains(&e.date));
            return entry_list(&found.map(held_json).collect::<Vec<_>>());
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
        (200, held_json(entry))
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
    run(app, Message::Pensum(CORRECT)).await;
}

/// Presses the button of the unsure group at `index`.
async fn press_group(app: &mut EasyHarvest, index: usize) {
    let listed = app.pensum_follow_up(OWN).unwrap();
    let (_, group) = listed.unsure[index].correct.clone().unwrap();
    run(app, Message::Pensum(PensumMsg::CorrectBookings(group))).await;
}

/// The reasons, bookings and buttons of the unsure groups.
fn unsure(app: &EasyHarvest, who: Person) -> Vec<(String, Vec<String>, Option<String>)> {
    let groups = app
        .pensum_follow_up(who)
        .map_or_default(|listed| listed.unsure);
    let shown = |group: UnsureGroup| {
        let button = group.correct.map(|(label, _)| label);
        (group.reason, group.bookings, button)
    };
    groups.into_iter().map(shown).collect()
}

/// Opens the change on `day`, enters `percent` and saves, with everything that follows.
async fn edited(app: &mut EasyHarvest, who: Person, day: Date, percent: &str) {
    for msg in [
        PensumMsg::EditOpen(who, PensumRow::From(day)),
        PensumMsg::PercentageChanged(percent.into()),
        PensumMsg::Save,
    ] {
        run(app, Message::Pensum(msg)).await;
    }
    assert!(app.pensum_form(who).is_none(), "saved");
}

async fn weekly_hours(app: &mut EasyHarvest, hours: &str) {
    app.fill_profile_form();
    app.settings_form.weekly_hours_input = hours.into();
    run(app, Message::Settings(SettingsMsg::SaveProfile)).await;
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

fn first_wrong_year(app: &EasyHarvest) -> Option<i32> {
    outdated_from(app, OWN)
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
    "31.07.2024 to 05.08.2024: 8.20 h per day, now 6.56 h",
    "07.08.2024: 4.10 h, now 3.28 h",
    "10.09.2024: 8.20 h, now 6.56 h (locked in Harvest)",
    "24.12.2024: 4.10 h, now 3.28 h",
    "03.03.2025: 8.20 h, now 6.56 h",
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
        task_id: VACATION,
        date,
        booked,
        correct: CorrectHours::Sure {
            was_full_day: true,
            hours: correct,
        },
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
            "06.03.2025 to 10.03.2025: 8.20 h per day, now 6.56 h",
            "12.03.2025: 8.20 h, now 6.56 h",
        ]
    );
    let other = [on(6, 8.2, 6.56), on(7, 4.1, 3.28), on(10, 8.2, 6.56)];
    assert_eq!(text(&other).len(), 3);
    // Two halves on each day are two runs, not one with half the hours.
    let halves = [6, 6, 7, 7].map(|day| on(day, 4.1, 3.28));
    let run = "06.03.2025 to 07.03.2025: 4.10 h per day, now 3.28 h";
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
                    stale: false,
                    calculated_with: None,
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
    assert_eq!(lines(&app, OWN), ["05.08.2024: 8.20 h, now 6.56 h"]);
    edited(&mut app, OWN, d(2024, 7, 1), "50").await;
    let half = [
        "05.08.2024: 8.20 h, now 4.10 h",
        "06.08.2024: 6.56 h, now 4.10 h",
    ];
    assert_eq!(lines(&app, OWN), half);

    changed(&mut app, OWN, "01.08.2024", "80").await;
    assert_eq!(lines(&app, OWN), ["05.08.2024: 8.20 h, now 6.56 h"]);
    let delete = Message::Pensum(PensumMsg::Delete(OWN, d(2024, 8, 1)));
    run(&mut app, delete.clone()).await;
    assert_eq!(lines(&app, OWN), half);
    let searches = app.follow_up_gen;
    run(&mut app, delete).await;
    assert_eq!(lines(&app, OWN), half, "a second click changes nothing");
    assert_eq!(app.follow_up_gen, searches, "and reads nothing");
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
            "Carryover 2023 \u{2192} 2024: 2.00d (13.1h) vacation, +5.5h overtime".into(),
            "Carryover 2024 \u{2192} 2025: 2.50d (16.4h) vacation, -3.0h overtime".into(),
        ],
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));
    assert_eq!(app.overtime_adjustments.adjustments_total(2024), -12.5);
    assert!(app.settings.carryover[&2025].is_user_defined);

    changed(&mut app, SAM, "01.07.2024", "80").await;
    let sam = app.pensum_follow_up(SAM).unwrap();
    let past = "Adjustment of 31.12.2024: +4.00h (Pensum). The app cannot change it.";
    assert_eq!(sam.by_hand, [past]);
    assert_eq!(sent(&log), []);
}

/// 100 % until June 2024 and 80 % since, but the app knows only the 80 %. The form gives the
/// order; the other way round the bookings since July would be offered for correction.
#[tokio::test]
async fn a_change_of_the_past_is_added_before_since_start_is_edited() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [held(1, "2024-03-04", 8.2), held(2, "2024-08-05", 6.56)];
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    app.settings.work_percentage = 0.8;
    app.change_history(|_| {}).unwrap();
    for msg in [
        PensumMsg::AddOpen(OWN),
        PensumMsg::DateChanged("01.07.2024".into()),
        PensumMsg::PercentageChanged("80".into()),
    ] {
        run(&mut app, Message::Pensum(msg)).await;
    }
    let text = app.pensum_effect().unwrap().text;
    assert!(text.ends_with("then edit \"since start\"."), "{text}");
    run(&mut app, Message::Pensum(PensumMsg::Save)).await;
    assert!(app.pensum_form(OWN).is_none(), "saved");
    assert_eq!(app.pensum_follow_up(OWN), None);

    for msg in [
        PensumMsg::EditOpen(OWN, PensumRow::Start),
        PensumMsg::PercentageChanged("100".into()),
        PensumMsg::Save,
    ] {
        run(&mut app, Message::Pensum(msg)).await;
    }
    for (day, hours) in [
        (d(2024, 1, 3), 8.2),
        (d(2024, 6, 28), 8.2),
        (d(2024, 7, 1), 6.56),
        (d(2025, 1, 15), 6.56),
    ] {
        app.current_date = day;
        app.recompute_expected_hours();
        let target = app.cached_expected_hours;
        assert!((target - hours).abs() < 1e-9, "{day:?}: {target}");
    }
    assert_eq!(app.pensum_follow_up(OWN), None, "every booking is right");
    press(&mut app).await;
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
        "04.03.2025: 4.10 h, now 3.28 h",
        "05.03.2025: 8.20 h, now 6.56 h (locked in Harvest)",
        "07.04.2025: 8.20 h, now 6.56 h",
        "05.05.2025: 8.20 h, now 6.56 h",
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
        bookings: vec!["06.08.2024 to 07.08.2024: 8.20 h per day, now 6.56 h".into()],
        problems: vec!["The correction stopped at 06.08.2024: API error (422)".into()],
        correct: Some("Correct 2 bookings in Harvest".into()),
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));
    assert_eq!(app.error_banner, None);
    // The first one is in a past year.
    assert_eq!(app.carryover_jobs.last_number, jobs + 1);
    assert_eq!(first_wrong_year(&app), None, "calculated again");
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
    let first = app.update(Message::Pensum(CORRECT));
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert_eq!(listed.running, Some("The bookings are being corrected"));
    assert_eq!(listed.correct, None);
    assert_eq!(listed.bookings, ["03.03.2025: 8.20 h, now 6.56 h"]);
    for msg in [
        CORRECT,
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
        bookings: vec!["03.03.2025: 8.20 h, now 6.56 h".into()],
        hint: Some("The app corrects only your own bookings."),
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(SAM), Some(expected));
    assert!(ranges(&log, 9).contains(&("2024-07-01".into(), "2024-12-31".into())));
    press(&mut app).await;
    let step = CorrectionStep::Read(Ok(true));
    let answer = PensumMsg::CorrectionStep(app.follow_up_gen, step);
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

// ── Bookings that may be right already ───────────────────────────────────────

const HALF_DAY: &str =
    "4.10 h: half a day before, a full day now. Correct it only if it was meant as half a day.";

#[tokio::test]
async fn bookings_that_may_be_right_have_their_own_group_and_button() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [
        held(1, "2025-03-03", 8.2),
        held(2, "2025-03-04", 4.1),
        held(3, "2025-03-05", 4.1),
        Held {
            locked: true,
            ..held(4, "2025-03-10", 4.1)
        },
    ];
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    let group = |correct| {
        let reason = "4.10 h: half a day before, a full day now. \
                      Correct them only if they were meant as half days.";
        vec![UnsureGroup {
            reason: reason.into(),
            bookings: vec![
                "04.03.2025 to 05.03.2025".into(),
                "10.03.2025 (locked in Harvest)".into(),
            ],
            correct,
        }]
    };
    let key = Group::MaybeRight {
        was_full_day: false,
        booked: "4.10 h".into(),
        correct: "2.05 h".into(),
    };
    let button = Some(("Correct 2 bookings to 2.05 h".to_owned(), key));
    let expected = ListedFollowUp {
        bookings: vec!["03.03.2025: 8.20 h, now 4.10 h".into()],
        unsure: group(button.clone()),
        correct: Some("Correct 1 booking in Harvest".into()),
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));

    // The common button, also pressed twice, leaves them alone and disappears.
    press(&mut app).await;
    press(&mut app).await;
    assert_eq!(sent(&log), [patch(1, 4.1)]);
    let expected = ListedFollowUp {
        unsure: group(button),
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));

    press_group(&mut app, 0).await;
    assert_eq!(sent(&log)[1..], [patch(2, 2.05), patch(3, 2.05)]);
    let locked = (
        HALF_DAY.to_owned(),
        vec!["10.03.2025 (locked in Harvest)".to_owned()],
        None,
    );
    assert_eq!(unsure(&app, OWN), [locked]);
}

#[tokio::test]
async fn the_reason_names_the_part_of_the_day_before_and_now() {
    let full_day =
        "4.10 h: a full day before, half a day now. Correct it only if it was meant as a full day.";
    for (start, percent, reason, button, hours) in [
        (1.0, "50", HALF_DAY, "Correct to 2.05 h", 2.05),
        (0.5, "100", full_day, "Correct to 8.20 h", 8.2),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log, _) = harvest(&[held(1, "2025-03-04", 4.1)], None);
        let mut app = app(dir.path(), &url);
        app.settings.work_percentage = start;
        changed(&mut app, OWN, "01.02.2025", percent).await;
        let one = (
            reason.to_owned(),
            vec!["04.03.2025".to_owned()],
            Some(button.to_owned()),
        );
        assert_eq!(unsure(&app, OWN), [one]);
        let listed = app.pensum_follow_up(OWN).unwrap();
        assert_eq!((listed.bookings, listed.correct), (vec![], None));
        press(&mut app).await;
        assert_eq!(sent(&log), [], "not with the common button");
        press_group(&mut app, 0).await;
        assert_eq!(sent(&log), [patch(1, hours)]);
        assert_eq!(app.pensum_follow_up(OWN), None);
    }
}

#[tokio::test]
async fn a_group_corrects_only_its_own_bookings_as_they_were_listed() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [
        held(1, "2024-08-05", 4.1),
        held(2, "2024-08-06", 4.1),
        held(3, "2024-08-07", 4.1),
        held(4, "2025-03-03", 8.2),
        held(5, "2025-03-04", 4.1),
        held(6, "2025-03-05", 4.1),
    ];
    let (url, log, entries) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    // Half the pensum from July on, then the whole one again from February on.
    changed(&mut app, OWN, "01.07.2024", "50").await;
    changed(&mut app, OWN, "01.02.2025", "100").await;
    let groups = unsure(&app, OWN);
    let buttons: Vec<_> = groups.iter().map(|(_, _, button)| button.clone()).collect();
    let expected = [
        "Correct 3 bookings to 2.05 h",
        "Correct 2 bookings to 8.20 h",
    ];
    assert_eq!(buttons, expected.map(|label| Some(label.to_owned())));
    assert_eq!(lines(&app, OWN), Vec::<String>::new());

    {
        let mut entries = entries.lock().unwrap();
        entries[1].locked = true;
        entries[2].hours = 2.05;
        entries[5].hours = 3.0;
    };
    press_group(&mut app, 1).await;
    assert_eq!(sent(&log), [patch(5, 8.2)]);
    // Only 2025 was corrected.
    assert_eq!(first_wrong_year(&app), None);
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert_eq!(listed.unsure.len(), 1);
    let left = ["05.08.2024", "06.08.2024 (locked in Harvest)"];
    assert_eq!(listed.unsure[0].bookings, left);

    let (_, group) = listed.unsure[0].correct.clone().unwrap();
    let correct = Message::Pensum(PensumMsg::CorrectBookings(group));
    let correction = app.update(correct.clone());
    assert_eq!(
        first_wrong_year(&app),
        Some(2024),
        "before anything is sent"
    );
    let running = app.pensum_follow_up(OWN).unwrap();
    assert!(running.running.is_some());
    assert_eq!(running.unsure[0].bookings, left);
    assert_eq!(running.unsure[0].correct, None);
    assert_eq!(app.update(correct).units(), 0, "a second press");
    finish(&mut app, correction).await;
    assert_eq!(sent(&log)[1..], [patch(1, 2.05)]);
    assert_eq!(first_wrong_year(&app), None);
}

#[tokio::test]
async fn a_group_stops_at_the_first_error_and_says_why() {
    let bookings = [
        held(1, "2025-03-03", 8.2),
        held(2, "2025-03-04", 4.1),
        held(3, "2025-03-05", 4.1),
    ];
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&bookings, Some((2, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press_group(&mut app, 0).await;
    assert_eq!(sent(&log), [patch(2, 2.05)]);
    let listed = app.pensum_follow_up(OWN).unwrap();
    let stopped = "The correction stopped at 04.03.2025: API error (422)";
    assert_eq!(listed.problems, [stopped]);
    assert_eq!(listed.unsure[0].bookings, ["04.03.2025 to 05.03.2025"]);
    assert_eq!(listed.bookings.len(), 1);
}

/// The answer is missing, but the change was made: what the other button is for says nothing.
#[tokio::test]
async fn an_error_is_not_shown_when_everything_pressed_was_corrected() {
    let bookings = [held(1, "2025-03-03", 8.2), held(2, "2025-03-04", 4.1)];
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&bookings, Some((1, Fault::Unanswered)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press(&mut app).await;
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert_eq!((listed.bookings, listed.problems), (vec![], vec![]));
    assert_eq!(listed.unsure.len(), 1);
}

#[tokio::test]
async fn a_booking_with_two_possible_results_is_left_to_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [held(1, "2025-03-04", 4.1), held(2, "2025-03-05", 4.1)];
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    edited(&mut app, OWN, d(2025, 2, 1), "60").await;
    let reason = "4.10 h: a full day or half a day before, so 4.92 h or 2.46 h now. \
                  Correct them in Harvest.";
    let expected = ListedFollowUp {
        unsure: vec![UnsureGroup {
            reason: reason.into(),
            bookings: vec!["04.03.2025 to 05.03.2025".into()],
            correct: None,
        }],
        ..ListedFollowUp::default()
    };
    assert_eq!(app.pensum_follow_up(OWN), Some(expected));
    let group = Group::FullOrHalf {
        booked: "4.10 h".into(),
        full_day: "4.92 h".into(),
        half_day: "2.46 h".into(),
    };
    for group in [Group::Sure, group] {
        run(&mut app, Message::Pensum(PensumMsg::CorrectBookings(group))).await;
    }
    assert_eq!(sent(&log), []);
}

#[tokio::test]
async fn a_group_has_no_button_for_a_member_or_in_the_read_only_view() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2025-03-04", 4.1)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, SAM, "01.02.2025", "50").await;
    let sams = app.pensum_follow_up(SAM).unwrap();
    assert_eq!(sams.unsure[0].bookings, ["04.03.2025"]);
    assert_eq!(sams.unsure[0].correct, None);
    let hint = Some("The app corrects only your own bookings.");
    assert_eq!(sams.hint, hint);
    let group = Group::MaybeRight {
        was_full_day: false,
        booked: "4.10 h".into(),
        correct: "2.05 h".into(),
    };
    let correct = Message::Pensum(PensumMsg::CorrectBookings(group));
    run(&mut app, correct.clone()).await;
    assert_eq!(sent(&log), [], "nothing for a member");

    changed(&mut app, OWN, "01.02.2025", "50").await;
    app.impersonating = Some(9);
    let own = app.pensum_follow_up(OWN).unwrap();
    assert_eq!(own.unsure[0].correct, None);
    assert_eq!(own.hint, Some("Exit the read-only view to correct them."));
    run(&mut app, correct).await;
    assert_eq!(sent(&log), []);
}

// ── Several changes ──────────────────────────────────────────────────────────

#[tokio::test]
async fn a_second_change_keeps_what_the_first_one_found() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [held(1, "2025-03-03", 8.2), held(2, "2025-03-10", 6.56)];
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 8.20 h, now 6.56 h"]);
    edited(&mut app, OWN, d(2025, 2, 1), "60").await;
    let both = [
        "03.03.2025: 8.20 h, now 4.92 h",
        "10.03.2025: 6.56 h, now 4.92 h",
    ];
    assert_eq!(lines(&app, OWN), both);
    press(&mut app).await;
    assert_eq!(sent(&log), [patch(1, 4.92), patch(2, 4.92)]);
    assert_eq!(app.pensum_follow_up(OWN), None);
}

#[tokio::test]
async fn back_at_the_first_pensum_only_what_was_booked_meanwhile_is_listed() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, entries) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    assert_eq!(lines(&app, OWN).len(), 1);
    let meanwhile = held(2, "2025-03-10", 6.56);
    entries.lock().unwrap().push(meanwhile);
    let delete = PensumMsg::Delete(OWN, d(2025, 2, 1));
    run(&mut app, Message::Pensum(delete)).await;
    assert_eq!(lines(&app, OWN), ["10.03.2025: 6.56 h, now 8.20 h"]);
}

#[tokio::test]
async fn the_search_begins_at_the_earliest_day_of_all_changes() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [held(1, "2024-08-05", 8.2), held(2, "2025-03-03", 6.56)];
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    app.overtime_adjustments
        .adjustments_for_mut(2024)
        .push(OvertimeAdjustment {
            id: 1,
            date: "2024-12-31".into(),
            hours: 4.0,
            reason: "Pensum".into(),
        });
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let first = ranges(&log, 1);
    assert!(first.contains(&("2024-07-01".into(), "2024-12-31".into())));
    changed(&mut app, OWN, "01.02.2025", "60").await;
    let reads = ranges(&log, 1);
    assert_eq!(reads[first.len()..], first, "the same days again");
    let listed = app.pensum_follow_up(OWN).unwrap();
    let expected = [
        "05.08.2024: 8.20 h, now 6.56 h",
        "03.03.2025: 6.56 h, now 4.92 h",
    ];
    assert_eq!(listed.bookings, expected);
    assert_eq!(listed.by_hand.len(), 1, "of the first change");
}

/// At half the pensum a full day is as long as half a day before; after the list is finished
/// or closed that no longer matters.
#[tokio::test]
async fn a_finished_or_closed_list_forgets_the_earlier_hours() {
    for (name, booked, end) in [
        ("corrected", 8.2, Some(CORRECT)),
        ("closed", 8.2, Some(PensumMsg::CloseFollowUp(OWN))),
        ("nothing found", 4.92, None),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _, entries) = harvest(&[held(1, "2025-03-03", booked)], None);
        let mut app = app(dir.path(), &url);
        // Named on its own although nothing is left to correct.
        app.overtime_adjustments
            .adjustments_for_mut(2025)
            .push(OvertimeAdjustment {
                id: 1,
                date: "2025-01-10".into(),
                hours: 4.0,
                reason: "Pensum".into(),
            });
        changed(&mut app, OWN, "01.02.2025", "50").await;
        if let Some(end) = end {
            run(&mut app, Message::Pensum(end)).await;
        }
        assert!(lines(&app, OWN).is_empty(), "{name}");
        entries.lock().unwrap()[0].hours = 4.1;
        edited(&mut app, OWN, d(2025, 2, 1), "60").await;
        let sure = ["03.03.2025: 4.10 h, now 4.92 h"];
        assert_eq!(lines(&app, OWN), sure, "{name}");
        assert_eq!(unsure(&app, OWN), [], "{name}");
    }
}

/// The first one was corrected to a full day of the second pensum, whatever its hours were in
/// the first.
#[tokio::test]
async fn what_an_unfinished_correction_sent_is_known_after_the_next_change() {
    let dir = tempfile::tempdir().unwrap();
    let two = [held(1, "2025-03-03", 8.2), held(2, "2025-03-10", 8.2)];
    let (url, log, _) = harvest(&two, Some((2, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press(&mut app).await;
    assert_eq!(lines(&app, OWN), ["10.03.2025: 8.20 h, now 4.10 h"]);
    edited(&mut app, OWN, d(2025, 2, 1), "60").await;
    let expected = [
        "03.03.2025: 4.10 h, now 4.92 h",
        "10.03.2025: 8.20 h, now 4.92 h",
    ];
    assert_eq!(lines(&app, OWN), expected);
    assert_eq!(unsure(&app, OWN), []);
    press(&mut app).await;
    assert_eq!(sent(&log)[2..], [patch(1, 4.92), patch(2, 4.92)]);
    assert_eq!(lines(&app, OWN), expected[1..], "corrected only once");
}

/// A full day at half the pensum is half a day of the second one, which is not the oldest.
#[tokio::test]
async fn a_corrected_booking_has_nothing_to_do_with_any_earlier_hours() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [held(1, "2025-03-03", 6.56), held(2, "2025-03-10", 8.2)];
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    app.settings.work_percentage = 0.8;
    changed(&mut app, OWN, "01.02.2025", "100").await;
    assert_eq!(lines(&app, OWN).len(), 1);
    edited(&mut app, OWN, d(2025, 2, 1), "50").await;
    press(&mut app).await;
    assert_eq!(sent(&log), [patch(1, 4.1), patch(2, 4.1)]);
    assert_eq!(app.pensum_follow_up(OWN), None);
}

/// The second day was booked with the hours the other computer changed.
#[tokio::test]
async fn an_unfinished_list_comes_back_after_a_change_of_another_computer() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let bookings = [held(1, "2025-03-03", 8.2), held(2, "2025-06-10", 6.56)];
    let (url, _, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    drop(change(&mut app, OWN, "01.02.2025", "80"));
    let number = app.follow_up_gen;
    end_named("a change of another computer")(&mut app, other.path());
    // An answer that was on its way must not finish the list.
    let answer = PensumMsg::BookingsRead(OWN, number, Ok(vec![]));
    run(&mut app, Message::Pensum(answer)).await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    edited(&mut app, OWN, d(2025, 2, 1), "60").await;
    let expected = [
        "03.03.2025: 8.20 h, now 4.92 h",
        "10.06.2025: 6.56 h, now 4.10 h",
    ];
    assert_eq!(lines(&app, OWN), expected);
}

/// The hours to send are wrong then.
#[tokio::test]
async fn a_correction_stops_at_a_change_of_another_computer_and_keeps_the_earlier_hours() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let bookings = [held(1, "2025-03-03", 8.2), held(2, "2025-06-10", 6.56)];
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    let correction = app.update(Message::Pensum(CORRECT));
    end_named("a change of another computer")(&mut app, other.path());
    finish(&mut app, correction).await;
    assert_eq!(sent(&log), []);
    assert!(!app.is_correcting_bookings());
    assert_eq!(app.pensum_follow_up(OWN), None);
    edited(&mut app, OWN, d(2025, 2, 1), "60").await;
    let expected = [
        "03.03.2025: 8.20 h, now 4.92 h",
        "10.06.2025: 6.56 h, now 4.10 h",
    ];
    assert_eq!(lines(&app, OWN), expected);
}

#[tokio::test]
async fn an_unreadable_list_keeps_the_earlier_hours() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    let client = app.client.take();
    changed(&mut app, OWN, "01.02.2025", "80").await;
    assert!(app.pensum_follow_up(OWN).unwrap().can_try_again);
    app.client = client;
    edited(&mut app, OWN, d(2025, 2, 1), "60").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 8.20 h, now 4.92 h"]);
}

/// The list shows the locked booking still, so it is not finished.
#[tokio::test]
async fn a_locked_booking_is_listed_after_the_next_change_too() {
    let dir = tempfile::tempdir().unwrap();
    let locked = Held {
        locked: true,
        ..held(1, "2025-03-03", 8.2)
    };
    let (url, _, _) = harvest(&[locked], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    edited(&mut app, OWN, d(2025, 2, 1), "60").await;
    let expected = ["03.03.2025: 8.20 h, now 4.92 h (locked in Harvest)"];
    assert_eq!(lines(&app, OWN), expected);
}

#[tokio::test]
async fn log_out_another_folder_and_removing_the_member_forget_the_earlier_hours() {
    for (name, who, end) in ENDS
        .into_iter()
        .filter(|(name, ..)| ["log out", "another folder", "removing the member"].contains(name))
    {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let mut app = app(dir.path(), NOBODY);
        drop(change(&mut app, who, "01.02.2025", "80"));
        assert!(app.pensum.follow_ups.contains_key(&who));
        end(&mut app, other.path());
        assert!(!app.pensum.follow_ups.contains_key(&who), "{name}");
    }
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

    let correction = app.update(Message::Pensum(CORRECT));
    assert_eq!(
        first_wrong_year(&app),
        Some(2024),
        "before anything is sent"
    );
    assert_eq!(sent(&log), []);
    // A new job would count the old hours and store them.
    assert_eq!(app.start_carryover_job(OWN).units(), 0);
    assert_eq!(first_wrong_year(&app), Some(2024));
    let (stored, _) = easy_harvest_store::pensum_history::load(dir.path());
    let stored = &stored.own.as_ref().unwrap().carryover[&2025];
    assert!(stored.stale, "also after a restart");

    finish(&mut app, correction).await;
    assert_eq!(first_wrong_year(&app), None);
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
    let correction = app.update(Message::Pensum(CORRECT));
    assert_eq!(carryover.len(), 1);
    for message in carryover {
        drop(app.update(message));
    }
    let is_known = |app: &EasyHarvest| {
        let person = app.person_pensum(OWN).unwrap();
        person.carryover.contains_key(&2025)
    };
    assert!(!is_known(&app));
    finish(&mut app, correction).await;
    assert!(is_known(&app));
    assert_eq!(first_wrong_year(&app), None);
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
async fn a_correction_in_this_year_outdates_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    let correction = app.update(Message::Pensum(CORRECT));
    assert_eq!(first_wrong_year(&app), None);
    finish(&mut app, correction).await;
    assert_eq!(app.pensum_follow_up(OWN), None);
}

#[tokio::test]
async fn a_correction_ended_by_another_save_leaves_its_years_to_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2024-08-05", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let correction = app.update(Message::Pensum(CORRECT));
    let later = change(&mut app, OWN, "01.03.2025", "60");
    assert!(messages(correction).await.is_empty(), "stopped");
    assert_eq!(sent(&log), []);
    assert_eq!(first_wrong_year(&app), Some(2024));
    assert!(app.is_carryover_updating(OWN));
    finish(&mut app, later).await;
    assert_eq!(first_wrong_year(&app), None);
}

#[tokio::test]
async fn the_pages_with_bookings_are_loaded_again() {
    for (page, reads) in [
        (Page::Settings, 0),
        (Page::Vacation, 1),
        (Page::Stats, 1),
        // Its entries, and a timer that still runs since an earlier day.
        (Page::Day, 2),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log, _) = harvest(&[held(1, "2025-01-15", 8.2)], None);
        let mut app = app(dir.path(), &url);
        changed(&mut app, OWN, "01.01.2025", "80").await;
        app.vacation.stale = false;
        let correction = app.update(Message::Pensum(CORRECT));
        let before = app.vacation_gen + app.stats_gen + app.account_requests.reads.sent();
        app.page = page.clone();
        finish(&mut app, correction).await;
        let after = app.vacation_gen + app.stats_gen + app.account_requests.reads.sent();
        assert_eq!(after - before, reads, "{page:?}");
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
        problems: vec!["The booked vacation could not be read: Harvest reports a problem on its side: error 503.".into()],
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
    assert_eq!(lines(&app, OWN), ["05.08.2024: 8.20 h, now 6.56 h"]);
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
        change_on_another_computer(app, |own| {
            own["changes"]["2025-06-01"] = serde_json::json!({ "percentage": 0.5 });
        });
        app.follow_other_computers();
    }),
    ("removing the member", SAM, |app, _| {
        drop(app.update(Message::Team(TeamMsg::RemoveMember(9))));
    }),
];

/// What another computer writes into the history file for the user.
fn change_on_another_computer(app: &EasyHarvest, change: impl FnOnce(&mut serde_json::Value)) {
    let file = app.settings.data_dir.join("pensum_history.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let mut history: serde_json::Value = serde_json::from_str(&text).unwrap();
    change(&mut history["own"]);
    std::fs::write(file, history.to_string()).unwrap();
}

fn end_named(name: &str) -> fn(&mut EasyHarvest, &Path) {
    let (_, _, end) = ENDS.into_iter().find(|(end, ..)| *end == name).unwrap();
    end
}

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
    let correction = app.update(Message::Pensum(CORRECT));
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
