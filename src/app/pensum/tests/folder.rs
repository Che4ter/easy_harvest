//! The facts when the data folder changes.

use super::arrives::copy;
use super::*;

/// Changes to `dir`. The pointer to it is written to a folder of its own, not the user's.
pub(super) fn go(app: &mut EasyHarvest, dir: &Path) {
    let pointer = tempfile::tempdir().unwrap();
    app.settings_form.data_dir_input = dir.display().to_string();
    let task = app.change_data_folder_now(&pointer.path().join("bootstrap.json"));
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

    assert_eq!(app.notices.text(), None);
    assert_eq!(app.known_pensum(Person::Own), pct(50.0));
    let own = &json(new.path(), FACTS)["own"];
    assert_eq!(own["pensum"]["initial"], 0.5);
    assert_eq!(own["figures"]["2025"]["overtime_hours"], 77.0);
    let settings = json(new.path(), "settings.json");
    assert_eq!(settings["carryover"]["2025"]["overtime_hours"], 77.0);
    assert_eq!(settings["work_percentage"], 0.5);
    assert_eq!(settings["account_id"], "1", "the account goes along");
}

#[test]
fn a_damaged_file_in_the_new_folder_stays_as_it_is() {
    let (old, new) = (old_folder(), signed_out_folder());
    drop(started(new.path()));
    let damaged = b"{ \"own\": {";
    std::fs::write(new.path().join(FACTS), damaged).unwrap();
    edit(new.path(), "settings.json", |settings| {
        settings["account_id"] = "".into();
    });
    let mut app = started(old.path());
    go(&mut app, new.path());
    assert!(!app.has_usable_facts());
    assert_eq!(read(new.path(), FACTS), damaged);
    assert_eq!(json(new.path(), "settings.json")["account_id"], "1");
}

const NO_SETTINGS: &str = "This folder has files of Easy Harvest but no settings. OneDrive may still be loading it: then wait and try again. If the settings are really gone, choose an empty folder.";

/// The settings can be on their way behind the other files, and those of this app would be in their
/// place.
#[test]
fn a_folder_without_settings_is_not_used_until_they_arrive() {
    let there = signed_out_folder();
    drop(started(there.path()));
    let names = ["team_settings.json", "schema.json", FACTS];
    for arrived in [&names[..1], &names[1..2], &names[..2], &names] {
        let old = old_folder();
        let mut app = started(old.path());
        plan(&mut app, Person::Own, d(2025, 7, 1), 60.0);
        let entered = app.change_facts(Person::Own, |own| {
            own.extra_vacation.add(2025, 2.0, "Cake".into());
        });
        entered.unwrap();
        let own = app.facts_of(Person::Own).cloned();
        let new = tempfile::tempdir().unwrap();
        copy(there.path(), new.path(), arrived);
        let before = [old.path(), new.path()].map(state_of);

        app.settings_form.data_dir_input = new.path().display().to_string();
        let pointer = old.path().join("bootstrap.json");
        assert!(app.change_data_folder_now(&pointer).is_none());
        assert_eq!(app.notices.text().as_deref(), Some(NO_SETTINGS));
        assert_eq!([old.path(), new.path()].map(state_of), before);
        assert_eq!(app.settings.data_dir, old.path());
        for app in [&app, &started(old.path())] {
            assert_eq!(app.facts_of(Person::Own), own.as_ref());
        }

        copy(there.path(), new.path(), &names);
        copy(there.path(), new.path(), &["settings.json"]);
        go(&mut app, new.path());
        assert_eq!(app.known_pensum(Person::Own), pct(50.0));
        assert_eq!(read(new.path(), FACTS), read(there.path(), FACTS));
    }
}

/// Presses "Apply" for the folder `new`, which is refused. Returns what the banner says.
fn refused(app: &mut EasyHarvest, new: &Path) -> String {
    let pointer = tempfile::tempdir().unwrap();
    app.settings_form.data_dir_input = new.display().to_string();
    let changed = app.change_data_folder_now(&pointer.path().join("bootstrap.json"));
    assert!(changed.is_none(), "the folder was changed");
    app.notices.text().unwrap()
}

/// What the user has entered in this version is nowhere else then.
#[test]
fn an_empty_folder_is_not_used_while_the_one_in_use_is_gone() {
    let (old, root) = (old_folder(), tempfile::tempdir().unwrap());
    let new = root.path().join("new");
    let mut app = started(old.path());
    plan(&mut app, Person::Own, d(2025, 7, 1), 60.0);
    let known = app.facts_of(Person::Own).cloned();
    let away = root.path().join("away");
    std::fs::rename(old.path(), &away).unwrap();

    assert_eq!(
        refused(&mut app, &new),
        "The folder in use cannot be reached now, so nothing can be copied out of it. Connect it and try again."
    );
    assert!(!new.exists());
    assert_eq!(app.settings.data_dir, old.path());
    assert_eq!(app.facts_of(Person::Own).cloned(), known);

    // One with data of its own needs nothing of the old one.
    let other = signed_out_folder();
    go(&mut app, other.path());
    assert_eq!(app.known_pensum(Person::Own), pct(50.0));
    std::fs::rename(&away, old.path()).unwrap();
}

/// The copy would lack what the app still knows.
#[test]
fn an_empty_folder_is_not_used_while_a_file_with_facts_is_gone() {
    let corrections = "overtime_adjustments.json";
    for name in [FACTS, "team_settings.json", corrections] {
        let (old, root) = (old_folder(), tempfile::tempdir().unwrap());
        let new = root.path().join("new");
        let nothing = r#"{ "next_id": 0, "years": {} }"#;
        std::fs::write(old.path().join(corrections), nothing).unwrap();
        let mut app = started(old.path());
        app.reload_stores_from(old.path());
        let known = app.facts_of(Person::Own).cloned();
        let file = old.path().join(name);
        let bytes = std::fs::read(&file).unwrap();
        std::fs::remove_file(&file).unwrap();

        assert_eq!(
            refused(&mut app, &new),
            format!(
                "The file {name} is missing in the folder in use, it may still be syncing. The data folder was not changed. Try again when the file is there."
            )
        );
        assert!(!new.exists(), "{name}");
        assert_eq!(app.facts_of(Person::Own).cloned(), known, "{name}");

        std::fs::write(&file, &bytes).unwrap();
        go(&mut app, &new);
        assert_eq!(app.notices.text(), None, "{name}");
        assert_eq!(app.facts_of(Person::Own).cloned(), known, "{name}");
        assert_eq!(read(&new, name), bytes, "{name}");
    }
}

/// Most people have no team and no corrections.
#[test]
fn a_file_that_never_was_there_is_not_missed_in_a_copy() {
    let (old, root) = (old_folder(), tempfile::tempdir().unwrap());
    std::fs::remove_file(old.path().join("team_settings.json")).unwrap();
    let mut app = started(old.path());
    app.reload_stores_from(old.path());
    go(&mut app, &root.path().join("new"));
    assert_eq!(app.notices.text(), None);
}

/// The app has only defaults, which say nothing about anybody.
#[test]
fn people_are_taken_over_after_a_change_only_from_real_settings() {
    let (old, new) = (team_folder(), old_folder());
    let mut app = started(old.path());
    go(&mut app, new.path());
    assert_eq!(json(new.path(), FACTS)["own"]["pensum"]["initial"], 0.8);
}

/// Its settings in memory are older than the ones it copies.
#[test]
fn a_copied_folder_keeps_what_another_computer_saved() {
    let old = old_folder();
    let [mut here, mut there] = [(); 2].map(|()| started(old.path()));
    there.settings_form.first_work_day_input = "01.06.2024".into();
    send(&mut there, Message::Settings(SettingsMsg::SaveProfile));
    let saved = json(old.path(), FACTS)["own"].clone();
    let root = tempfile::tempdir().unwrap();
    let new = root.path().join("new");
    go(&mut here, &new);
    assert_eq!(here.first_work_day(Person::Own), Some(d(2024, 6, 1)));
    assert_eq!(json(&new, FACTS)["own"], saved);
}

/// What was told of a file of the folder before says nothing about the one here.
#[test]
fn a_file_that_cannot_be_read_is_told_again_in_the_next_folder() {
    let (old, new) = (old_folder(), signed_out_folder());
    let mut app = started(old.path());
    let is_told = |app: &EasyHarvest| {
        let banner = app.notices.text().unwrap_or_default();
        banner.contains("The file team_settings.json cannot be read right now")
    };
    for dir in [old.path(), new.path()] {
        if dir != old.path() {
            go(&mut app, dir);
        }
        assert!(!is_told(&app));
        std::fs::write(dir.join("team_settings.json"), "damaged").unwrap();
        app.follow_other_computers();
        assert!(is_told(&app));
    }
}
