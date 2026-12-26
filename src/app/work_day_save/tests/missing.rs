//! The shown month whose file a sync tool has taken away. Another computer may have added days that
//! this one does not know yet, so nothing is written over it at once.

use super::*;

const TOLD: &str = "Failed to save work day: the file of 2025-01 is missing, it may still be syncing. Try again in a minute. If it is still missing then, it is written anew with the days you see here.";

/// The app at 12:00 with the 10th in the shown month, and the file of that month.
fn started(dir: &Path) -> (EasyHarvest, std::path::PathBuf) {
    other_machine_writes(dir, ended(d(10), 8, 17));
    let app = EasyHarvest::test_instance(dir);
    (app, dir.join("work_days").join("2025-01.json"))
}

fn start_after(app: &mut EasyHarvest, seconds: i64) {
    let now = Timestamp::from_unix_seconds(JAN15_1200 + seconds).unwrap();
    app.clock = Clock::Fixed(now);
    send(app, Message::WorkDay(WorkDayMsg::Start));
}

#[test]
fn days_of_another_computer_are_there_after_the_file_was_away() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, file) = started(dir.path());
    other_machine_writes(dir.path(), ended(d(11), 9, 16));
    let away = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    start_after(&mut app, 0);
    // A second click right after the first is no answer to what the banner says.
    start_after(&mut app, 59);
    assert!(!file.exists(), "nothing is written");
    assert!(app.work_day_store.get(d(15)).is_none());
    assert_eq!(app.notices.text().as_deref(), Some(TOLD));

    std::fs::write(&file, away).unwrap();
    start_after(&mut app, 90);
    let saved = disk(dir.path());
    assert!([10, 11, 15].iter().all(|day| saved.get(d(*day)).is_some()));
    assert_eq!(app.notices.text(), None);
}

#[test]
fn a_file_that_stays_away_is_written_anew_with_the_shown_days() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, file) = started(dir.path());
    std::fs::remove_file(&file).unwrap();
    start_after(&mut app, 0);
    start_after(&mut app, 60);
    let saved = disk(dir.path());
    assert!([10, 15].iter().all(|day| saved.get(d(*day)).is_some()));
    assert_eq!(app.notices.text(), None);
}

#[test]
fn an_edit_stays_open_while_the_file_is_away() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, file) = started(dir.path());
    std::fs::remove_file(&file).unwrap();
    edit_day(&mut app, "08:00", "11:00");
    assert!(!file.exists());
    assert!(app.work_day_edit.edit_mode);
    assert_eq!(app.work_day_edit.end.input, "11:00");
    assert_eq!(app.notices.text().as_deref(), Some(TOLD));
}

/// Each time the file goes away is one of its own.
#[test]
fn a_file_that_was_back_in_between_is_waited_for_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, file) = started(dir.path());
    let away = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    start_after(&mut app, 0);
    std::fs::write(&file, away).unwrap();
    app.open_shown_month(d(15));
    std::fs::remove_file(&file).unwrap();
    start_after(&mut app, 600);
    assert!(!file.exists());
}

/// The time of the first look says nothing any more when the clock was set back.
#[test]
fn a_clock_that_was_set_back_does_not_make_the_wait_longer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, file) = started(dir.path());
    std::fs::remove_file(&file).unwrap();
    start_after(&mut app, 7200);
    start_after(&mut app, 0);
    assert!(!file.exists());
    start_after(&mut app, 60);
    assert!(file.exists());
}

/// Damaged is not away: the file was backed up, and the shown month is written whole again.
#[test]
fn a_damaged_file_is_replaced_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, file) = started(dir.path());
    std::fs::write(&file, "not json").unwrap();
    start_after(&mut app, 0);
    let saved = disk(dir.path());
    assert!([10, 15].iter().all(|day| saved.get(d(*day)).is_some()));
}

#[test]
fn a_month_of_a_newer_version_is_not_saved_and_the_banner_says_what_helps() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, file) = started(dir.path());
    let newer = r#"{"2025-01-10":{"date":"2025-01-10","start_time":{"at":"08:00"},"breaks":[],"end_time":null}}"#;
    std::fs::write(&file, newer).unwrap();
    start_after(&mut app, 0);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), newer);
    assert_eq!(
        app.notices.text().as_deref(),
        Some(
            "Failed to save work day: not saving 2025-01: a newer version of Easy Harvest wrote it, or it was changed by hand. Update the app"
        )
    );
}
