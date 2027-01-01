//! The split and the month files that a sync tool takes away, or that belong to another folder.

use super::*;
use crate::app::banner::Notice;

const JANUARY: &str = "work_days/2025-01.json";
const FEBRUARY: &str = "work_days/2025-02.json";

fn close_banner(app: &mut EasyHarvest) {
    drop(app.update(Message::NoticeClosed(Notice::Errors)));
}

fn show(app: &mut EasyHarvest, date: Date) {
    drop(app.update(Message::Nav(NavMsg::DatePickerSelect(date))));
}

/// What the split at midnight did in one folder says nothing about the files of another one.
#[test]
fn a_split_does_not_follow_into_a_folder_with_its_own_data() {
    for has_the_day in [false, true] {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let december = d(2024, 12, 10);
        easy_harvest_store::settings::save(&Settings::new(new.path().to_path_buf())).unwrap();
        write(new.path(), ended(december, (8, 0), (17, 0)));
        if has_the_day {
            write(new.path(), ended(d(2025, 1, 14), (8, 0), (17, 0)));
        }
        let mut app = started_jan14(old.path());
        app.clock = fixed(JAN15_0030);
        tick(&mut app);
        app.settings_form.data_dir_input = new.path().display().to_string();
        let pointer = old.path().join("bootstrap.json");
        assert!(app.change_data_folder_now(&pointer).is_some());
        drop(app.update(Message::Nav(NavMsg::DatePickerSelect(december))));
        send(&mut app, WorkDayMsg::Start);

        assert_eq!(app.notices.text(), None, "{has_the_day}");
        let saved = disk(new.path(), d(2025, 1, 1));
        assert!(saved.get(d(2025, 1, 15)).is_some(), "{has_the_day}");
    }
}

/// The split reads the month of today too, whatever month is shown.
#[test]
fn a_month_that_only_the_split_has_read_is_not_written_anew_either() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    drop(app.update(Message::Nav(NavMsg::DatePickerSelect(d(2024, 12, 10)))));
    write(dir.path(), ended(d(2025, 2, 3), (8, 0), (17, 0)));
    app.clock = at_utc(d(2025, 2, 1), 8, 0);
    tick(&mut app);
    let file = dir.path().join("work_days/2025-02.json");
    std::fs::remove_file(&file).unwrap();
    send(&mut app, WorkDayMsg::Start);
    assert!(!file.exists());
    assert!(
        banner(&app).contains("2025-02 is missing"),
        "{}",
        banner(&app)
    );
}

/// A sync tool can take the month away for the very moment of midnight.
#[test]
fn a_split_waits_for_a_month_file_that_is_away() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    let file = dir.path().join("work_days/2025-01.json");
    let away = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    assert!(!file.exists());
    std::fs::write(&file, away).unwrap();
    app.clock = fixed(JAN15_0130);
    tick(&mut app);

    let store = disk(dir.path(), d(2025, 1, 1));
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 14)).unwrap()),
        span("21:00", "24:00")
    );
    let jan15 = store.get(d(2025, 1, 15)).unwrap();
    assert_eq!(hh_mm(jan15), (Some("00:00".into()), None));
    assert_eq!(app.notices.text(), None);
}

/// Today looks as if it had not begun, so there would be nothing to end. From the menu of the tray
/// icon nobody would notice.
#[test]
fn an_end_while_the_split_waits_for_a_file_is_told_and_can_be_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.clock = at_utc(d(2025, 1, 31), 21, 0);
    send(&mut app, WorkDayMsg::Start);
    let january = dir.path().join(JANUARY);
    let away = std::fs::read(&january).unwrap();
    std::fs::remove_file(&january).unwrap();
    app.clock = at_utc(d(2025, 2, 1), 0, 30);
    send(&mut app, WorkDayMsg::End);
    let said = banner(&app);
    assert!(said.starts_with("Nothing was saved: "), "{said}");
    assert!(!said.contains("on another computer"), "{said}");

    std::fs::write(&january, away).unwrap();
    app.clock = at_utc(d(2025, 2, 1), 0, 32);
    send(&mut app, WorkDayMsg::End);
    let today = disk(dir.path(), d(2025, 2, 1));
    let ended = hh_mm(today.get(d(2025, 2, 1)).unwrap());
    assert_eq!(ended, span("00:00", "00:32"));
    assert_eq!(app.notices.text(), None);
}

/// The month before is away, but today runs: it has nothing to do with the click.
#[test]
fn a_day_that_another_computer_ended_is_shown_although_a_split_waits() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ended(d(2025, 1, 14), (8, 0), (17, 0)));
    let mut app = EasyHarvest::test_instance(dir.path());
    let today = d(2025, 2, 10);
    app.clock = at_utc(d(2025, 2, 9), 8, 0);
    tick(&mut app);
    std::fs::remove_file(dir.path().join(JANUARY)).unwrap();
    app.clock = at_utc(today, 8, 0);
    show(&mut app, today);
    send(&mut app, WorkDayMsg::Start);
    write(dir.path(), ended(today, (8, 0), (11, 0)));
    app.clock = at_utc(today, 12, 0);
    send(&mut app, WorkDayMsg::End);
    let said = banner(&app);
    assert!(said.contains("changed on another computer"), "{said}");
    let shown = hh_mm(app.work_day_store.get(today).unwrap());
    assert_eq!(shown, span("08:00", "11:00"));
}

/// The split and the click fail for the same reason.
#[test]
fn a_month_that_cannot_be_read_is_told_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    std::fs::remove_file(dir.path().join(JANUARY)).unwrap();
    std::fs::create_dir(dir.path().join(JANUARY)).unwrap();
    app.clock = fixed(JAN15_0030);
    send(&mut app, WorkDayMsg::Start);
    let said = banner(&app);
    assert_eq!(said.matches("Failed to save work day").count(), 1, "{said}");
}

/// Nothing was split, so an edit of some day is not in the way of a change from the tray.
#[test]
fn an_edit_stays_open_while_the_split_waits_for_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    std::fs::remove_file(dir.path().join("work_days/2025-01.json")).unwrap();
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    drop(app.update(Message::Nav(NavMsg::DatePickerSelect(d(2025, 1, 10)))));
    send(&mut app, WorkDayMsg::EditStart);
    send(&mut app, WorkDayMsg::Start);
    assert!(app.work_day_edit.edit_mode);
    assert!(!banner(&app).contains("discarded"), "{}", banner(&app));
}

/// It is told and backed up, and nothing better is on its way.
#[test]
fn a_damaged_month_does_not_hold_the_split_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    std::fs::write(dir.path().join(JANUARY), b"not json").unwrap();
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    assert!(banner(&app).contains("was reset"), "{}", banner(&app));
    close_banner(&mut app);
    app.clock = fixed(JAN15_0130);
    tick(&mut app);
    assert_eq!(app.notices.text(), None);
}

/// The new month can hold days that were typed ahead.
#[test]
fn the_split_does_not_write_a_month_anew_whose_file_is_away() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ended(d(2025, 2, 3), (8, 0), (17, 0)));
    let mut app = EasyHarvest::test_instance(dir.path());
    show(&mut app, d(2025, 2, 3));
    show(&mut app, d(2025, 1, 31));
    app.clock = at_utc(d(2025, 1, 31), 21, 0);
    send(&mut app, WorkDayMsg::Start);
    let february = dir.path().join(FEBRUARY);
    let away = std::fs::read(&february).unwrap();
    std::fs::remove_file(&february).unwrap();
    app.clock = at_utc(d(2025, 2, 1), 0, 30);
    tick(&mut app);
    assert!(!february.exists());

    std::fs::write(&february, away).unwrap();
    tick(&mut app);
    let store = disk(dir.path(), d(2025, 2, 1));
    assert!(store.get(d(2025, 2, 1)).is_some() && store.get(d(2025, 2, 3)).is_some());
    let january = disk(dir.path(), d(2025, 1, 31));
    assert_eq!(
        hh_mm(january.get(d(2025, 1, 31)).unwrap()),
        span("21:00", "24:00")
    );
}

/// It is not split itself, and says nothing about a newer day in the file that is away.
#[test]
fn an_old_day_that_never_ended_does_not_end_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), open_at(d(2025, 1, 10), 8, 0));
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.midnight_split_since = Some(d(2025, 1, 12));
    app.clock = at_utc(d(2025, 2, 4), 20, 0);
    tick(&mut app);
    show(&mut app, d(2025, 2, 4));
    send(&mut app, WorkDayMsg::Start);
    let february = dir.path().join(FEBRUARY);
    let away = std::fs::read(&february).unwrap();
    std::fs::remove_file(&february).unwrap();
    app.clock = at_utc(d(2025, 2, 5), 0, 30);
    tick(&mut app);
    std::fs::write(&february, away).unwrap();
    app.clock = at_utc(d(2025, 2, 5), 1, 30);
    tick(&mut app);
    let store = disk(dir.path(), d(2025, 2, 4));
    assert_eq!(
        hh_mm(store.get(d(2025, 2, 4)).unwrap()),
        span("20:00", "24:00")
    );
}

#[test]
fn a_month_that_was_away_during_a_copy_is_told_in_the_new_folder() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = started_jan14(old.path());
    std::fs::remove_file(old.path().join(JANUARY)).unwrap();
    app.settings_form.data_dir_input = new.path().display().to_string();
    let pointer = old.path().join("bootstrap.json");
    assert!(app.change_data_folder_now(&pointer).is_some());
    assert!(
        banner(&app).contains("2025-01 is missing"),
        "{}",
        banner(&app)
    );
}

#[test]
fn a_month_that_the_split_has_read_is_not_missing_any_more() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), ended(d(2025, 1, 14), (8, 0), (17, 0)));
    let mut app = EasyHarvest::test_instance(dir.path());
    let january = dir.path().join(JANUARY);
    let away = std::fs::read(&january).unwrap();
    show(&mut app, d(2025, 2, 3));
    std::fs::remove_file(&january).unwrap();
    app.clock = at_utc(d(2025, 2, 3), 8, 0);
    tick(&mut app);
    show(&mut app, d(2025, 1, 14));
    assert!(banner(&app).contains("is missing"), "{}", banner(&app));
    show(&mut app, d(2025, 2, 3));
    std::fs::write(&january, away).unwrap();
    tick(&mut app);
    assert!(!banner(&app).contains("is missing"), "{}", banner(&app));
}

/// A lock of the sync tool, for example. What holds the split up is told once.
#[test]
fn the_split_waits_for_a_month_that_cannot_be_read() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    let january = dir.path().join(JANUARY);
    let whole = std::fs::read(&january).unwrap();
    std::fs::write(&january, b"\xff").unwrap();
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    assert!(
        banner(&app).contains("Failed to save work day"),
        "{}",
        banner(&app)
    );
    close_banner(&mut app);
    tick(&mut app);
    assert_eq!(app.notices.text(), None);

    std::fs::write(&january, whole).unwrap();
    app.clock = fixed(JAN15_0130);
    tick(&mut app);
    let store = disk(dir.path(), d(2025, 1, 14));
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 14)).unwrap()),
        span("21:00", "24:00")
    );
}

#[test]
fn a_line_about_the_wait_goes_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    let january = dir.path().join(JANUARY);
    let whole = std::fs::read(&january).unwrap();
    std::fs::write(&january, b"\xff").unwrap();
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    assert!(app.notices.text().is_some());
    std::fs::write(&january, whole).unwrap();
    app.clock = fixed(JAN15_0130);
    tick(&mut app);
    assert_eq!(app.notices.text(), None);
}

/// The days are the same as after a start that could read the file, so the user hears the same.
#[test]
fn a_split_that_waited_since_the_start_tells_the_day_it_ended() {
    let dir = tempfile::tempdir().unwrap();
    let friday = d(2025, 1, 10);
    write(dir.path(), open_at(friday, 9, 0));
    let january = dir.path().join(JANUARY);
    let whole = std::fs::read(&january).unwrap();
    std::fs::write(&january, b"\xff").unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let monday = d(2025, 1, 13);
    app.clock = at_utc(monday, 8, 0);
    let mut settings = app.settings.clone();
    settings.midnight_split_since = Some(d(2025, 1, 1));
    let now = instant_utc(monday, 8, 0);
    let mut store = disk(dir.path(), monday);
    let (_, state) = split_at_startup(&settings, &mut store, now, &Zone::utc(), &mut Vec::new());
    app.settings = settings;
    app.midnight = state;

    std::fs::write(&january, whole).unwrap();
    tick(&mut app);
    let store = disk(dir.path(), monday);
    assert_eq!(hh_mm(store.get(friday).unwrap()), span("09:00", "24:00"));
    let told = banner(&app);
    assert!(
        told.starts_with("The work day of 10.01.2025 was still open"),
        "{told}"
    );
}
