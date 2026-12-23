//! The history when the data folder changes.

use super::*;

/// Changes to `dir`. The pointer to it is written to a folder of its own, not the user's.
pub(super) fn go(app: &mut EasyHarvest, dir: &Path) {
    let pointer = tempfile::tempdir().unwrap();
    app.settings_form.data_dir_input = dir.display().to_string();
    let task = app.change_data_folder(&pointer.path().join("bootstrap.json"));
    drop(task.expect("the folder was changed"));
}

/// A folder of v1.13.0 after a log out, at 50 % and with 77 hours carried into 2025.
fn signed_out_folder() -> tempfile::TempDir {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings["account_id"] = "".into();
        settings["work_percentage"] = 0.5.into();
        settings["carryover"]["2025"]["overtime_hours"] = 77.0.into();
    });
    dir
}

/// A folder with data of a team and no settings.
fn team_folder() -> tempfile::TempDir {
    let dir = old_folder();
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    edit(dir.path(), "team_settings.json", |team| {
        team["members"][0]["work_percentage"] = 0.6.into();
    });
    dir
}

#[test]
fn a_folder_of_an_older_version_is_taken_over_with_its_own_values() {
    let (old, new) = (old_folder(), signed_out_folder());
    let mut app = started(old.path());
    go(&mut app, new.path());

    assert_eq!(app.error_banner, None);
    assert_eq!(app.pensum_today(Person::Own), pct(50.0));
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
    let own = &json(new.path(), HISTORY)["own"];
    assert_eq!(own["initial"], 0.5);
    assert_eq!(own["carryover"]["2025"]["overtime_hours"], 77.0);
    let settings = json(new.path(), "settings.json");
    assert_eq!(settings["carryover"]["2025"]["overtime_hours"], 77.0);
    assert_eq!(settings["work_percentage"], 0.5);
    assert_eq!(settings["account_id"], "1", "the account goes along");
}

#[test]
fn a_damaged_history_in_the_new_folder_stays_as_it_is() {
    let (old, new) = (old_folder(), signed_out_folder());
    drop(started(new.path()));
    let damaged = b"{ \"own\": {";
    std::fs::write(new.path().join(HISTORY), damaged).unwrap();
    edit(new.path(), "settings.json", |settings| {
        settings["account_id"] = "".into();
    });
    let mut app = started(old.path());
    go(&mut app, new.path());
    assert!(!app.has_usable_history());
    assert_eq!(read(new.path(), HISTORY), damaged);
    assert_eq!(json(new.path(), "settings.json")["account_id"], "1");
}

#[test]
fn a_member_notice_of_the_old_folder_takes_nobody_along() {
    let old = old_folder();
    drop(started(old.path()));
    edit(old.path(), "team_settings.json", |team| {
        team["members"][0]["work_percentage"] = 0.6.into();
    });
    let mut app = started(old.path());
    assert!(app.pensum_changed_outside(SAM).is_some());
    let new = tempfile::tempdir().unwrap();
    std::fs::write(new.path().join("templates.json"), r#"{"entries":[]}"#).unwrap();
    go(&mut app, new.path());
    let members = &json(new.path(), HISTORY)["members"];
    assert_eq!(*members, serde_json::json!({}));
}

#[test]
fn a_folder_without_settings_gets_the_own_history_with_them() {
    let (old, new) = (old_folder(), team_folder());
    let mut app = started(old.path());
    plan(&mut app, Person::Own, d(2025, 1, 10), 40.0);
    let before = [2024, 2025].map(|year| figures(&app, Person::Own, year));
    let old_files = state_of(old.path());
    go(&mut app, new.path());

    assert_eq!(app.error_banner, None);
    for app in [app, started(new.path())] {
        let after = [2024, 2025].map(|year| figures(&app, Person::Own, year));
        assert_eq!(after, before);
        assert_eq!(app.pensum_changed_outside(Person::Own), None);
        assert_eq!(app.pensum_today(SAM), pct(60.0), "from its own team file");
    }
    assert_eq!(state_of(old.path()), old_files);
}

#[test]
fn a_history_in_a_folder_without_settings_is_used() {
    let (old, new) = (old_folder(), signed_out_folder());
    drop(started(new.path()));
    std::fs::remove_file(new.path().join("settings.json")).unwrap();
    let history = read(new.path(), HISTORY);
    let mut app = started(old.path());
    go(&mut app, new.path());
    assert_eq!(app.pensum_today(Person::Own), pct(50.0));
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
    assert_eq!(json(new.path(), "settings.json")["work_percentage"], 0.5);
    assert_eq!(read(new.path(), HISTORY), history);
}

/// Without it the new folder would silently start with today's pensum for all days.
#[test]
fn a_history_that_was_missing_is_still_missed_in_a_folder_without_settings() {
    let (old, new) = (old_folder(), team_folder());
    drop(started(old.path()));
    std::fs::remove_file(old.path().join(HISTORY)).unwrap();
    let mut app = started(old.path());
    go(&mut app, new.path());
    assert!(!app.has_usable_history());
    assert!(!new.path().join(HISTORY).exists());
}

#[test]
fn people_are_taken_over_after_a_change_only_from_real_settings() {
    let nowhere = || {
        let dir = old_folder();
        std::fs::remove_file(dir.path().join("settings.json")).unwrap();
        dir
    };
    let (old, new) = (nowhere(), old_folder());
    let mut app = started(old.path());
    go(&mut app, new.path());
    assert_eq!(json(new.path(), HISTORY)["own"]["initial"], 0.8);

    let new = team_folder();
    let mut app = started(old.path());
    go(&mut app, new.path());
    assert!(app.has_usable_history());
    assert!(!new.path().join(HISTORY).exists(), "defaults say nothing");
}

/// Without team lead mode the new folder starts no job that would replace the one of the member.
#[test]
fn an_answer_for_a_member_of_the_old_folder_is_dropped() {
    for team_lead_mode in [true, false] {
        let (old, new) = (old_folder(), old_folder());
        edit(new.path(), "settings.json", |settings| {
            settings["team_lead_mode"] = team_lead_mode.into();
        });
        let mut app = started_on(old.path(), d(2026, 1, 15));
        assert_eq!(app.start_carryover_job(SAM).units(), 1);
        let years = BTreeMap::from([(2026, COMPUTED)]);
        let answer = carryover_answer(&app, SAM, years);
        go(&mut app, new.path());
        send(&mut app, answer);
        let sam = &json(new.path(), HISTORY)["members"]["9"];
        assert_eq!(sam["carryover"].get("2026"), None, "{team_lead_mode}");
    }
}

/// The new folder has started its own jobs.
#[test]
fn a_failed_job_of_the_old_folder_is_not_tried_again() {
    let (old, new) = (old_folder(), old_folder());
    let mut app = started_on(old.path(), d(2026, 1, 15));
    read_clock_on(&mut app, d(2026, 1, 16));
    drop(app.start_carryover_job(Person::Own));
    let number = app.carryover_jobs.last_number;
    let failed = Message::CarryoverComputed(Person::Own, number, Err("offline".into()));
    send(&mut app, failed);
    go(&mut app, new.path());
    let number = app.carryover_jobs.last_number;
    let later = app.now_stamp.to_utc().time().minus_minutes(-10).unwrap();
    let later = Zone::utc().instant(d(2026, 1, 16), later, None).unwrap();
    app.clock = Clock::Fixed(later);
    send(&mut app, Message::WorkDay(WorkDayMsg::Tick));
    assert_eq!(app.carryover_jobs.last_number, number);
}

/// Its settings in memory are older than the ones it copies.
#[test]
fn a_copied_folder_keeps_what_another_computer_calculated() {
    let old = old_folder();
    let [mut here, mut there] = [(); 2].map(|()| started(old.path()));
    there.settings_form.first_work_day_input = "01.06.2024".into();
    send(&mut there, Message::Settings(SettingsMsg::SaveProfile));
    calculate(&mut there, Person::Own, &[2025]);
    let calculated = json(old.path(), HISTORY)["own"].clone();
    let root = tempfile::tempdir().unwrap();
    let new = root.path().join("new");
    go(&mut here, &new);
    assert_eq!(here.settings.first_work_day, Some(d(2024, 6, 1)));
    assert_eq!(json(&new, HISTORY)["own"], calculated);
    assert!(!here.is_carryover_updating(Person::Own));
}

/// The next start would otherwise take the pensum of today for all days.
#[test]
fn an_own_history_that_could_not_go_along_is_missed_at_the_next_start() {
    let old = old_folder();
    let mut app = started(old.path());
    // A folder that is gone: the history is missing there and cannot be written.
    app.settings.data_dir = old.path().join("gone");
    app.reload_history_for_kept_settings();
    assert!(app.error_banner.is_some());
    assert!(app.settings.pensum_history_since.is_some());
}
