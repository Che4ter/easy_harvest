use super::*;
use crate::app::{Clock, Message, NavMsg, WorkDayMsg};
use easy_harvest_core::state::work_day::{DayEnd, WorkDay};
use easy_harvest_core::time::{Time, Timestamp, UtcOffset};
use std::path::Path;

/// 2025-01-15 12:00 UTC, the test instance's clock.
const JAN15_1200: i64 = 1_736_942_400;

fn d(day: u32) -> Date {
    Date::new(2025, 1, day).unwrap()
}

fn t(h: u32, m: u32) -> Time {
    Time::new(h, m, 0).unwrap()
}

fn ended(date: Date, from: u32, to: u32) -> WorkDay {
    let utc = UtcOffset::from_seconds(0).unwrap();
    let mut day = WorkDay::new(date);
    day.start(t(from, 0), utc);
    day.end(t(to, 0), utc);
    day
}

fn disk(dir: &Path) -> WorkDayStore {
    WorkDayStore::load(dir, 2025, 1).0
}

/// Another machine writes `day` into the month file.
fn other_machine_writes(dir: &Path, day: WorkDay) {
    let mut store = disk(dir);
    store.set(day);
    store.save(dir).unwrap();
}

fn hours(day: Option<&WorkDay>) -> (Option<Time>, Option<DayEnd>) {
    day.map_or((None, None), |day| (day.start_time, day.day_end()))
}

fn send(app: &mut EasyHarvest, msg: Message) {
    drop(app.update(msg));
}

fn edit_day(app: &mut EasyHarvest, start: &str, end: &str) {
    send(app, Message::WorkDay(WorkDayMsg::EditStart));
    send(
        app,
        Message::WorkDay(WorkDayMsg::StartInputChanged(start.into())),
    );
    send(
        app,
        Message::WorkDay(WorkDayMsg::EndInputChanged(end.into())),
    );
    send(app, Message::WorkDay(WorkDayMsg::EditSave));
}

#[test]
fn an_edit_keeps_another_machines_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    other_machine_writes(dir.path(), ended(d(10), 8, 17));
    edit_day(&mut app, "08:00", "11:00");

    let saved = disk(dir.path());
    assert_eq!(
        hours(saved.get(d(10))),
        (Some(t(8, 0)), Some(DayEnd::At(t(17, 0))))
    );
    assert_eq!(
        hours(saved.get(d(15))),
        (Some(t(8, 0)), Some(DayEnd::At(t(11, 0))))
    );
    // The view shows what is on disk.
    assert!(app.work_day_store.get(d(10)).is_some());
    assert_eq!(app.notices.text(), None);
}

#[test]
fn clearing_a_day_keeps_another_machines_day() {
    let dir = tempfile::tempdir().unwrap();
    other_machine_writes(dir.path(), ended(d(15), 8, 12));
    let mut app = EasyHarvest::test_instance(dir.path());
    other_machine_writes(dir.path(), ended(d(10), 8, 17));
    edit_day(&mut app, "", "");

    let saved = disk(dir.path());
    assert_eq!(
        hours(saved.get(d(10))),
        (Some(t(8, 0)), Some(DayEnd::At(t(17, 0))))
    );
    assert_eq!(hours(saved.get(d(15))), (None, None));
}

/// Pins unchanged behaviour, not a revert check (the whole-month save before
/// this module did the same): a missing month file gets the in-memory month
/// whole, through the missing-file branch of `open_work_month`.
#[test]
fn a_missing_month_file_gets_the_in_memory_month() {
    let dir = tempfile::tempdir().unwrap();
    other_machine_writes(dir.path(), ended(d(10), 8, 17));
    let mut app = EasyHarvest::test_instance(dir.path());
    std::fs::remove_file(dir.path().join("work_days").join("2025-01.json")).unwrap();
    edit_day(&mut app, "08:00", "11:00");

    let saved = disk(dir.path());
    assert!(saved.get(d(10)).is_some());
    assert!(saved.get(d(15)).is_some());
}

/// A sync tool can take a file away for a moment. "Start" in the tray menu while another month is
/// shown would write this month anew, with nothing but today.
#[test]
fn a_month_that_was_there_and_is_missing_is_not_written_anew_unseen() {
    let dir = tempfile::tempdir().unwrap();
    other_machine_writes(dir.path(), ended(d(10), 8, 17));
    let file = dir.path().join("work_days").join("2025-01.json");
    let mut app = EasyHarvest::test_instance(dir.path());
    let december = Date::new(2024, 12, 20).unwrap();
    send(&mut app, Message::Nav(NavMsg::DatePickerSelect(december)));
    let away = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();

    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    assert!(!file.exists(), "nothing is written");
    let told = app.notices.text().unwrap();
    assert_eq!(
        told,
        "Failed to save work day: the file of 2025-01 is missing, it may still be syncing. Try again later, or open a day of that month and save there."
    );

    // Back again, the file gets the start beside what it holds.
    std::fs::write(&file, away).unwrap();
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    assert_eq!(app.notices.text(), None);
    let saved = disk(dir.path());
    assert!(saved.get(d(10)).is_some() && saved.get(d(15)).is_some());
}

/// Who removed the file on purpose, or gives up waiting, goes on after a look at the month.
#[test]
fn a_missing_month_is_told_when_it_is_opened_and_can_then_be_started_anew() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("work_days").join("2025-01.json");
    let mut app = EasyHarvest::test_instance(dir.path());
    // The first save of the session makes the file.
    edit_day(&mut app, "08:00", "11:00");
    let december = Date::new(2024, 12, 20).unwrap();
    send(&mut app, Message::Nav(NavMsg::DatePickerSelect(december)));
    assert_eq!(app.notices.text(), None, "December never had a file");
    std::fs::remove_file(&file).unwrap();

    send(&mut app, Message::Nav(NavMsg::DatePickerSelect(d(15))));
    let told = app.notices.text().unwrap();
    assert_eq!(
        told,
        "The file with the work days of 2025-01 is missing, it may still be syncing. What you save now starts it anew."
    );
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    assert!(disk(dir.path()).get(d(15)).is_some());
    assert_eq!(app.notices.text(), None, "it is there again");
}

#[test]
fn a_missing_month_is_told_only_until_its_file_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("work_days").join("2025-01.json");
    let mut app = EasyHarvest::test_instance(dir.path());
    edit_day(&mut app, "08:00", "11:00");
    let december = Date::new(2024, 12, 20).unwrap();
    let show = |app: &mut EasyHarvest, date| {
        send(app, Message::Nav(NavMsg::DatePickerSelect(date)));
    };
    show(&mut app, december);
    let away = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    show(&mut app, d(15));
    assert!(app.notices.text().is_some());

    std::fs::write(&file, away).unwrap();
    show(&mut app, december);
    show(&mut app, d(15));
    assert_eq!(app.notices.text(), None);
}

/// Another folder has files of its own.
#[test]
fn a_month_of_the_folder_before_is_not_missing_in_the_new_one() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    other_machine_writes(old.path(), ended(d(10), 8, 17));
    let mut app = EasyHarvest::test_instance(old.path());
    let december = Date::new(2024, 12, 20).unwrap();
    send(&mut app, Message::Nav(NavMsg::DatePickerSelect(december)));
    // The new folder has data of its own, but no January.
    let mut of_december = WorkDayStore::empty(2024, 12);
    of_december.set(ended(december, 8, 17));
    of_december.save(new.path()).unwrap();
    app.settings_form.data_dir_input = new.path().display().to_string();
    let pointer = old.path().join("bootstrap.json");
    assert!(app.change_data_folder(&pointer).is_some());
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    assert!(disk(new.path()).get(d(15)).is_some());
}

/// The month file turns into a directory after the app loaded it: a read
/// fails, so nothing is saved and the banner says why.
#[test]
fn an_unreadable_month_is_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let file = dir.path().join("work_days").join("2025-01.json");
    std::fs::create_dir_all(&file).unwrap();
    app.notices.add(Topic::Files, "earlier");
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));

    assert!(file.is_dir());
    assert_eq!(
        app.notices.text().as_deref(),
        Some(
            "earlier\nFailed to save work day: not saving 2025-01: the existing file could not be read earlier in this session"
        )
    );
}

/// A month file with mode 0o000 cannot be read: its bytes stay as they are.
#[cfg(unix)]
#[test]
fn an_unreadable_month_file_keeps_its_bytes() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    other_machine_writes(dir.path(), ended(d(10), 8, 17));
    let mut app = EasyHarvest::test_instance(dir.path());
    let file = dir.path().join("work_days").join("2025-01.json");
    let before = std::fs::read(&file).unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read(&file).is_ok() {
        // Running as root: the mode does not stop a read.
        return;
    }
    edit_day(&mut app, "08:00", "11:00");

    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert!(
        app.notices
            .text()
            .as_deref()
            .unwrap_or_default()
            .starts_with("Failed to save work day: not saving 2025-01"),
        "{:?}",
        app.notices.text()
    );
}

/// Start in the window and end in the tray, then the other way round: each
/// transition keeps the day another machine wrote in between.
#[test]
fn transitions_keep_another_machines_day() {
    use easy_harvest_platform::tray::TrayAction;
    let tray = |action| super::super::subscription::action_message(&action);
    let window = |msg| Message::WorkDay(msg);
    let at =
        |hours: i64| Clock::Fixed(Timestamp::from_unix_seconds(JAN15_1200 + hours * 3600).unwrap());
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());

    send(&mut app, window(WorkDayMsg::Start));
    other_machine_writes(dir.path(), ended(d(10), 8, 17));
    app.clock = at(1);
    send(&mut app, tray(TrayAction::EndDay));
    let saved = disk(dir.path());
    assert!(saved.get(d(10)).is_some());
    assert_eq!(
        hours(saved.get(d(15))),
        (Some(t(12, 0)), Some(DayEnd::At(t(13, 0))))
    );

    app.clock = at(2);
    send(&mut app, tray(TrayAction::ResumeDay));
    other_machine_writes(dir.path(), ended(d(11), 9, 16));
    app.clock = at(3);
    send(&mut app, window(WorkDayMsg::End));
    let saved = disk(dir.path());
    assert!(saved.get(d(10)).is_some());
    assert!(saved.get(d(11)).is_some());
    assert_eq!(
        hours(saved.get(d(15))),
        (Some(t(12, 0)), Some(DayEnd::At(t(15, 0))))
    );
    assert_eq!(app.notices.text(), None);
}

/// The month file could not be read when the app loaded it, then comes back
/// with a real, ended day: the app never saw that day, so End does not touch
/// it but shows it, and an edit then starts from it.
#[test]
fn a_month_that_comes_back_is_shown_before_it_is_changed() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("work_days").join("2025-01.json");
    std::fs::create_dir_all(&file).unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    assert!(!app.work_day_store.is_loaded());
    send(&mut app, Message::WorkDay(WorkDayMsg::EditStart));
    std::fs::remove_dir(&file).unwrap();
    other_machine_writes(dir.path(), ended(d(15), 8, 11));
    let before = std::fs::read(&file).unwrap();

    app.notices.clear();
    send(
        &mut app,
        Message::WorkDay(WorkDayMsg::StartInputChanged("07:00".into())),
    );
    send(
        &mut app,
        Message::WorkDay(WorkDayMsg::EndInputChanged("12:00".into())),
    );
    send(&mut app, Message::WorkDay(WorkDayMsg::EditSave));
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(
        app.notices.text().as_deref(),
        Some(
            "Nothing was saved: this work day has changed in the meantime. Its times are shown now; correct them and save again."
        )
    );
    assert!(app.work_day_edit.edit_mode);
    assert_eq!(app.work_day_edit.start.input, "08:00");

    send(
        &mut app,
        Message::WorkDay(WorkDayMsg::EndInputChanged("12:00".into())),
    );
    send(&mut app, Message::WorkDay(WorkDayMsg::EditSave));
    assert!(!app.work_day_edit.edit_mode);
    assert_eq!(
        hours(disk(dir.path()).get(d(15))),
        (Some(t(8, 0)), Some(DayEnd::At(t(12, 0))))
    );
}

/// The tray menu changes the day while its form is open, here twice.
#[test]
fn an_edit_does_not_undo_what_the_tray_menu_did_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let work_day = |app: &mut EasyHarvest, msg| send(app, Message::WorkDay(msg));
    work_day(&mut app, WorkDayMsg::Start);
    let told = "Nothing was saved: this work day has changed in the meantime. Its times are shown now; correct them and save again.";
    let ends = [(13, DayEnd::At(t(13, 0))), (14, DayEnd::At(t(14, 0)))];
    for (hour, end) in ends {
        work_day(&mut app, WorkDayMsg::EditStart);
        let now = JAN15_1200 + (hour - 12) * 3600;
        app.clock = Clock::Fixed(Timestamp::from_unix_seconds(now).unwrap());
        work_day(&mut app, WorkDayMsg::Resume);
        work_day(&mut app, WorkDayMsg::End);
        // What the form was told stays true while it is open: it was not saved.
        let before = (hour == 14).then_some(told);
        assert_eq!(app.notices.text().as_deref(), before);
        let typed = WorkDayMsg::StartInputChanged("11:00".into());
        work_day(&mut app, typed);
        work_day(&mut app, WorkDayMsg::EditSave);

        let saved = (Some(t(12, 0)), Some(end));
        assert_eq!(hours(disk(dir.path()).get(d(15))), saved);
        assert_eq!(app.notices.text().as_deref(), Some(told));
        assert_eq!(app.work_day_edit.end.input, format!("{hour}:00"));
    }

    // The form knows the day as it is now, so it can be saved. Its line goes then, the one
    // about another day stays.
    app.notices
        .add(Topic::WorkDayChanged(d(14)), "About the 14th.");
    let typed = WorkDayMsg::StartInputChanged("11:00".into());
    work_day(&mut app, typed);
    work_day(&mut app, WorkDayMsg::EditSave);
    assert!(!app.work_day_edit.edit_mode);
    let saved = (Some(t(11, 0)), Some(DayEnd::At(t(14, 0))));
    assert_eq!(hours(disk(dir.path()).get(d(15))), saved);
    assert_eq!(app.notices.text().as_deref(), Some("About the 14th."));
}

/// The other computer started today before this one: its start stays, and the
/// view shows it.
#[test]
fn a_start_from_another_machine_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let utc = UtcOffset::from_seconds(0).unwrap();
    let mut theirs = WorkDay::new(d(15));
    theirs.start(t(7, 0), utc);
    other_machine_writes(dir.path(), theirs.clone());

    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    assert_eq!(disk(dir.path()).get(d(15)), Some(&theirs));
    assert_eq!(app.work_day_store.get(d(15)), Some(&theirs));
    assert_eq!(
        app.notices.text().as_deref(),
        Some(
            "Nothing was saved: today's work day was changed on another computer. Check it and try again."
        )
    );
    // What still fits is applied to that record.
    send(&mut app, Message::WorkDay(WorkDayMsg::End));
    assert_eq!(
        hours(disk(dir.path()).get(d(15))),
        (Some(t(7, 0)), Some(DayEnd::At(t(12, 0))))
    );
    assert_eq!(app.notices.text(), None);
}

/// The view does not show a start that is not saved, so it can be pressed again.
#[test]
fn a_failed_transition_leaves_the_view_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    // A file where the folder of the months belongs: nothing can be saved there.
    let blocked = dir.path().join("work_days");
    std::fs::write(&blocked, "x").unwrap();
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    assert!(app.work_day_store.get(d(15)).is_none());
    assert!(app.notices.text().is_some());

    std::fs::remove_file(&blocked).unwrap();
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));
    assert!(disk(dir.path()).get(d(15)).is_some());
}

/// Sends `msg` while the month file cannot be read, so that its change is lost.
fn send_while_unreadable(app: &mut EasyHarvest, dir: &Path, msg: WorkDayMsg) {
    let file = dir.join("work_days").join("2025-01.json");
    let aside = dir.join("aside.json");
    std::fs::rename(&file, &aside).unwrap();
    std::fs::create_dir(&file).unwrap();
    send(app, Message::WorkDay(msg));
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
}

/// Another change of the day says nothing about the one that was lost.
#[test]
fn a_lost_change_stays_told_until_it_is_made_again() {
    use WorkDayMsg::{End, EndBreak, Resume, Start, StartBreak};
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let lost = |app: &EasyHarvest| {
        let banner = app.notices.text().unwrap_or_default();
        banner.matches("Failed to save work day").count()
    };
    send(&mut app, Message::WorkDay(Start));
    send_while_unreadable(&mut app, dir.path(), StartBreak);
    assert_eq!(lost(&app), 1);
    send(&mut app, Message::WorkDay(End));
    assert_eq!(lost(&app), 1);
    send_while_unreadable(&mut app, dir.path(), Resume);
    assert_eq!(lost(&app), 2);
    send(&mut app, Message::WorkDay(Resume));
    assert_eq!(lost(&app), 1);
    send(&mut app, Message::WorkDay(StartBreak));
    assert_eq!(lost(&app), 0, "{:?}", app.notices.text());

    // An edit is one kind of change: its form says the whole day.
    send(&mut app, Message::WorkDay(WorkDayMsg::EditStart));
    send_while_unreadable(&mut app, dir.path(), WorkDayMsg::EditSave);
    send(&mut app, Message::WorkDay(EndBreak));
    assert_eq!(lost(&app), 1);
    send(&mut app, Message::WorkDay(WorkDayMsg::EditStart));
    send(&mut app, Message::WorkDay(WorkDayMsg::EditSave));
    assert_eq!(lost(&app), 0, "{:?}", app.notices.text());
}
