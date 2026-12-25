//! The vacation tasks and the first work day decide what is listed and what is sent, also when
//! they change while a list is open.

use super::*;

/// Of two listed bookings the settings leave one out.
struct Case {
    name: &'static str,
    bookings: [Held; 2],
    from: &'static str,
    change: fn(&mut EasyHarvest) -> Message,
    left: &'static str,
    sent: i64,
}

fn cases() -> [Case; 2] {
    let other_task = Held {
        task: 98,
        ..held(1, "2025-03-03", 8.2)
    };
    [
        Case {
            name: "a task that is no vacation any more",
            bookings: [other_task, held(2, "2025-03-10", 8.2)],
            from: "01.02.2025",
            change: |_| Message::Settings(SettingsMsg::HolidayTaskToggle(98)),
            left: "10.03.2025: 8.20 h, now 6.56 h",
            sent: 2,
        },
        Case {
            name: "a later first work day",
            bookings: [held(1, "2024-08-05", 8.2), held(2, "2025-03-10", 8.2)],
            from: "01.07.2024",
            change: |app| {
                app.fill_profile_form();
                app.settings_form.first_work_day_input = "01.01.2025".into();
                Message::Settings(SettingsMsg::SaveProfile)
            },
            left: "10.03.2025: 8.20 h, now 6.56 h",
            sent: 2,
        },
    ]
}

/// The app with the list of `case`.
async fn listed(case: &Case, dir: &Path) -> (EasyHarvest, Log) {
    let (url, log, _) = harvest(&case.bookings, None);
    let mut app = app(dir, &url);
    app.settings.holiday_task_ids = vec![VACATION, 98];
    changed(&mut app, OWN, case.from, "80").await;
    assert!(app.pensum_follow_up(OWN).unwrap().correct.is_some());
    (app, log)
}

#[tokio::test]
async fn a_changed_setting_reads_the_list_again() {
    for case in cases() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, log) = listed(&case, dir.path()).await;
        let change = (case.change)(&mut app);
        run(&mut app, change).await;
        assert_eq!(lines(&app, OWN), [case.left], "{}", case.name);
        press(&mut app).await;
        assert_eq!(sent(&log), [patch(case.sent, 6.56)], "{}", case.name);
    }
}

#[tokio::test]
async fn a_setting_changed_during_the_correction_ends_it_and_reads_the_list_again() {
    for case in cases() {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, log) = listed(&case, dir.path()).await;
        // The first booking was read and is about to be changed.
        let correction = app.update(Message::Pensum(CORRECT));
        let waiting = messages(correction).await;
        let change = (case.change)(&mut app);
        run(&mut app, change).await;
        for message in waiting {
            run(&mut app, message).await;
        }
        assert_eq!(sent(&log), [], "{}", case.name);
        assert!(!app.is_correcting_bookings(), "{}", case.name);
        assert_eq!(lines(&app, OWN), [case.left], "{}", case.name);
        // The job that waited for the correction has run.
        assert_eq!(first_wrong_year(&app), None, "{}", case.name);
        press(&mut app).await;
        assert_eq!(sent(&log), [patch(case.sent, 6.56)], "{}", case.name);
    }
}

/// `update` ends the correction after the message that changed a setting; the step itself does
/// not rely on that.
#[tokio::test]
async fn no_step_sends_a_booking_the_settings_leave_out() {
    let edits: [fn(&mut EasyHarvest); 2] = [
        |app| app.settings.holiday_task_ids = vec![VACATION],
        |app| app.settings.first_work_day = Some(d(2025, 1, 1)),
    ];
    for (case, edit) in cases().iter().zip(edits) {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, log) = listed(case, dir.path()).await;
        let mut waiting = messages(app.correct_bookings(&Group::Sure)).await;
        edit(&mut app);
        while let Some(message) = waiting.pop() {
            let Message::Pensum(msg) = message else {
                continue;
            };
            waiting.extend(messages(app.update_pensum(msg)).await);
        }
        assert_eq!(sent(&log), [patch(case.sent, 6.56)], "{}", case.name);
    }
}

#[tokio::test]
async fn a_task_that_becomes_vacation_is_listed_also_after_nothing_was_left() {
    let dir = tempfile::tempdir().unwrap();
    let other_task = Held {
        task: 98,
        ..held(1, "2025-03-03", 8.2)
    };
    let (url, _, _) = harvest(&[other_task], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    assert_eq!(app.pensum_follow_up(OWN), None);
    let toggle = Message::Settings(SettingsMsg::HolidayTaskToggle(98));
    run(&mut app, toggle).await;
    assert_eq!(lines(&app, OWN), ["03.03.2025: 8.20 h, now 6.56 h"]);
}

/// Whoever changed them, also another computer.
#[tokio::test]
async fn the_list_of_a_member_follows_their_settings() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(
        &[held(1, "2024-08-05", 8.2), held(2, "2025-03-10", 8.2)],
        None,
    );
    let mut app = app(dir.path(), &url);
    changed(&mut app, SAM, "01.07.2024", "80").await;
    assert_eq!(lines(&app, SAM).len(), 2);
    app.team_settings.members[0].first_work_day = Some(d(2025, 1, 1));
    let any = Message::Nav(NavMsg::PageChanged(Page::Settings));
    run(&mut app, any).await;
    assert_eq!(lines(&app, SAM), ["10.03.2025: 8.20 h, now 6.56 h"]);
}

/// The reason named a booking that is not in the list any more.
#[tokio::test]
async fn the_reason_of_a_stop_goes_with_the_old_list() {
    let dir = tempfile::tempdir().unwrap();
    let [case, _] = cases();
    let (url, _, _) = harvest(&case.bookings, Some((1, Fault::Refused)));
    let mut app = app(dir.path(), &url);
    app.settings.holiday_task_ids = vec![VACATION, 98];
    changed(&mut app, OWN, case.from, "80").await;
    press(&mut app).await;
    assert_eq!(app.pensum_follow_up(OWN).unwrap().problems.len(), 1);
    let change = (case.change)(&mut app);
    run(&mut app, change).await;
    let listed = app.pensum_follow_up(OWN).unwrap();
    assert_eq!(
        (listed.bookings.as_slice(), listed.problems),
        (&[case.left.to_owned()][..], vec![])
    );
}

#[tokio::test]
async fn a_request_on_its_way_ends_also_when_no_vacation_task_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    changed(&mut app, OWN, "01.02.2025", "80").await;
    let correction = app.update(Message::Pensum(CORRECT));
    let toggle = Message::Settings(SettingsMsg::HolidayTaskToggle(VACATION));
    drop(app.update(toggle));
    let before = log.all().len();
    assert!(messages(correction).await.is_empty());
    assert_eq!(log.all().len(), before);
    assert_eq!(app.pensum_follow_up(OWN), None);
}

/// The answer had arrived when the setting changed, so stopping the request does not stop it.
#[tokio::test]
async fn an_answer_from_before_a_change_shows_nothing_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, _) = harvest(&[held(1, "2025-03-03", 8.2)], None);
    let mut app = app(dir.path(), &url);
    let reading = change(&mut app, OWN, "01.02.2025", "80");
    let mut arrived = messages(reading).await;
    arrived.retain(|message| matches!(message, Message::Pensum(PensumMsg::BookingsRead(..))));
    assert_eq!(arrived.len(), 1);
    let toggle = Message::Settings(SettingsMsg::HolidayTaskToggle(VACATION));
    drop(app.update(toggle));
    drop(app.update(arrived.remove(0)));
    assert_eq!(app.pensum_follow_up(OWN), None);
}

/// Hours of another computer: the list waits for no answer any more.
#[test]
fn nothing_is_awaited_for_an_outdated_list() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY);
    drop(change(&mut app, OWN, "01.02.2025", "80"));
    let number = app.follow_up_gen;
    assert!(app.is_awaited(OWN, number));
    app.pensum.follow_ups.get_mut(&OWN).unwrap().after.pensum = Pensum::constant(Percentage::FULL);
    app.drop_outdated_follow_up(OWN);
    assert!(app.pensum.follow_ups.contains_key(&OWN));
    assert!(!app.is_awaited(OWN, number));
}
