//! Corrections that something ends early, and entries that change while one runs.

use super::*;
use crate::app::pensum::entry_mut;
use easy_harvest_core::state::pensum_history::TypedVacation;

/// Runs `task` and what follows from it until Harvest got `count` changes. The answer to the last
/// one is still on its way and gets lost.
pub(super) async fn until_sent(
    app: &mut EasyHarvest,
    task: Task<Message>,
    log: &Log,
    count: usize,
) {
    let mut waiting = messages(task).await;
    while log.count("PATCH") < count {
        let message = waiting.pop().expect("the correction goes on");
        waiting.extend(messages(app.update(message)).await);
    }
}

fn full_days() -> [Held; 2] {
    [held(1, "2025-03-03", 8.2), held(2, "2025-03-10", 8.2)]
}

#[tokio::test]
async fn a_save_during_a_correction_does_not_offer_the_corrected_booking_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&full_days(), None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    let correction = app.update(Message::Pensum(CORRECT));
    until_sent(&mut app, correction, &log, 1).await;
    changed(&mut app, OWN, "01.09.2025", "80").await;
    assert_eq!(sent(&log), [patch(1, 4.1)]);
    assert_eq!(lines(&app, OWN), ["10.03.2025: 8.20 h, now 4.10 h"]);
    assert_eq!(unsure(&app, OWN), []);
    press(&mut app).await;
    assert_eq!(sent(&log)[1..], [patch(2, 4.1)]);
    assert_eq!(app.pensum_follow_up(OWN), None);
}

#[tokio::test]
async fn other_weekly_hours_during_a_correction_end_the_list_but_not_what_was_sent() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&full_days(), None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    let correction = app.update(Message::Pensum(CORRECT));
    until_sent(&mut app, correction, &log, 1).await;
    weekly_hours(&mut app, "40").await;
    changed(&mut app, OWN, "01.09.2025", "80").await;
    assert_eq!(
        app.pensum_follow_up(OWN),
        None,
        "nothing is left of the list"
    );
    weekly_hours(&mut app, "41").await;
    // 4.1 h is half a day again, but the app made it out of a full one.
    edited(&mut app, OWN, d(2025, 2, 1), "100").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 4.10 h, now 8.20 h"]);
    assert_eq!(unsure(&app, OWN), []);
    assert_eq!(sent(&log), [patch(1, 4.1)]);
}

#[tokio::test]
async fn a_corrected_full_day_stays_one_when_the_pensum_goes_back_and_forth() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&full_days(), Some((2, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press(&mut app).await;
    assert_eq!(lines(&app, OWN), ["10.03.2025: 8.20 h, now 4.10 h"]);
    edited(&mut app, OWN, d(2025, 2, 1), "100").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 4.10 h, now 8.20 h"]);
    assert_eq!(unsure(&app, OWN), []);
    edited(&mut app, OWN, d(2025, 2, 1), "50").await;
    assert_eq!(lines(&app, OWN), ["10.03.2025: 8.20 h, now 4.10 h"]);
    assert_eq!(unsure(&app, OWN), []);
    assert_eq!(sent(&log), [patch(1, 4.1), patch(2, 4.1)]);
}

/// Of two half days the first was sent when the save came: only that one is decided.
#[tokio::test]
async fn a_booking_of_an_unsure_group_is_decided_once_it_was_sent() {
    let dir = tempfile::tempdir().unwrap();
    let two = [held(1, "2025-03-03", 4.1), held(2, "2025-03-10", 4.1)];
    let (url, log, _) = harvest(&two, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    let listed = app.pensum_follow_up(OWN).unwrap();
    let (_, group) = listed.unsure[0].correct.clone().unwrap();
    let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings(group)));
    until_sent(&mut app, correction, &log, 1).await;
    changed(&mut app, OWN, "01.09.2025", "80").await;
    assert_eq!(sent(&log), [patch(1, 2.05)]);
    assert_eq!(lines(&app, OWN), Vec::<String>::new());
    let left = unsure(&app, OWN);
    assert_eq!(left.len(), 1);
    assert_eq!(left[0].1, ["10.03.2025"]);
    // 2.05 h is a full day at 25 %, and was half a day.
    edited(&mut app, OWN, d(2025, 2, 1), "25").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 2.05 h, now 1.02 h"]);
}

/// 4.1 h is a full day at 50 % and half a day at 100 %. The correction never came to the second.
#[tokio::test]
async fn every_pressed_booking_is_known_also_those_not_reached() {
    let dir = tempfile::tempdir().unwrap();
    let two = [held(1, "2025-03-03", 4.1), held(2, "2025-03-10", 4.1)];
    let (url, log, _) = harvest(&two, Some((1, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    app.settings.work_percentage = 0.5;
    changed(&mut app, OWN, "01.02.2025", "80").await;
    press(&mut app).await;
    assert_eq!(sent(&log), [patch(1, 6.56)]);
    edited(&mut app, OWN, d(2025, 2, 1), "100").await;
    let full_days = [
        "03.03.2025: 4.10 h, now 8.20 h",
        "10.03.2025: 4.10 h, now 8.20 h",
    ];
    assert_eq!(lines(&app, OWN), full_days);
    assert_eq!(unsure(&app, OWN), []);
}

/// Harvest may have changed it, and here it did.
#[tokio::test]
async fn a_change_without_an_answer_decides_a_booking_of_an_unsure_group() {
    let dir = tempfile::tempdir().unwrap();
    let one = [held(1, "2025-03-03", 4.1)];
    let (url, _, _) = harvest(&one, Some((1, Fault::Unanswered)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press_group(&mut app, 0).await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    // Half a day at 50 % is as long as a full one at 25 %.
    edited(&mut app, OWN, d(2025, 2, 1), "25").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 2.05 h, now 1.02 h"]);
    assert_eq!(unsure(&app, OWN), []);
}

/// The reviewer's sequence: a full day booked at half the pensum while a locked one keeps the
/// list open, then other weekly hours.
#[tokio::test]
async fn full_days_are_not_halved_after_other_weekly_hours() {
    let dir = tempfile::tempdir().unwrap();
    let locked = Held {
        locked: true,
        ..held(1, "2025-03-03", 8.2)
    };
    let (url, log, entries) = harvest(&[locked], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    entries.lock().unwrap().push(held(2, "2025-03-10", 4.1));
    weekly_hours(&mut app, "40").await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    changed(&mut app, OWN, "01.09.2025", "80").await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    press(&mut app).await;
    assert_eq!(sent(&log), []);
}

/// What someone does to the second entry in Harvest while the first is corrected.
type Edit = (&'static str, fn(&mut Vec<Held>));

#[tokio::test]
async fn an_entry_changed_during_the_correction_is_left_alone() {
    let edits: [Edit; 6] = [
        ("hours", |entries| entries[1].hours = 3.0),
        ("task", |entries| entries[1].task = 98),
        ("date", |entries| entries[1].date = "2025-03-11"),
        ("lock", |entries| entries[1].locked = true),
        ("timer", |entries| entries[1].running = true),
        ("deleted", |entries| entries.retain(|e| e.id != 2)),
    ];
    for (name, edit) in edits {
        let dir = tempfile::tempdir().unwrap();
        let [first, second] = full_days();
        let bookings = [first, second, held(3, "2025-03-17", 8.2)];
        let (url, log, entries) = harvest(&bookings, None);
        let mut app = app(dir.path(), &url);
        app.settings.holiday_task_ids = vec![VACATION, 98];
        changed(&mut app, OWN, "01.02.2025", "80").await;
        let correction = app.update(Message::Pensum(CORRECT));
        let mut waiting = messages(correction).await;
        let mut is_edited = false;
        while let Some(message) = waiting.pop() {
            waiting.extend(messages(app.update(message)).await);
            if log.count("PATCH") == 1 && !is_edited {
                is_edited = true;
                edit(&mut entries.lock().unwrap());
            }
        }
        assert_eq!(sent(&log), [patch(1, 6.56), patch(3, 6.56)], "{name}");
        assert!(!app.is_correcting_bookings(), "{name}");
    }
}

/// Something ends the correction while a change is on its way: nothing more is sent or shown.
#[tokio::test]
async fn what_ends_a_running_correction_ends_its_requests() {
    for (name, _, end) in ENDS.into_iter().filter(|(_, who, _)| *who == OWN) {
        let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (url, log, _) = harvest(&full_days(), None);
        let mut app = app(dir.path(), &url);
        changed(&mut app, OWN, "01.07.2024", "80").await;
        let correction = app.update(Message::Pensum(CORRECT));
        let mut waiting = messages(correction).await;
        while log.count("PATCH") < 1 {
            let message = waiting.pop().expect("the correction goes on");
            waiting.extend(messages(app.update(message)).await);
        }
        end(&mut app, other.path());
        for message in waiting {
            run(&mut app, message).await;
        }
        assert_eq!(sent(&log), [patch(1, 6.56)], "{name}");
        assert!(!app.is_correcting_bookings(), "{name}");
        assert!(lines(&app, OWN).is_empty(), "{name}");
        let forgets = ["log out", "another folder", "an unusable history"].contains(&name);
        assert_eq!(app.pensum.booked_parts.is_empty(), forgets, "{name}");
    }
}

/// The first booking cannot be read right before its change.
#[tokio::test]
async fn an_error_before_the_first_change_stops_with_nothing_sent() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(move |request, _| {
        if between(request, "from=") == between(request, "to=") {
            return (503, String::new());
        }
        let is_year = between(request, "from=") == "2025-02-01";
        let bookings = full_days().map(|entry| held_json(&entry)).to_vec();
        entry_list(&if is_year { bookings } else { vec![] })
    });
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    let listed = lines(&app, OWN);
    press(&mut app).await;
    assert_eq!(sent(&log), []);
    let left = app.pensum_follow_up(OWN).unwrap();
    let stopped =
        "The correction stopped at 03.03.2025: Harvest reports a problem on its side: error 503.";
    assert_eq!(left.problems, [stopped]);
    assert_eq!(left.bookings, listed);
    let reads = log.all();
    let days = reads
        .iter()
        .filter(|r| between(r, "from=") == between(r, "to="));
    assert_eq!(days.count(), 1, "the second is not tried");
}

/// Half a day at 50 % is as long as a full day at 25 %.
#[tokio::test]
async fn a_corrected_booking_of_an_unsure_group_stays_what_the_user_said() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 4.1)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press_group(&mut app, 0).await;
    edited(&mut app, OWN, d(2025, 2, 1), "25").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 2.05 h, now 1.02 h"]);
}

/// Nobody knows whether a change without an answer was made, or will be.
#[tokio::test]
async fn a_change_without_an_answer_is_known_by_the_hours_before_and_after() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, entries) = harvest(&[held(1, "2025-03-03", 4.1)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    let (_, group) = app.pensum_follow_up(OWN).unwrap().unsure[0]
        .correct
        .clone()
        .unwrap();
    let correction = app.update(Message::Pensum(PensumMsg::CorrectBookings(group)));
    until_sent(&mut app, correction, &log, 1).await;
    // Harvest has not made it.
    entries.lock().unwrap()[0].hours = 4.1;
    changed(&mut app, OWN, "01.09.2025", "80").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 4.10 h, now 2.05 h"]);
    // It makes it only now.
    entries.lock().unwrap()[0].hours = 2.05;
    press(&mut app).await;
    edited(&mut app, OWN, d(2025, 2, 1), "25").await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 2.05 h, now 1.02 h"]);
}

/// The second correction ends before it reaches the edited booking.
#[tokio::test]
async fn a_booking_edited_by_hand_is_known_again_from_the_next_press_on() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, entries) = harvest(&full_days(), None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    press(&mut app).await;
    // Half a day now.
    entries.lock().unwrap()[1].hours = 2.05;
    edited(&mut app, OWN, d(2025, 2, 1), "40").await;
    let correction = app.update(Message::Pensum(CORRECT));
    until_sent(&mut app, correction, &log, 3).await;
    assert_eq!(sent(&log)[2..], [patch(1, 3.28)]);
    // As long as a full day at 25 %.
    edited(&mut app, OWN, d(2025, 2, 1), "25").await;
    let listed = [
        "03.03.2025: 3.28 h, now 2.05 h",
        "10.03.2025: 2.05 h, now 1.02 h",
    ];
    assert_eq!(lines(&app, OWN), listed);
}

/// The days left of 2023 count the corrected bookings once the correction is through.
#[tokio::test]
async fn the_next_year_starts_with_what_the_correction_left() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = ["2023-08-07", "2023-08-08", "2023-08-09"];
    let bookings = [1, 2, 3].map(|id| held(id, bookings[usize::try_from(id - 1).unwrap()], 8.2));
    let (url, _, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    app.settings.first_work_day = Some(d(2023, 1, 1));
    changed(&mut app, OWN, "01.07.2023", "80").await;
    let days = |app: &EasyHarvest| app.start_into(OWN, 2024).unwrap().vacation_days;
    assert!((days(&app) - 21.25).abs() < 1e-9, "{}", days(&app));
    press(&mut app).await;
    assert!((days(&app) - 22.0).abs() < 1e-9, "{}", days(&app));
}

/// A save read the change of another computer while a booking was corrected.
#[tokio::test]
async fn a_correction_that_is_out_of_date_reads_nothing_more() {
    let dir = tempfile::tempdir().unwrap();
    let bookings = [1, 2, 3].map(|id| {
        held(
            id,
            ["", "2024-08-05", "2024-08-06", "2024-08-07"][usize::try_from(id).unwrap()],
            8.2,
        )
    });
    let (url, log, _) = harvest(&bookings, None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.07.2024", "80").await;
    let correction = app.update(Message::Pensum(CORRECT));
    let mut waiting = messages(correction).await;
    while log.count("PATCH") < 1 {
        let message = waiting.pop().expect("the correction goes on");
        waiting.extend(messages(app.update(message)).await);
    }
    change_on_another_computer(&app, |own| {
        own["changes"]["2025-06-01"] = serde_json::json!({ "percentage": 0.5 });
    });
    app.take_over_history().unwrap();
    let before = log.all().len();
    for message in waiting {
        run(&mut app, message).await;
    }
    let single_days = |r: &Request| r.method == "GET" && between(r, "from=") == between(r, "to=");
    let read = log.all()[before..]
        .iter()
        .filter(|r| single_days(r))
        .count();
    assert_eq!(read, 0);
    assert!(!app.is_correcting_bookings());
}

/// Each answer asks for the next request, so what is under way is more than the running task.
#[tokio::test]
async fn quitting_waits_for_the_last_booking_of_a_correction() {
    for fault in [None, Some((2, Fault::Refused))] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log, _) = harvest(&full_days(), fault);
        let mut app = app(dir.path(), &url);
        changed(&mut app, OWN, "01.02.2025", "50").await;
        let mut waiting = messages(app.update(Message::Pensum(CORRECT))).await;
        // The limit of the wait is a task of its own.
        drop(app.update(Message::QuitApp));
        let notice = "Correcting your bookings. The app closes when it is done.";
        assert_eq!(app.leaving_notice().as_deref(), Some(notice));
        let mut has_ended = false;
        while let Some(message) = waiting.pop().filter(|_| !has_ended) {
            let (next, exits) = messages_and_exit(app.update(message)).await;
            waiting.extend(next);
            has_ended = exits;
        }
        assert_eq!(sent(&log), [patch(1, 4.1), patch(2, 4.1)]);
        assert_eq!(has_ended, fault.is_none(), "an error stays on the screen");
        assert_eq!(
            app.leaving.steps.count(),
            4,
            "each booking read and changed"
        );
        assert_eq!(app.leaving_notice(), None);
        let stopped = "The correction stopped at 10.03.2025: ";
        let is_told = |banner: String| banner.contains(stopped);
        assert_eq!(app.notices.text().is_some_and(is_told), fault.is_some());
    }
}

#[tokio::test]
async fn no_correction_starts_while_an_update_is_installed() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&full_days(), None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    app.update_state = crate::app::UpdateState::Installing {
        tag: "v1.13.0".into(),
        assets: easy_harvest_update::installer::UpdateAssets {
            binary_url: String::new(),
            size: None,
            expected_sha256: String::new(),
        },
    };
    press(&mut app).await;
    assert_eq!(sent(&log), []);
    let told = Some(crate::app::leaving::UPDATE_RUNS);
    assert_eq!(app.notices.text().as_deref(), told);
}

/// Only the list of the correction keeps the error, so a restart would take it away unread.
#[tokio::test]
async fn an_update_is_left_to_the_user_after_a_failed_correction_also_with_a_typed_field() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&full_days(), Some((1, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "50").await;
    // The fields of the page are filled when it is opened.
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    let typed = |text: &str| Message::Settings(SettingsMsg::CarryoverOvertimeChanged(text.into()));
    drop(app.update(typed("1")));
    crate::app::leaving::tests::download(&mut app);
    press(&mut app).await;
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert!(!listed.problems.is_empty());
    drop(app.update(typed("")));
    assert!(!app.is_installing());
    assert!(app.is_update_ready());
}

/// The corrected bookings are in 2023. The figure into 2025 was taken over and does not count them:
/// that is said, unless the one into 2024 was typed. A typed one counts too when only the history
/// still has it.
#[tokio::test]
async fn a_correction_before_a_figure_taken_over_is_named_and_behind_a_typed_one_not() {
    for (is_typed, has_entry) in [(false, false), (true, false), (true, true)] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _, _) = harvest(&[held(1, "2023-08-07", 8.2)], None);
        let mut app = app(dir.path(), &url);
        app.settings.first_work_day = Some(d(2023, 1, 1));
        if has_entry {
            let typed = YearCarryover {
                holiday_hours: 16.4,
                overtime_hours: 77.0,
                is_user_defined: true,
                ..YearCarryover::default()
            };
            app.settings.carryover.insert(2024, typed);
        }
        app.save_settings().unwrap();
        app.change_history(|history| {
            let own = entry_mut(history, OWN).unwrap();
            let typed = TypedVacation {
                vacation_days: 2.0,
                holiday_hours: 16.4,
                overtime_hours: Some(77.0),
            };
            if is_typed {
                own.typed_vacation.insert(2024, typed);
            }
            let taken_over = ComputedCarryover {
                vacation_days: 4.0,
                overtime_hours: 50.0,
                adopted: true,
            };
            own.carryover.insert(2025, taken_over);
        })
        .unwrap();
        changed(&mut app, OWN, "01.07.2023", "80").await;
        app.notices.clear();
        press(&mut app).await;
        let what = format!("typed: {is_typed}, entry: {has_entry}");
        let told = app.notices.text().unwrap_or_default();
        let line = "Your change in 2023 is not in the carryover into 2025, which was taken over";
        assert_eq!(told.starts_with(line), !is_typed, "{what}: {told}");
        let into = |year| app.start_into(OWN, year).unwrap();
        let figure = into(2025);
        assert_eq!(
            (figure.vacation_days, figure.overtime_hours),
            (4.0, 50.0),
            "{what}"
        );
        assert_eq!(is_same(into(2024).overtime_hours, 77.0), is_typed, "{what}");
    }
}
