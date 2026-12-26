//! `pensum_history.json` in the data folder.

use std::path::{Path, PathBuf};

use super::StoreError;
use super::io::{self, LoadProblem};
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::pensum_history::PensumHistory;

impl Stored for PensumHistory {
    const FILE_NAME: &'static str = "pensum_history.json";
}

/// How [`load`] found `pensum_history.json`.
#[derive(Debug)]
pub enum HistoryFile {
    /// The file was read; the history is its contents.
    Found,
    /// No file exists; the history is empty.
    Missing,
    /// The file exists but cannot be used; the history is empty.
    Unusable(LoadProblem),
}

/// Load the pensum history from `pensum_history.json` in `data_dir`, and how the file was found.
///
/// An empty history that is [`HistoryFile::Unusable`] says nothing about the person's pensum.
/// Do not save it: [`Tracked::save`] replaces a corrupt file after a backup, and the history
/// would be gone from the app without a word.
pub fn load(data_dir: &Path) -> (Tracked<PensumHistory>, HistoryFile) {
    match Tracked::load_existing(data_dir) {
        Ok(Some(history)) => (history, HistoryFile::Found),
        Ok(None) => (Tracked::default(), HistoryFile::Missing),
        Err(problem) => (Tracked::default(), HistoryFile::Unusable(problem)),
    }
}

/// Keep a copy of `pensum_history.json` in `data_dir`, for a setup that starts over with it: years
/// before the new first work day leave the file. Returns the copy, `None` when there is no file.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when the file cannot be read.
/// - Returns [`StoreError::Write`] when the copy cannot be made.
pub fn back_up(data_dir: &Path) -> Result<Option<PathBuf>, StoreError> {
    let path = data_dir.join(PensumHistory::FILE_NAME);
    let contents = io::read(&path)?;
    contents
        .map(|contents| io::keep_copy(&path, &contents, "before-setup"))
        .transpose()
}

/// Remove `pensum_history.json` from `data_dir` again, after a save of `history` where no file was.
/// A file with anything else is from another computer and stays. Returns whether `history` is gone.
///
/// # Errors
///
/// - Returns [`StoreError::Serialize`] when `history` cannot be turned into JSON.
/// - Returns [`StoreError::Read`] when the file cannot be read.
/// - Returns [`StoreError::Write`] when it cannot be moved or removed.
pub fn take_back(data_dir: &Path, history: &PensumHistory) -> Result<bool, StoreError> {
    let path = data_dir.join(PensumHistory::FILE_NAME);
    let ours = io::to_json(&path, history)?;
    match io::read(&path)? {
        None => return Ok(true),
        Some(found) if found != ours => return Ok(false),
        Some(_) => {}
    }
    let write_err = |source| StoreError::Write {
        path: path.clone(),
        source,
    };
    // A sync program can replace the file at any moment. What was moved aside is known for sure.
    let aside = path.with_extension("json.taken-back");
    std::fs::rename(&path, &aside).map_err(write_err)?;
    remove_or_put_back(&aside, &path, &ours)
}

/// Removes the file that was moved from `path` to `aside` when it holds `ours`, else puts it back.
/// Returns whether it is removed.
fn remove_or_put_back(aside: &Path, path: &Path, ours: &str) -> Result<bool, StoreError> {
    let found = io::read(aside);
    if matches!(&found, Ok(Some(found)) if found == ours) {
        std::fs::remove_file(aside).map_err(|source| StoreError::Write {
            path: path.to_path_buf(),
            source,
        })?;
        return Ok(true);
    }
    // Also a file that cannot be read: aside, nobody would look for it.
    put_back(aside, path)?;
    found.map(|_| false)
}

/// Moves `aside` back to `path`. A file that has arrived there meanwhile is newer and stays; the
/// one aside is then kept as a copy beside it.
fn put_back(aside: &Path, path: &Path) -> Result<(), StoreError> {
    match io::rename_new(aside, path) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        moved => {
            return moved.map_err(|source| StoreError::Write {
                path: path.to_path_buf(),
                source,
            });
        }
    }
    let copy = io::keep_as_copy(aside, path, "other-computer")?;
    tracing::warn!(copy = %copy.display(), "a newer pensum history arrived, the one before is kept");
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use serde_json::{Value, json};

    use super::*;
    use crate::migrate::{create_writable, holds_data};
    use easy_harvest_core::pensum::{Pensum, PensumChange, Percentage};
    use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
    use easy_harvest_core::state::pensum_history::{
        CalculatedWith, ComputedCarryover, ComputedFor, PersonPensum, TypedVacation,
    };
    use easy_harvest_core::time::Date;

    fn pct(share: f64) -> Percentage {
        Percentage::new(share).unwrap()
    }

    fn date(month: u32) -> Date {
        Date::new(2026, month, 1).unwrap()
    }

    fn full_time() -> PersonPensum {
        PersonPensum {
            pensum: Pensum::constant(Percentage::FULL),
            mirrored: Percentage::FULL,
            carryover: BTreeMap::new(),
            extra_vacation: ExtraVacationDays::default(),
            typed_vacation: BTreeMap::new(),
        }
    }

    fn computed(vacation_days: f64, overtime_hours: f64) -> ComputedCarryover {
        ComputedCarryover {
            vacation_days,
            overtime_hours,
            adopted: false,
            vacation_days_per_year: None,
            stale: false,
            calculated_with: None,
        }
    }

    #[test]
    fn a_copy_of_the_history_is_kept_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(back_up(dir.path()).unwrap(), None);
        let file = dir.path().join("pensum_history.json");
        for (contents, name) in [
            ("Wheatley", "pensum_history.json.before-setup"),
            ("Wheatley", "pensum_history.json.before-setup"),
            ("GLaDOS", "pensum_history.json.before-setup-2"),
        ] {
            std::fs::write(&file, contents).unwrap();
            let copy = back_up(dir.path()).unwrap().unwrap();
            assert_eq!(copy, dir.path().join(name));
            assert_eq!(std::fs::read_to_string(copy).unwrap(), contents);
        }
        let first = dir.path().join("pensum_history.json.before-setup");
        assert_eq!(std::fs::read_to_string(first).unwrap(), "Wheatley");
    }

    #[test]
    fn only_what_was_saved_here_is_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut history = Tracked::<PensumHistory>::default();
        history.own = Some(full_time());
        assert!(take_back(dir.path(), &history).unwrap(), "nothing is there");
        history.save(dir.path()).unwrap();
        assert!(take_back(dir.path(), &history).unwrap());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        // Another computer had more, or its file is not whole yet.
        let mut other = Tracked::from((*history).clone());
        other.members.insert(7, full_time());
        other.save(dir.path()).unwrap();
        let file = dir.path().join("pensum_history.json");
        for contents in [std::fs::read_to_string(&file).unwrap(), "{".into()] {
            std::fs::write(&file, &contents).unwrap();
            assert!(!take_back(dir.path(), &history).unwrap());
            assert_eq!(std::fs::read_to_string(&file).unwrap(), contents);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    /// Between moving a file aside and putting it back the next one can arrive.
    #[test]
    fn a_file_that_is_put_back_replaces_no_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pensum_history.json");
        let aside = dir.path().join("pensum_history.json.taken-back");
        std::fs::write(&file, "GLaDOS").unwrap();
        // The second one is no text.
        for (contents, name) in [
            (&b"Wheatley"[..], "pensum_history.json.other-computer"),
            (&[0xff, 0xfe], "pensum_history.json.other-computer-2"),
        ] {
            std::fs::write(&aside, contents).unwrap();
            put_back(&aside, &file).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "GLaDOS");
            assert!(!aside.exists());
            assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), contents);
        }
    }

    /// No text at all, as from a file that is only half there.
    #[test]
    fn a_file_that_cannot_be_read_is_not_left_aside() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pensum_history.json");
        let aside = dir.path().join("pensum_history.json.taken-back");
        std::fs::write(&aside, [0xff, 0xfe]).unwrap();
        remove_or_put_back(&aside, &file, "ours").unwrap_err();
        assert_eq!(std::fs::read(&file).unwrap(), [0xff, 0xfe]);
        assert!(!aside.exists());
    }

    fn change(person: &mut PersonPensum, month: u32, share: f64) {
        let percentage = pct(share);
        person
            .pensum
            .changes
            .insert(date(month), PensumChange { percentage });
    }

    /// A folder whose file holds a full-time user and member 7.
    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let mut history = Tracked::<PensumHistory>::default();
        history.own = Some(full_time());
        history.members.insert(7, full_time());
        history.save(dir.path()).unwrap();
        dir
    }

    fn loaded(dir: &Path) -> Tracked<PensumHistory> {
        let (history, file) = load(dir);
        assert!(matches!(file, HistoryFile::Found), "{file:?}");
        history
    }

    fn write(dir: &Path, text: &str) {
        std::fs::write(dir.join(PensumHistory::FILE_NAME), text).unwrap();
    }

    fn json_in(dir: &Path) -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(PensumHistory::FILE_NAME)).unwrap()).unwrap()
    }

    #[test]
    fn found_missing_and_unusable_are_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let (history, file) = load(dir.path());
        assert!(matches!(file, HistoryFile::Missing), "{file:?}");
        assert_eq!(*history, PensumHistory::default());

        // A file that holds nobody is still a file.
        write(dir.path(), "{}");
        assert_eq!(*loaded(dir.path()), PensumHistory::default());

        write(dir.path(), "damaged");
        let (_, file) = load(dir.path());
        assert!(
            matches!(file, HistoryFile::Unusable(LoadProblem::Corrupt(_))),
            "{file:?}"
        );

        // Not text, so it cannot be read, like a file locked by a sync.
        std::fs::write(dir.path().join(PensumHistory::FILE_NAME), [0xff, 0xfe]).unwrap();
        let (_, file) = load(dir.path());
        assert!(
            matches!(file, HistoryFile::Unusable(LoadProblem::Unreadable(_))),
            "{file:?}"
        );
    }

    /// The file is whole, so it stays: a later version may allow what this one does not.
    #[test]
    fn a_file_with_a_percentage_out_of_range_is_not_used() {
        let dir = tempfile::tempdir().unwrap();
        for share in ["0", "1.5"] {
            for text in [
                format!(r#"{{"own": {{"initial": {share}, "mirrored": 1.0}}}}"#),
                format!(r#"{{"own": {{"initial": 1.0, "mirrored": {share}}}}}"#),
                format!(
                    r#"{{"members": {{"7": {{"initial": 1.0, "mirrored": 1.0,
                        "changes": {{"2026-07-01": {{"percentage": {share}}}}}}}}}}}"#
                ),
            ] {
                write(dir.path(), &text);
                let (_, file) = load(dir.path());
                assert!(
                    matches!(file, HistoryFile::Unusable(LoadProblem::Unreadable(_))),
                    "{text}: {file:?}"
                );
            }
        }
    }

    #[test]
    fn a_shortened_file_loads() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"own": {"initial": 1, "mirrored": 1,
                "carryover": {"2026": {"vacation_days": 3, "overtime_hours": 12.5}}}}"#,
        );
        let mut own = full_time();
        own.carryover.insert(2026, computed(3.0, 12.5));
        let expected = PensumHistory {
            own: Some(own),
            members: BTreeMap::new(),
        };
        assert_eq!(*loaded(dir.path()), expected);
    }

    #[test]
    fn the_vacation_days_per_year_are_saved_and_left_out_without_one() {
        let dir = folder();
        let mut history = loaded(dir.path());
        let years = &mut history.own.as_mut().unwrap().carryover;
        years.insert(2025, computed(1.0, 1.0));
        let noted = ComputedCarryover {
            vacation_days_per_year: Some(27),
            ..computed(2.0, 2.0)
        };
        years.insert(2026, noted);
        history.save(dir.path()).unwrap();
        let saved = &json_in(dir.path())["own"]["carryover"];
        assert_eq!(saved["2025"].get("vacation_days_per_year"), None);
        assert_eq!(saved["2026"]["vacation_days_per_year"], 27);
        assert_eq!(*loaded(dir.path()), *history);
    }

    #[test]
    fn extra_vacation_is_saved_with_the_person_and_left_out_without_any() {
        let dir = folder();
        let mut history = loaded(dir.path());
        let own = history.own.as_mut().unwrap();
        own.extra_vacation.add(2027, 5.0, "gift".into());
        history.save(dir.path()).unwrap();
        let saved = json_in(dir.path());
        assert_eq!(
            saved["own"]["extra_vacation"],
            json!({"next_id": 1, "years": {"2027": [{"id": 0, "days": 5.0, "note": "gift"}]}})
        );
        assert_eq!(saved["members"]["7"].get("extra_vacation"), None);
        assert_eq!(*loaded(dir.path()), *history);
    }

    fn type_days(history: &mut PensumHistory, year: i32, vacation_days: f64) {
        let typed = TypedVacation {
            vacation_days,
            holiday_hours: vacation_days * 5.04,
            overtime_hours: None,
        };
        let own = history.own.as_mut().unwrap();
        own.typed_vacation.insert(year, typed);
    }

    fn typed_in(dir: &Path) -> Vec<(i32, f64)> {
        let history = loaded(dir);
        let typed = history.own.as_ref().unwrap().typed_vacation.iter();
        typed
            .map(|(&year, typed)| (year, typed.vacation_days))
            .collect()
    }

    #[test]
    fn typed_vacation_is_saved_with_its_hours_and_left_out_without_any() {
        let dir = folder();
        let mut history = loaded(dir.path());
        assert_eq!(json_in(dir.path())["own"].get("typed_vacation"), None);
        let typed = TypedVacation {
            vacation_days: 3.0,
            holiday_hours: 15.12,
            overtime_hours: None,
        };
        let own = history.own.as_mut().unwrap();
        own.typed_vacation.insert(2026, typed);
        history.save(dir.path()).unwrap();
        let saved = json_in(dir.path());
        assert_eq!(
            saved["own"]["typed_vacation"],
            json!({"2026": {"vacation_days": 3.0, "holiday_hours": 15.12}})
        );
        assert_eq!(saved["members"]["7"].get("typed_vacation"), None);
        assert_eq!(*loaded(dir.path()), *history);
    }

    #[test]
    fn days_typed_for_two_years_in_two_sessions_are_both_kept() {
        let dir = folder();
        let (mut a, mut b) = (loaded(dir.path()), loaded(dir.path()));
        type_days(&mut a, 2026, 3.0);
        a.save(dir.path()).unwrap();
        type_days(&mut b, 2027, 2.0);
        b.save(dir.path()).unwrap();
        assert_eq!(typed_in(dir.path()), [(2026, 3.0), (2027, 2.0)]);
    }

    #[test]
    fn days_typed_there_stay_when_the_only_ones_are_deleted_here() {
        for types_first in [true, false] {
            let dir = folder();
            let mut before = loaded(dir.path());
            type_days(&mut before, 2026, 3.0);
            before.save(dir.path()).unwrap();
            let [mut deleting, mut typing] = [(); 2].map(|()| loaded(dir.path()));
            deleting.own.as_mut().unwrap().typed_vacation.clear();
            type_days(&mut typing, 2027, 2.0);
            let mut sessions = [deleting, typing];
            if types_first {
                sessions.reverse();
            }
            for mut session in sessions {
                session.save(dir.path()).unwrap();
            }
            assert_eq!(typed_in(dir.path()), [(2027, 2.0)], "{types_first}");
        }
    }

    #[test]
    fn the_last_typed_days_leave_the_file_with_their_key() {
        let dir = folder();
        let mut history = loaded(dir.path());
        type_days(&mut history, 2026, 3.0);
        history.save(dir.path()).unwrap();
        history.own.as_mut().unwrap().typed_vacation.clear();
        history.save(dir.path()).unwrap();
        assert_eq!(json_in(dir.path())["own"].get("typed_vacation"), None);
    }

    /// The extra vacation of the user and of member 7.
    fn extra_of(history: &PensumHistory) -> [&ExtraVacationDays; 2] {
        let own = history.own.as_ref().unwrap();
        [&own.extra_vacation, &history.members[&7].extra_vacation]
    }

    fn everyone(history: &mut PensumHistory) -> [&mut PersonPensum; 2] {
        let member = history.members.get_mut(&7).unwrap();
        [history.own.as_mut().unwrap(), member]
    }

    fn give(history: &mut PensumHistory, days: f64) {
        for person in everyone(history) {
            person.extra_vacation.add(2027, days, "gift".into());
        }
    }

    #[test]
    fn the_first_extra_days_of_two_sessions_are_both_kept() {
        let dir = folder();
        let (mut a, mut b) = (loaded(dir.path()), loaded(dir.path()));
        give(&mut a, 5.0);
        a.save(dir.path()).unwrap();
        give(&mut b, 2.0);
        b.save(dir.path()).unwrap();
        for extra in extra_of(&loaded(dir.path())) {
            let found: Vec<_> = extra.of_year(2027).iter().map(|e| (e.id, e.days)).collect();
            assert_eq!(found, [(0, 5.0), (1, 2.0)]);
            assert_eq!((extra.next_id, extra.total(2027)), (2, 7.0));
        }
    }

    #[test]
    fn extra_days_added_there_stay_when_the_only_ones_are_deleted_here() {
        let dir = folder();
        let mut before = loaded(dir.path());
        give(&mut before, 5.0);
        before.save(dir.path()).unwrap();
        for adds_first in [true, false] {
            write(dir.path(), &serde_json::to_string(&*before).unwrap());
            let [mut deleting, mut adding] = [(); 2].map(|()| loaded(dir.path()));
            for person in everyone(&mut deleting) {
                assert!(person.extra_vacation.remove(0));
            }
            give(&mut adding, 2.0);
            let mut sessions = [deleting, adding];
            if adds_first {
                sessions.reverse();
            }
            for mut session in sessions {
                session.save(dir.path()).unwrap();
            }
            for extra in extra_of(&loaded(dir.path())) {
                let ids: Vec<_> = extra.of_year(2027).iter().map(|e| e.id).collect();
                assert_eq!((ids, extra.total(2027)), (vec![1], 2.0), "{adds_first}");
            }
        }
    }

    /// The third computer still shows the entry whose id the second one gave to its own.
    #[test]
    fn deleting_extra_days_never_hits_the_entry_of_another_session() {
        let dir = folder();
        let mut first = loaded(dir.path());
        give(&mut first, 1.0);
        first.save(dir.path()).unwrap();
        let mut second = loaded(dir.path());
        give(&mut first, 2.0);
        first.save(dir.path()).unwrap();
        let mut third = loaded(dir.path());
        for session in [&mut first, &mut third] {
            for person in everyone(session) {
                assert!(person.extra_vacation.remove(1));
            }
        }
        first.save(dir.path()).unwrap();
        give(&mut second, 4.0);
        second.save(dir.path()).unwrap();
        third.save(dir.path()).unwrap();
        for extra in extra_of(&loaded(dir.path())) {
            let found: Vec<_> = extra.of_year(2027).iter().map(|e| (e.id, e.days)).collect();
            assert_eq!(found, [(0, 1.0), (2, 4.0)]);
        }
    }

    /// Days taken over from hours have as many digits as a number can have.
    #[test]
    fn every_number_is_read_back_as_it_was_saved() {
        let days: Vec<_> = (1..=2000).map(|n| f64::from(n) / 656.0).collect();
        let dir = tempfile::tempdir().unwrap();
        let mut history = load(dir.path()).0;
        let mut own = full_time();
        own.carryover = (1..)
            .zip(&days)
            .map(|(n, &d)| (n, computed(d, 0.0)))
            .collect();
        history.own = Some(own);
        history.save(dir.path()).unwrap();
        let read = loaded(dir.path());
        let read = read.own.as_ref().unwrap().carryover.values();
        let other = read
            .zip(&days)
            .filter(|(c, days)| c.vacation_days.to_bits() != days.to_bits());
        assert_eq!(other.count(), 0, "of {} changed", days.len());
    }

    #[test]
    fn changes_of_two_sessions_are_both_kept() {
        let dir = folder();
        let (mut a, mut b) = (loaded(dir.path()), loaded(dir.path()));
        change(a.own.as_mut().unwrap(), 7, 0.8);
        change(a.members.get_mut(&7).unwrap(), 3, 0.5);
        a.save(dir.path()).unwrap();
        change(b.own.as_mut().unwrap(), 10, 0.6);
        change(b.members.get_mut(&7).unwrap(), 4, 0.4);
        b.save(dir.path()).unwrap();

        let mut expected = PensumHistory {
            own: Some(full_time()),
            members: BTreeMap::from([(7, full_time())]),
        };
        let own = expected.own.as_mut().unwrap();
        change(own, 7, 0.8);
        change(own, 10, 0.6);
        let member = expected.members.get_mut(&7).unwrap();
        change(member, 3, 0.5);
        change(member, 4, 0.4);
        assert_eq!(*b, expected);
        assert_eq!(*loaded(dir.path()), expected);
    }

    /// One session deletes what the other one edits: the last save wins, for a change and for a
    /// whole member.
    #[test]
    fn deleted_here_and_edited_there_the_last_save_wins() {
        for deletes_first in [true, false] {
            let dir = folder();
            let mut before = loaded(dir.path());
            change(before.own.as_mut().unwrap(), 7, 0.8);
            before.save(dir.path()).unwrap();
            let [mut deleting, mut editing] = [(); 2].map(|()| loaded(dir.path()));
            let own = deleting.own.as_mut().unwrap();
            own.pensum.changes.remove(&date(7));
            deleting.members.remove(&7);
            change(editing.own.as_mut().unwrap(), 7, 0.6);
            change(editing.members.get_mut(&7).unwrap(), 9, 0.5);
            let edited = editing.clone();
            if deletes_first {
                deleting.save(dir.path()).unwrap();
                editing.save(dir.path()).unwrap();
                assert_eq!(*loaded(dir.path()), *edited);
            } else {
                editing.save(dir.path()).unwrap();
                deleting.save(dir.path()).unwrap();
                let left = loaded(dir.path());
                assert!(left.own.as_ref().unwrap().pensum.changes.is_empty());
                assert!(left.members.is_empty());
            }
        }
    }

    #[test]
    fn an_edited_start_and_its_mirror_reach_the_file_and_a_later_save_keeps_them() {
        let dir = folder();
        let (mut a, mut b) = (loaded(dir.path()), loaded(dir.path()));
        let mut edited = full_time();
        edited.pensum.initial = pct(0.8);
        edited.mirrored = pct(0.8);
        a.own = Some(edited.clone());
        a.members.insert(7, edited.clone());
        a.save(dir.path()).unwrap();
        change(b.own.as_mut().unwrap(), 7, 0.6);
        b.save(dir.path()).unwrap();

        let file = loaded(dir.path());
        assert_eq!(file.members[&7], edited);
        let own = file.own.as_ref().unwrap();
        assert_eq!((own.pensum.initial, own.mirrored), (pct(0.8), pct(0.8)));
        assert_eq!(own.pensum.at(date(8)), pct(0.6));
    }

    /// Both started without a file, so neither had seen an entry for the user.
    #[test]
    fn the_first_entries_of_two_sessions_are_joined() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (load(dir.path()).0, load(dir.path()).0);
        a.own = Some(full_time());
        change(a.own.as_mut().unwrap(), 7, 0.8);
        a.save(dir.path()).unwrap();
        b.own = Some(full_time());
        b.save(dir.path()).unwrap();
        assert_eq!(*loaded(dir.path()), *a);
    }

    #[test]
    fn a_year_two_sessions_computed_is_one_whole_result() {
        let dir = folder();
        let mut first = loaded(dir.path());
        let years = &mut first.own.as_mut().unwrap().carryover;
        years.insert(2026, computed(1.0, 1.0));
        first.save(dir.path()).unwrap();

        let (mut a, mut b) = (loaded(dir.path()), loaded(dir.path()));
        let set = |history: &mut PensumHistory, result| {
            let years = &mut history.own.as_mut().unwrap().carryover;
            years.insert(2026, result);
        };
        set(&mut a, computed(2.0, 1.0));
        a.save(dir.path()).unwrap();
        set(&mut b, computed(1.0, 5.0));
        b.save(dir.path()).unwrap();
        let left = loaded(dir.path());
        assert_eq!(
            left.own.as_ref().unwrap().carryover[&2026],
            computed(1.0, 5.0)
        );
    }

    /// The job here left that year out, because its result was typed when it began.
    #[test]
    fn a_result_deleted_there_is_not_written_back() {
        let stale = ComputedCarryover {
            stale: true,
            ..computed(1.0, 0.0)
        };
        let dir = folder();
        let mut a = loaded(dir.path());
        a.own.as_mut().unwrap().carryover = BTreeMap::from([(2025, stale.clone()), (2026, stale)]);
        a.save(dir.path()).unwrap();
        let mut b = loaded(dir.path());

        a.own.as_mut().unwrap().carryover.remove(&2025);
        a.save(dir.path()).unwrap();
        let years = &mut b.own.as_mut().unwrap().carryover;
        years.insert(2026, computed(1.0, 0.0));
        b.save(dir.path()).unwrap();
        let own = loaded(dir.path()).own.clone().unwrap();
        assert_eq!(own.carryover, BTreeMap::from([(2026, computed(1.0, 0.0))]));
    }

    /// The carryover into 2026 in the file, after a session that saw `seen` saves `mine` while the
    /// file holds `theirs`: its vacation days and whether it is stale.
    fn result_left(
        seen: (f64, bool),
        mine: (f64, bool),
        theirs: Option<(f64, bool)>,
    ) -> Option<(f64, bool)> {
        let dir = folder();
        let result = |(days, stale)| ComputedCarryover {
            stale,
            ..computed(days, 0.0)
        };
        let of = |known: Option<(f64, bool)>| {
            let mut person = full_time();
            let results = known.map(|known| (2026, result(known)));
            person.carryover.extend(results);
            PensumHistory {
                own: Some(person),
                members: BTreeMap::new(),
            }
        };
        let write_history = |history: &PensumHistory| {
            write(dir.path(), &serde_json::to_string(history).unwrap());
        };
        write_history(&of(Some(seen)));
        let mut history = loaded(dir.path());
        write_history(&of(theirs));
        *history = of(Some(mine));
        history.save(dir.path()).unwrap();
        let file = loaded(dir.path());
        let left = file.own.as_ref().unwrap().carryover.get(&2026);
        left.map(|left| (left.vacation_days, left.stale))
    }

    #[test]
    fn a_result_is_stale_until_somebody_who_knows_it_has_calculated_it() {
        let (right, stale) = (|days| (days, false), |days| (days, true));
        for (seen, mine, theirs, left) in [
            // Calculated here.
            (stale(1.0), right(2.0), Some(stale(1.0)), Some(right(2.0))),
            (stale(1.0), right(1.0), Some(stale(1.0)), Some(right(1.0))),
            (stale(1.0), right(1.0), Some(stale(6.0)), Some(right(1.0))),
            (stale(1.0), right(2.0), Some(right(3.0)), Some(right(2.0))),
            // Something happened there while it was calculated here.
            (right(1.0), right(2.0), Some(stale(1.0)), Some(stale(2.0))),
            (right(1.0), right(1.0), Some(stale(1.0)), Some(stale(1.0))),
            // Something happened here.
            (right(1.0), stale(1.0), Some(right(1.0)), Some(stale(1.0))),
            (right(1.0), stale(1.0), Some(right(3.0)), Some(stale(3.0))),
            (right(1.0), stale(1.0), Some(stale(3.0)), Some(stale(3.0))),
            (right(1.0), stale(1.0), None, None),
            // Calculated there since this session saw that it is due.
            (stale(1.0), stale(1.0), Some(right(3.0)), Some(right(3.0))),
        ] {
            let found = result_left(seen, mine, theirs);
            assert_eq!(found, left, "{seen:?} {mine:?} {theirs:?}");
        }
    }

    /// Neither session had seen a result. Without the first work day a year is calculated from
    /// 1 January, which is wrong for the first one.
    #[test]
    fn a_result_from_1_january_does_not_replace_one_of_the_first_work_year() {
        let of_day = |days, first_work_day| {
            let computed_for = ComputedFor {
                first_work_day,
                weekly_hours: 40.0,
            };
            let note = CalculatedWith {
                pensum: full_time().pensum,
                extra_days: 0.0,
                computed_for: Some(computed_for),
                adjustments: None,
                vacation_task_ids: None,
                carried: None,
            };
            ComputedCarryover {
                calculated_with: Some(note),
                ..computed(days, 0.0)
            }
        };
        let taken_over = ComputedCarryover {
            adopted: true,
            ..of_day(9.0, None)
        };
        let march = Date::new(2025, 3, 1);
        for (theirs, mine, left) in [
            (march, of_day(9.0, None), 1.0),
            (march, of_day(9.0, Date::new(2025, 1, 1)), 9.0),
            (march, taken_over, 9.0),
            (Date::new(2025, 1, 1), of_day(9.0, None), 9.0),
            (Date::new(2024, 3, 1), of_day(9.0, None), 9.0),
            (None, of_day(9.0, None), 9.0),
        ] {
            let dir = folder();
            let [mut here, mut there] = [loaded(dir.path()), loaded(dir.path())];
            let own = there.own.as_mut().unwrap();
            own.carryover.insert(2026, of_day(1.0, theirs));
            there.save(dir.path()).unwrap();
            let own = here.own.as_mut().unwrap();
            own.carryover.insert(2026, mine.clone());
            here.save(dir.path()).unwrap();
            let own = loaded(dir.path()).own.clone().unwrap();
            let found = own.carryover[&2026].vacation_days;
            assert!((found - left).abs() < 1e-9, "{theirs:?} {mine:?}: {found}");
        }
    }

    /// This session found no file and adopted the old fields; the synced file came before its save.
    #[test]
    fn a_history_that_arrives_late_is_kept() {
        let mut real = full_time();
        change(&mut real, 7, 0.8);
        real.mirrored = pct(0.9);
        real.carryover.insert(2026, computed(3.0, 12.5));

        let adopted = |vacation_days| ComputedCarryover {
            adopted: true,
            ..computed(vacation_days, 1.0)
        };
        let mut mine = full_time();
        mine.pensum.initial = pct(0.8);
        mine.mirrored = pct(0.8);
        mine.carryover = BTreeMap::from([(2025, adopted(1.5)), (2026, adopted(3.75))]);
        change(&mut mine, 10, 0.6);

        let mut expected = real.clone();
        expected.carryover.insert(2025, adopted(1.5));
        change(&mut expected, 10, 0.6);

        let of = |person: PersonPensum| PensumHistory {
            own: Some(person.clone()),
            members: BTreeMap::from([(7, person)]),
        };
        let dir = tempfile::tempdir().unwrap();
        let mut history = load(dir.path()).0;
        Tracked::from(of(real)).save(dir.path()).unwrap();
        history.own = Some(mine.clone());
        history.members.insert(7, mine);
        history.save(dir.path()).unwrap();
        assert_eq!(*history, of(expected.clone()));
        assert_eq!(*loaded(dir.path()), of(expected));
    }

    /// What was adopted became stale in the save in which the synced file came.
    #[test]
    fn a_history_that_arrives_with_a_stale_result_keeps_its_figure_and_is_stale() {
        let person = |vacation_days, stale| {
            let result = ComputedCarryover {
                stale,
                ..computed(vacation_days, 1.0)
            };
            PersonPensum {
                carryover: BTreeMap::from([(2026, result)]),
                ..full_time()
            }
        };
        let of = |person| PensumHistory {
            own: Some(person),
            members: BTreeMap::new(),
        };
        let dir = tempfile::tempdir().unwrap();
        let mut history = load(dir.path()).0;
        Tracked::from(of(person(3.0, false)))
            .save(dir.path())
            .unwrap();
        history.own = Some(person(1.5, true));
        history.save(dir.path()).unwrap();
        assert_eq!(*loaded(dir.path()), of(person(3.0, true)));
    }

    /// Test versions wrote what is due and what it was calculated with beside the results.
    #[test]
    fn a_history_with_the_fields_of_a_test_version_loads() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"own": {"initial": 1.0, "mirrored": 1.0, "recalculate_from": 2024,
                "computed_for": {"first_work_day": "2021-01-01", "weekly_hours": 41.0},
                "carryover": {"2025": {"vacation_days": 3.0, "overtime_hours": 12.5}}},
              "members": {}}"#,
        );
        let mut expected = full_time();
        expected.carryover.insert(2025, computed(3.0, 12.5));
        assert_eq!(loaded(dir.path()).own, Some(expected));
    }

    #[test]
    fn fields_of_a_newer_version_survive_a_save() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            r#"{"own": {"initial": 1.0, "mirrored": 1.0, "note": "n",
                "changes": {"2026-07-01": {"percentage": 0.8, "weekly_hours": 40.0}}},
              "from_v9": [1]}"#,
        );
        let mut history = loaded(dir.path());
        change(history.own.as_mut().unwrap(), 7, 0.6);
        change(history.own.as_mut().unwrap(), 10, 0.5);
        history.save(dir.path()).unwrap();
        let saved = json_in(dir.path());
        assert_eq!(saved["from_v9"], json!([1]));
        assert_eq!(saved["own"]["note"], "n");
        assert_eq!(
            saved["own"]["changes"],
            json!({"2026-07-01": {"percentage": 0.6, "weekly_hours": 40.0},
                   "2026-10-01": {"percentage": 0.5}})
        );
    }

    #[test]
    fn the_file_is_data_and_moves_with_the_folder() {
        let dir = folder();
        assert!(holds_data(dir.path()).unwrap());
        let target = tempfile::tempdir().unwrap();
        let _copied = create_writable(target.path())
            .unwrap()
            .add_data_files(dir.path(), target.path())
            .unwrap();
        assert_eq!(json_in(target.path()), json_in(dir.path()));
    }
}
