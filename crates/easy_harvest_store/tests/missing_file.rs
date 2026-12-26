#![cfg(test)]
//! A file that this session has read or written and that a sync tool takes away for a moment.

use std::path::{Path, PathBuf};

use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::templates::{EntryTemplate, Templates};
use easy_harvest_store::settings::{self, SettingsFile};
use easy_harvest_store::tracked::Stored;
use easy_harvest_store::{StoreError, Tracked};

fn add(store: &mut Templates, label: &str) {
    store.entries.push(EntryTemplate {
        label: label.into(),
        project_id: 42,
        task_id: 7,
        hours: "1:30".into(),
        notes: String::new(),
    });
}

fn load(dir: &Path) -> Tracked<Templates> {
    Tracked::load(dir).0
}

fn labels(store: &Templates) -> Vec<&str> {
    let entries = store.entries.iter();
    entries.map(|entry| entry.label.as_str()).collect()
}

/// A folder with the template "Cake", its file, and the store as this session has read it.
fn folder() -> (tempfile::TempDir, PathBuf, Tracked<Templates>) {
    let dir = tempfile::tempdir().unwrap();
    let mut first = load(dir.path());
    add(&mut first, "Cake");
    first.save(dir.path()).unwrap();
    let file = dir.path().join(Templates::FILE_NAME);
    let store = load(dir.path());
    (dir, file, store)
}

#[test]
fn what_another_computer_added_is_there_after_the_file_was_away() {
    let (dir, file, mut here) = folder();
    let mut there = load(dir.path());
    add(&mut there, "Turret");
    there.save(dir.path()).unwrap();
    let away = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();

    add(&mut here, "Portal");
    for _ in 0..2 {
        let refused = here.save(dir.path()).unwrap_err();
        assert!(matches!(refused, StoreError::Missing { .. }), "{refused:?}");
        assert_eq!(refused.path(), Some(&*file));
        assert!(!file.exists());
    }
    std::fs::write(&file, away).unwrap();
    here.save(dir.path()).unwrap();
    let mut saved = labels(&load(dir.path()))
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    saved.sort();
    assert_eq!(saved, ["Cake", "Portal", "Turret"]);
}

/// The first save of a session makes the file, so it was there.
#[test]
fn a_file_this_session_has_written_is_waited_for_too() {
    let dir = tempfile::tempdir().unwrap();
    let mut store = load(dir.path());
    add(&mut store, "Cake");
    store.save(dir.path()).unwrap();
    std::fs::remove_file(dir.path().join(Templates::FILE_NAME)).unwrap();
    store.save(dir.path()).unwrap_err();
}

/// It was there, only not to be read.
#[test]
fn a_file_that_could_not_be_read_and_goes_away_is_waited_for() {
    let (dir, file, _) = folder();
    std::fs::write(&file, [0xff]).unwrap();
    let mut store = load(dir.path());
    std::fs::remove_file(&file).unwrap();
    add(&mut store, "Portal");
    store.save(dir.path()).unwrap_err();
    assert!(!file.exists());
}

#[test]
fn a_change_is_not_taken_back_into_a_file_that_is_away() {
    let (dir, file, mut store) = folder();
    add(&mut store, "Portal");
    let (_, replaced) = store.save_for_now(dir.path()).unwrap();
    std::fs::remove_file(&file).unwrap();
    store.take_back(dir.path(), replaced).unwrap_err();
    assert!(!file.exists());
    assert_eq!(labels(&store), ["Cake", "Portal"]);
}

#[test]
fn settings_that_are_away_are_waited_for_and_new_ones_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let (mut new, file) = settings::load_checked(dir.path());
    assert!(matches!(file, SettingsFile::Missing));
    let mut seen = settings::seen(&new);
    new.account_id = "10254".into();
    settings::save_changes(&mut new, &mut seen).unwrap();

    let path = dir.path().join("settings.json");
    let away = std::fs::read(&path).unwrap();
    let mut read: Settings = settings::load_checked(dir.path()).0;
    let mut seen_in_file = settings::seen_in_file(&read);
    std::fs::remove_file(&path).unwrap();
    for (settings, seen) in [(&mut new, &mut seen), (&mut read, &mut seen_in_file)] {
        settings.team_lead_mode = true;
        let refused = settings::save_changes(settings, seen).unwrap_err();
        assert!(matches!(refused, StoreError::Missing { .. }), "{refused:?}");
        assert!(!path.exists());
        std::fs::write(&path, &away).unwrap();
        settings::take_over(settings, seen).unwrap();
        std::fs::remove_file(&path).unwrap();
        settings::save_changes(settings, seen).unwrap_err();
    }
}
