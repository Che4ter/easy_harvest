//! The split and the month files that a sync tool takes away, or that belong to another folder.

use super::*;

/// What the split at midnight did in one folder says nothing about the files of another one.
#[test]
fn a_split_does_not_follow_into_a_folder_with_its_own_data() {
    for has_the_day in [false, true] {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let december = d(2024, 12, 10);
        write(new.path(), ended(december, (8, 0), (17, 0)));
        if has_the_day {
            write(new.path(), ended(d(2025, 1, 14), (8, 0), (17, 0)));
        }
        let mut app = started_jan14(old.path());
        app.clock = fixed(JAN15_0030);
        tick(&mut app);
        app.settings_form.data_dir_input = new.path().display().to_string();
        let pointer = old.path().join("bootstrap.json");
        assert!(app.change_data_folder(&pointer).is_some());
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
