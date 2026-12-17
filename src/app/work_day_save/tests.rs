use super::*;
use crate::app::{Message, WorkDayMsg};
use easy_harvest_core::state::work_day::{DayEnd, WorkDay};
use easy_harvest_core::time::{Time, UtcOffset};
// Only the tray test below needs them; it does not run on macOS.
#[cfg(not(target_os = "macos"))]
use {crate::app::Clock, easy_harvest_core::time::Timestamp};

/// 2025-01-15 12:00 UTC, the test instance's clock.
#[cfg(not(target_os = "macos"))]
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
    assert_eq!(app.error_banner, None);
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

#[test]
fn a_removed_day_is_removed_and_another_machines_day_stays() {
    let dir = tempfile::tempdir().unwrap();
    let mut in_memory = disk(dir.path());
    other_machine_writes(dir.path(), ended(d(10), 8, 17));
    other_machine_writes(dir.path(), ended(d(15), 8, 12));
    let mut banner = None;
    save_changed_days(dir.path(), &mut in_memory, &[d(15)], &mut banner);

    assert_eq!(banner, None);
    let saved = disk(dir.path());
    assert!(saved.get(d(10)).is_some());
    assert!(saved.get(d(15)).is_none());
    assert!(in_memory.get(d(10)).is_some());
}

/// Pins unchanged behaviour, not a revert check (the whole-month save before
/// this module did the same): a missing month file gets the in-memory month
/// whole, through the missing-file branch of `save_changed_days`.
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

/// The month file turns into a directory after the app loaded it: a read
/// fails, so nothing is saved and the banner says why.
#[test]
fn an_unreadable_month_is_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let file = dir.path().join("work_days").join("2025-01.json");
    std::fs::create_dir_all(&file).unwrap();
    app.error_banner = Some("earlier".into());
    send(&mut app, Message::WorkDay(WorkDayMsg::Start));

    assert!(file.is_dir());
    assert_eq!(
        app.error_banner.as_deref(),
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
        app.error_banner
            .as_deref()
            .unwrap_or_default()
            .starts_with("Failed to save work day: not saving 2025-01"),
        "{:?}",
        app.error_banner
    );
}

/// Start in the window and end in the tray, then the other way round: each
/// transition keeps the day another machine wrote in between.
#[cfg(not(target_os = "macos"))]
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
    assert_eq!(app.error_banner, None);
}

/// The month file could not be read when the app loaded it, then comes back
/// with a real day: the app never saw that day, so neither End (tray, or the
/// window on macOS) nor an edit save writes anything over it.
#[test]
fn a_month_unreadable_at_load_is_never_saved() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("work_days").join("2025-01.json");
    std::fs::create_dir_all(&file).unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    assert!(!app.work_day_store.is_loaded());
    std::fs::remove_dir(&file).unwrap();
    let utc = UtcOffset::from_seconds(0).unwrap();
    let mut real = WorkDay::new(d(15));
    real.start(t(8, 0), utc);
    real.start_break(t(10, 0), utc);
    real.end_break(t(10, 30), utc);
    real.end(t(11, 0), utc);
    other_machine_writes(dir.path(), real);
    let before = std::fs::read(&file).unwrap();
    let refused = "earlier\nFailed to save work day: not saving 2025-01: the existing file could not be read earlier in this session";

    app.error_banner = Some("earlier".into());
    #[cfg(not(target_os = "macos"))]
    send(
        &mut app,
        super::super::subscription::action_message(
            &easy_harvest_platform::tray::TrayAction::EndDay,
        ),
    );
    #[cfg(target_os = "macos")]
    send(&mut app, Message::WorkDay(WorkDayMsg::End));
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(app.error_banner.as_deref(), Some(refused));

    app.error_banner = Some("earlier".into());
    edit_day(&mut app, "07:00", "12:00");
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(app.error_banner.as_deref(), Some(refused));
}
