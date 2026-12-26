//! A line about something that was not saved, not booked or left in Harvest, and what takes it away.

use super::{NOTICE, lines};
use crate::app::entry_save::{CreatedEntry, SaveRequest};
use crate::app::harvest_stub::{NOBODY, connected, entry, entry_msg, finish};
use crate::app::tests::team_member;
use crate::app::vacation_booking::VacationBookingError;
use crate::app::{
    EasyHarvest, EntryMsg, Message, PensumMsg, SaveError, SettingsMsg, TeamMsg, Topic, VacationMsg,
    WorkDayMsg,
};
use easy_harvest_core::pensum::{PensumChange, Percentage};
use easy_harvest_core::time::{Date, Time, UtcOffset};

/// What may be left in Harvest under another account says nothing about the one in use.
#[tokio::test]
async fn a_failure_of_an_account_that_was_left_stays_when_the_same_action_works_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let refused = |text: &str| Err(SaveError::Refused(text.into()));
    let answer = EntryMsg::Deleted(5, refused("The lift is stuck."));
    let late = app.answer_for_account(iced::Task::done(entry_msg(answer)));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    finish(&mut app, late).await;
    let left = "A booking was not deleted: The lift is stuck.";
    assert_eq!(lines(&app), [left]);
    drop(app.update(entry_msg(EntryMsg::Deleted(
        5,
        refused("The cake is a lie."),
    ))));
    drop(app.update(entry_msg(EntryMsg::Deleted(5, Ok(())))));
    assert_eq!(lines(&app), [left]);
}

/// A failure about one booking, and how each action on a booking answers.
type OfBooking = (&'static str, fn(i64, Result<(), String>) -> Message);

const OF_BOOKINGS: [OfBooking; 4] = [
    ("A booking was not deleted: ", |id, r| {
        entry_msg(EntryMsg::Deleted(id, r.map_err(SaveError::Refused)))
    }),
    ("A booking was not deleted: ", |id, r| {
        Message::Vacation(VacationMsg::EntryDeleted(id, r.map_err(SaveError::Refused)))
    }),
    ("The timer was not started: ", |id, r| {
        let answer = r.map(|()| entry(id, "2025-01-15", 0.0, 1, true));
        entry_msg(EntryMsg::TimerStarted(
            id,
            answer.map_err(SaveError::Refused),
        ))
    }),
    ("The timer was not stopped: ", |id, r| {
        let answer = r.map(|()| entry(id, "2025-01-15", 0.0, 1, false));
        entry_msg(EntryMsg::TimerStopped(
            id,
            answer.map_err(SaveError::Refused),
        ))
    }),
];

#[test]
fn a_booking_that_works_leaves_the_line_about_another_booking() {
    let dir = tempfile::tempdir().unwrap();
    for (what, message) in OF_BOOKINGS {
        let mut app = connected(dir.path(), NOBODY);
        let mut send = |id, result: Result<(), &str>| {
            drop(app.update(message(id, result.map_err(str::to_owned))));
            lines(&app)
        };
        let a = format!("{what}The lift is stuck.");
        assert_eq!(send(5, Err("The lift is stuck.")), std::slice::from_ref(&a));
        assert_eq!(
            send(6, Ok(())),
            std::slice::from_ref(&a),
            "{what}another one worked"
        );
        let both = send(6, Err("The lift is stuck."));
        assert_eq!(both, [a.clone(), a.clone()], "{what}two bookings");
        assert_eq!(send(5, Ok(())), [a], "{what}only its own goes");
    }
}

#[test]
fn a_start_day_of_one_member_leaves_the_line_about_another() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![team_member(7, "Chell"), team_member(8, "Wheatley")];
    let detected = |id, result: Result<(), &str>| {
        let result = result.map(|()| None).map_err(str::to_owned);
        Message::Team(TeamMsg::FirstWorkDayDetected(id, result))
    };
    drop(app.update(detected(7, Err("The lift is stuck."))));
    drop(app.update(detected(8, Ok(()))));
    assert_eq!(lines(&app).len(), 1, "another one was found");
    drop(app.update(detected(8, Err("The lift is stuck."))));
    assert_eq!(lines(&app).len(), 2, "two members");
    drop(app.update(detected(7, Ok(()))));
    assert_eq!(lines(&app).len(), 1);

    app.notices.clear();
    let typed = |app: &mut EasyHarvest, id, text: &str| {
        let typed = TeamMsg::FirstWorkDayInputChanged(id, text.into());
        drop(app.update(Message::Team(typed)));
        drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(id))));
    };
    typed(&mut app, 7, "cake");
    typed(&mut app, 8, "01.01.2025");
    assert_eq!(lines(&app).len(), 1, "another one was saved");
    typed(&mut app, 8, "cake");
    assert_eq!(lines(&app).len(), 2, "two members");
}

/// A folder in the place of the facts file, which cannot be written then.
fn with_facts_blocked(app: &mut EasyHarvest, act: impl FnOnce(&mut EasyHarvest)) {
    let file = app.settings.data_dir.join("employment.json");
    let aside = app.settings.data_dir.join("aside.json");
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    act(app);
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
}

/// A change of the facts that the app makes by itself.
fn upkeep(app: &mut EasyHarvest, month: u32) {
    let saved = app.save_facts(crate::app::pensum::Changer::App, |facts| {
        let own = facts.own.as_mut().unwrap();
        let percentage = Percentage::new(0.5).unwrap();
        let day = Date::new(2025, month, 1).unwrap();
        own.pensum.changes.insert(day, PensumChange { percentage });
    });
    app.warn_facts_not_saved(&saved, crate::app::pensum::Changer::App);
}

fn delete(app: &mut EasyHarvest, month: u32) {
    let day = Date::new(2025, month, 1).unwrap();
    let delete = PensumMsg::Delete(crate::app::Person::Own, day);
    drop(app.update(Message::Pensum(delete)));
}

#[test]
fn a_change_of_the_user_that_was_not_saved_is_told_until_a_change_of_theirs_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    upkeep(&mut app, 2);
    upkeep(&mut app, 3);
    with_facts_blocked(&mut app, |app| delete(app, 2));
    let failed = lines(&app);
    assert_eq!(failed.len(), 1, "{failed:?}");
    upkeep(&mut app, 4);
    assert_eq!(lines(&app), failed, "the app saved something else");
    delete(&mut app, 3);
    assert_eq!(app.notices.text(), None);
}

#[test]
fn what_the_app_could_not_save_by_itself_is_over_with_a_change_of_the_user() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    upkeep(&mut app, 2);
    with_facts_blocked(&mut app, |app| upkeep(app, 3));
    assert_eq!(lines(&app).len(), 1);
    delete(&mut app, 2);
    assert_eq!(app.notices.text(), None);
}

/// The same words about two entries are two entries to book again.
#[test]
fn two_entries_that_were_refused_alike_are_two_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    for number in [1, 2] {
        let request = SaveRequest {
            number,
            date: app.current_date,
        };
        let refused = Err(SaveError::Refused("The lift is stuck.".into()));
        drop(app.update(entry_msg(EntryMsg::Created(request, refused))));
    }
    assert_eq!(lines(&app).len(), 2, "{:?}", lines(&app));
}

#[test]
fn two_entries_whose_timer_did_not_start_are_two_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    for number in [1, 2] {
        let request = SaveRequest {
            number,
            date: app.current_date,
        };
        let created = CreatedEntry {
            entry: entry(5, "2025-01-15", 0.0, 1, false),
            timer_error: Some(SaveError::Refused("The lift is stuck.".into())),
        };
        drop(app.update(entry_msg(EntryMsg::Created(request, Ok(created)))));
    }
    assert_eq!(lines(&app).len(), 2, "{:?}", lines(&app));
}

#[test]
fn two_vacations_that_were_refused_alike_are_two_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    for _ in 0..2 {
        let refused = Err(VacationBookingError::NotBooked("The lift is stuck.".into()));
        drop(app.update(Message::Vacation(VacationMsg::EntriesCreated(refused))));
    }
    assert_eq!(lines(&app).len(), 2, "{:?}", lines(&app));
}

#[tokio::test]
async fn two_deletions_of_an_account_that_was_left_are_two_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    let late = [5, 6].map(|id| {
        let refused = Err(SaveError::Refused("The lift is stuck.".into()));
        let answer = entry_msg(EntryMsg::Deleted(id, refused));
        app.answer_for_account(iced::Task::done(answer))
    });
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    for task in late {
        finish(&mut app, task).await;
    }
    assert_eq!(lines(&app).len(), 2, "{:?}", lines(&app));
}

/// Both days have to be corrected.
#[test]
fn two_work_days_that_another_computer_changed_are_two_lines() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    for day in [13, 14] {
        app.current_date = Date::new(2025, 1, day).unwrap();
        app.work_day_edit = crate::app::WorkDayEditState::default();
        drop(app.update(Message::WorkDay(WorkDayMsg::EditStart)));
        let mut there = app.work_day_store.get_or_default(app.current_date);
        let utc = UtcOffset::from_seconds(0).unwrap();
        there.start(Time::new(7, 0, 0).unwrap(), utc);
        let mut store = easy_harvest_store::persistence::WorkDayStore::load(dir.path(), 2025, 1).0;
        store.set(there);
        store.save(dir.path()).unwrap();
        drop(app.update(Message::WorkDay(WorkDayMsg::StartInputChanged(
            "08:00".into(),
        ))));
        drop(app.update(Message::WorkDay(WorkDayMsg::EditSave)));
    }
    assert_eq!(lines(&app).len(), 2, "{:?}", lines(&app));
}

/// The folder in use stays, so what is said about it stays true.
#[test]
fn a_data_folder_that_cannot_be_used_keeps_the_other_lines() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("a file");
    std::fs::write(&file, "x").unwrap();
    let old = dir.path().join("old");
    std::fs::create_dir(&old).unwrap();
    let pointer = dir.path().join("bootstrap.json");
    let mut app = connected(&old, NOBODY);
    app.notices.add(Topic::EntrySave(1), NOTICE);
    let mut change_to = |folder: &std::path::Path| {
        app.settings_form.data_dir_input = folder.display().to_string();
        let is_changed = app.change_data_folder_now(&pointer).is_some();
        (is_changed, lines(&app))
    };
    let (is_changed, shown) = change_to(&file);
    assert!(!is_changed);
    assert_eq!((shown.len(), shown[0].as_str()), (2, NOTICE), "{shown:?}");
    let (_, again) = change_to(std::path::Path::new("not absolute"));
    assert_eq!((again.len(), again[0].as_str()), (2, NOTICE), "{again:?}");
    assert_ne!(again[1], shown[1]);
    let (is_changed, shown) = change_to(&dir.path().join("new"));
    assert!(is_changed);
    assert!(shown.is_empty(), "{shown:?}");
}
