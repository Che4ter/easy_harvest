use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use easy_harvest_core::pensum::{Pensum, Percentage};
use easy_harvest_core::state::cache::ProjectCache;
use easy_harvest_core::state::cache::test_data::{assignments, owner};
use easy_harvest_core::state::employment::{DaysPerYear, Employment};
use easy_harvest_core::state::extra_vacation::ExtraVacationDays;
use easy_harvest_core::state::favorites::Favorites;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::project_budgets::ProjectBudgetStore;
use easy_harvest_core::state::project_tracking_layout::ProjectTrackingLayout;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::state::templates::Templates;
use easy_harvest_core::state::work_day::WorkDay;
use easy_harvest_core::time::{Date, Timestamp};

use super::*;
use crate::migrate;
use crate::persistence::WorkDayStore;
use crate::tracked::{Stored, Tracked};
use crate::{cache, leftovers, settings, token};

fn at(seconds: i64) -> Timestamp {
    Timestamp::from_unix_seconds(seconds).unwrap()
}

fn folder(schema: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), schema).unwrap();
    dir
}

fn text(dir: &Path) -> String {
    fs::read_to_string(dir.join(FILE_NAME)).unwrap()
}

/// Every file below `dir` with what it holds, and every folder.
fn contents(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.append(&mut contents(&path));
            found.insert(path, Vec::new());
        } else {
            let held = fs::read(&path).unwrap();
            found.insert(path, held);
        }
    }
    found
}

#[test]
fn a_folder_without_the_file_gets_the_number_of_this_version() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Missing);
    check(dir.path()).unwrap();
    assert_eq!(contents(dir.path()).len(), 0, "a look writes nothing");
    write(dir.path()).unwrap();
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Current);
    let written: serde_json::Value = serde_json::from_str(&text(dir.path())).unwrap();
    assert_eq!(written, serde_json::json!({"version": 1}));
}

/// A sync program can still be on its way with a higher number.
#[test]
fn without_a_number_the_file_counts_as_1_and_none_is_written() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(Employments::FILE_NAME), "{\"members\": {}}").unwrap();
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Current);
    write(dir.path()).unwrap();
    let mut facts = Tracked::<Employments>::default();
    facts.members.insert(7, chell());
    facts.save(dir.path()).unwrap();
    save::<Favorites>(dir.path()).unwrap();
    let names: Vec<_> = contents(dir.path()).into_keys().collect();
    let expected = ["employment.json", "favorites.json"].map(|name| dir.path().join(name));
    assert_eq!(names, expected);
}

/// Until the facts are there a folder without a number is one of an older version, and the next
/// start takes them over.
#[test]
fn the_number_comes_right_before_the_first_facts() {
    let dir = tempfile::tempdir().unwrap();
    save::<Favorites>(dir.path()).unwrap();
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Missing);

    // The temporary file cannot be made, so there is nothing yet that could get its name.
    let facts = dir.path().join(Employments::FILE_NAME);
    let refused = write_file(
        dir.path(),
        &dir.path().join("missing/employment.json"),
        "{}",
    );
    assert!(
        matches!(refused, Err(StoreError::Write { .. })),
        "{refused:?}"
    );
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Missing);

    // The number cannot be written, so neither are the facts.
    #[cfg(unix)]
    {
        let number = dir.path().join(FILE_NAME);
        std::os::unix::fs::symlink("nowhere", &number).unwrap();
        save::<Employments>(dir.path()).unwrap_err();
        assert!(!facts.exists());
        fs::remove_file(number).unwrap();
    };

    save::<Employments>(dir.path()).unwrap();
    assert!(facts.exists());
    assert_eq!(text(dir.path()), of_this_version(&facts).unwrap());

    // The number has come from another computer meanwhile, and is a higher one.
    let dir = folder(r#"{"version":2}"#);
    let refused = save::<Employments>(dir.path()).unwrap_err();
    assert!(matches!(refused, StoreError::NewerFolder { found: 2 }));
    assert_eq!(contents(dir.path()).len(), 1);
}

#[test]
fn a_folder_with_the_number_of_this_version_stays_as_it_is() {
    let dir = folder(r#"{"version":1}"#);
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Current);
    check(dir.path()).unwrap();
    write(dir.path()).unwrap();
    assert_eq!(text(dir.path()), r#"{"version":1}"#);
}

#[test]
fn a_lower_number_is_raised() {
    let dir = folder(r#"{"version":0}"#);
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Older(0));
    check(dir.path()).unwrap();
    raise(dir.path()).unwrap();
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Current);
}

/// Only the facts bring a number into a folder that has none.
#[test]
fn a_folder_without_a_number_is_not_raised() {
    let dir = tempfile::tempdir().unwrap();
    raise(dir.path()).unwrap();
    assert_eq!(contents(dir.path()).len(), 0);
}

#[test]
fn a_number_is_never_lowered() {
    let dir = folder(r#"{"version":2}"#);
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Newer(2));
    let writes: [Writer; 4] = [check, raise, |dir| write(dir).map(drop), replace_damaged];
    for write in writes {
        let refused = write(dir.path()).unwrap_err();
        assert!(
            matches!(refused, StoreError::NewerFolder { found: 2 }),
            "{refused:?}"
        );
        assert_eq!(text(dir.path()), r#"{"version":2}"#);
    }
}

/// Nobody is asked whether such a folder may be used all the same.
#[test]
fn every_higher_whole_number_is_of_a_newer_version() {
    for (higher, expected) in [
        ("4294967295", 4_294_967_295),
        ("4294967296", 4_294_967_296),
        ("18446744073709551615", u64::MAX),
        ("18446744073709551616", u64::MAX),
        ("1e30", u64::MAX),
    ] {
        let text_before = format!(r#"{{"version":{higher}}}"#);
        let dir = folder(&text_before);
        assert_eq!(read(dir.path()).unwrap(), FolderSchema::Newer(expected));
        let refused = replace_damaged(dir.path()).unwrap_err();
        assert!(
            matches!(refused, StoreError::NewerFolder { found } if found == expected),
            "{higher}: {refused:?}"
        );
        assert_eq!(text(dir.path()), text_before);
    }
}

/// The file of another program can have this name. Its copy is whole.
#[test]
fn a_file_that_is_too_large_for_a_number_is_damaged() {
    let large = format!(r#"{{"version":1,"cake":"{}"}}"#, "a lie ".repeat(2_000));
    let dir = folder(&large);
    let refused = check(dir.path()).unwrap_err();
    assert!(
        matches!(refused, StoreError::NotUnderstood { .. }),
        "{refused:?}"
    );
    replace_damaged(dir.path()).unwrap();
    let copy = dir.path().join("schema.json.corrupt");
    assert_eq!(fs::read_to_string(copy).unwrap(), large);
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Current);
}

#[test]
fn a_damaged_file_that_is_too_large_for_a_copy_stays() {
    let dir = folder("");
    let file = fs::File::create(dir.path().join(FILE_NAME)).unwrap();
    file.set_len(MAX_COPIED + 1).unwrap();
    let refused = replace_damaged(dir.path()).unwrap_err();
    assert!(
        matches!(refused, StoreError::NoBackup { .. }),
        "{refused:?}"
    );
    assert_eq!(file.metadata().unwrap().len(), MAX_COPIED + 1);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

/// Writing the temporary file takes a while, longest while a sync program is busy.
#[test]
fn a_number_that_arrives_during_a_write_stops_it() {
    let dir = folder(r#"{"version":1}"#);
    let file = dir.path().join("favorites.json");
    fs::write(&file, "GLaDOS").unwrap();
    let paths = [
        file.clone(),
        #[cfg(unix)]
        {
            let link = dir.path().join("templates.json");
            std::os::unix::fs::symlink(&file, &link).unwrap();
            link
        },
    ];
    for path in paths {
        fs::write(dir.path().join(FILE_NAME), r#"{"version":1}"#).unwrap();
        let count = contents(dir.path()).len();
        let refused = write_file_if(&path, "Wheatley", &|| {
            let files = contents(dir.path()).len();
            assert_eq!(files, count + 1, "the temporary file is ready");
            fs::write(dir.path().join(FILE_NAME), r#"{"version":2}"#).unwrap();
            check(dir.path())
        });
        assert!(
            matches!(refused, Err(StoreError::NewerFolder { found: 2 })),
            "{refused:?}"
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), "GLaDOS");
        assert_eq!(contents(dir.path()).len(), count, "no file is left");
    }
}

/// The file was only half there when the user was asked.
#[test]
fn a_number_that_has_become_whole_is_not_replaced() {
    for (arrived, is_newer) in [(r#"{"version":2}"#, true), (r#"{"version":1}"#, false)] {
        let dir = folder(arrived);
        let result = replace(dir.path(), &dir.path().join(FILE_NAME), b"{");
        match result {
            Err(StoreError::NewerFolder { found: 2 }) if is_newer => {}
            Ok(()) if !is_newer => {}
            other => panic!("{arrived}: {other:?}"),
        }
        assert_eq!(text(dir.path()), arrived);
        assert_eq!(contents(dir.path()).len(), 1, "no file is left");
    }
}

#[test]
fn a_field_of_a_newer_version_in_schema_json_stays() {
    let dir = folder(r#"{"cake":{"is_a_lie":true},"version":0}"#);
    write(dir.path()).unwrap();
    let written: serde_json::Value = serde_json::from_str(&text(dir.path())).unwrap();
    let expected = serde_json::json!({"cake": {"is_a_lie": true}, "version": 1});
    assert_eq!(written, expected);
}

/// Damaged, or whole without a number: only the user can say that the folder is one of this app.
#[test]
fn a_damaged_number_is_replaced_only_when_asked() {
    for damaged in [
        "",
        "{",
        "{}",
        "[]",
        "2",
        r#"{"version":"2"}"#,
        r#"{"version":-1}"#,
        r#"{"version":1.5}"#,
        r#"{"version":0.5}"#,
    ] {
        let dir = folder(damaged);
        for refused in [
            read(dir.path()).map(drop),
            check(dir.path()),
            write(dir.path()).map(drop),
        ] {
            let refused = refused.unwrap_err();
            assert!(
                matches!(refused, StoreError::NotUnderstood { .. }),
                "{damaged}: {refused:?}"
            );
        }
        assert_eq!(text(dir.path()), damaged);

        replace_damaged(dir.path()).unwrap();
        let copy = dir.path().join("schema.json.corrupt");
        assert_eq!(fs::read_to_string(copy).unwrap(), damaged);
        assert_eq!(read(dir.path()).unwrap(), FolderSchema::Current);
    }
}

/// Cut off in the middle of a letter.
#[test]
fn a_number_in_a_file_that_is_no_text_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join(FILE_NAME), [b'{', 0xc3]).unwrap();
    let refused = read(dir.path()).unwrap_err();
    assert!(matches!(refused, StoreError::NotUnderstood { .. }));
    replace_damaged(dir.path()).unwrap();
    assert_eq!(read(dir.path()).unwrap(), FolderSchema::Current);
}

/// A sync program that has the file open is no folder without a number. A folder in the place of
/// the file cannot be read on any system.
#[test]
fn a_number_that_cannot_be_read_stops_each_write() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(FILE_NAME)).unwrap();
    let before = contents(dir.path());
    let writes: [Writer; 5] = [
        |dir| read(dir).map(drop),
        check,
        |dir| write(dir).map(drop),
        replace_damaged,
        save::<Favorites>,
    ];
    for write in writes {
        let refused = write(dir.path()).unwrap_err();
        assert!(matches!(refused, StoreError::Read { .. }), "{refused:?}");
        assert_eq!(contents(dir.path()), before);
    }
}

fn save<T: Stored>(dir: &Path) -> Result<(), StoreError> {
    Tracked::<T>::default().save(dir).map(drop)
}

fn chell() -> Employment {
    Employment {
        first_work_day: None,
        pensum: Pensum::constant(Percentage::FULL),
        vacation_days_per_year: DaysPerYear::constant(25),
        extra_vacation: ExtraVacationDays::default(),
        figures: BTreeMap::new(),
    }
}

fn day() -> WorkDay {
    WorkDay::new(Date::new(2026, 12, 24).unwrap())
}

fn work_days() -> WorkDayStore {
    let mut month = WorkDayStore::empty(2026, 12);
    month.set(day());
    month
}

fn projects() -> ProjectCache {
    ProjectCache::new(assignments(), owner(), at(0))
}

/// All files of a folder that is in use, some of them damaged, and what older versions left.
fn in_use() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path();
    for save in [
        save::<Favorites>,
        save::<Templates>,
        save::<OvertimeAdjustmentStore>,
        save::<ProjectBudgetStore>,
        save::<ProjectTrackingLayout>,
        save::<TeamSettings>,
        save::<Employments>,
    ] {
        save(path).unwrap();
    }
    let mut own = settings::defaults();
    own.data_dir = path.to_path_buf();
    settings::save(&own).unwrap();
    work_days().save(path).unwrap();
    cache::save_projects(&projects(), path).unwrap();
    for (name, held) in [
        ("harvest_token", "GLaDOS"),
        ("cache/company_users.json", "[]"),
        ("settings.4711-1.tmp", ""),
        ("work_days/2026-11.json", "{"),
    ] {
        fs::write(path.join(name), held).unwrap();
    }
    dir
}

type Writer = fn(&Path) -> Result<(), StoreError>;

/// Each way to write into the folder that can say why it did not.
const WRITERS: [(&str, Writer); 18] = [
    ("favorites", save::<Favorites>),
    ("templates", save::<Templates>),
    ("corrections", save::<OvertimeAdjustmentStore>),
    ("budgets", save::<ProjectBudgetStore>),
    ("layout", save::<ProjectTrackingLayout>),
    ("team", save::<TeamSettings>),
    ("facts", save::<Employments>),
    ("settings", |dir| {
        let (mut own, _) = settings::load_checked(dir);
        let mut seen = settings::seen_in_file(&own);
        settings::save_changes(&mut own, &mut seen).map(drop)
    }),
    ("all settings", |dir| {
        settings::save(&settings::load_checked(dir).0)
    }),
    ("work days", |dir| work_days().save(dir)),
    ("a month that is damaged", |dir| {
        WorkDayStore::load(dir, 2026, 11).0.save(dir)
    }),
    ("projects", |dir| cache::save_projects(&projects(), dir)),
    ("projects of a log out", cache::clear),
    ("copy of the facts", |dir| {
        employment::back_up(dir).map(drop)
    }),
    ("a folder to move into", |dir| {
        migrate::create_writable(dir).map(drop)
    }),
    ("copies out of it", |dir| {
        let new = tempfile::tempdir().unwrap();
        let copied = migrate::create_writable(new.path())?;
        let result = copied.add_data_files(dir, new.path());
        assert_eq!(contents(new.path()).len(), 0, "nothing is copied");
        result.map(drop).map_err(|mut errors| errors.remove(0))
    }),
    ("copies into it", |dir| {
        let old = tempfile::tempdir().unwrap();
        save::<Favorites>(old.path())?;
        let result = migrate::Copied::default().add_data_files(old.path(), dir);
        result.map(drop).map_err(|mut errors| errors.remove(0))
    }),
    ("the number", raise),
];

#[test]
fn every_way_to_write_refuses_a_newer_folder() {
    let dir = in_use();
    fs::write(dir.path().join(FILE_NAME), r#"{"version":2}"#).unwrap();
    let before = contents(dir.path());
    for (name, write) in WRITERS {
        let refused = write(dir.path()).expect_err(name);
        assert!(
            matches!(refused, StoreError::NewerFolder { found: 2 }),
            "{name}: {refused:?}"
        );
        assert_eq!(contents(dir.path()), before, "{name}");
    }
}

/// Those that go on without what they could not do.
#[test]
fn every_way_to_tidy_up_leaves_a_newer_folder_alone() {
    let dir = in_use();
    fs::write(dir.path().join(FILE_NAME), r#"{"version":2}"#).unwrap();
    // Damaged too: loading it would keep a copy.
    fs::write(dir.path().join("favorites.json"), "{").unwrap();
    let before = contents(dir.path());
    let (_, problem) = Tracked::<Favorites>::load(dir.path());
    let corrupt = problem.unwrap().into_corrupt().unwrap();
    assert_eq!(corrupt.backup, None);
    leftovers::remove_company_users(dir.path());
    leftovers::remove_stale_temp_files(dir.path(), at(9_000_000_000));

    let store = token::fake::MemoryStore::default();
    let loaded = token::load(&store, dir.path());
    assert_eq!(loaded.problems.len(), 1, "{:?}", loaded.problems);
    let own = loaded.token.unwrap();
    for refused in [
        token::save(&store, &own, dir.path()),
        token::clear(&store, dir.path()),
    ] {
        let refused = refused.unwrap_err();
        assert!(
            matches!(refused, token::TokenStoreError::LegacyFileNotRemoved(..)),
            "{refused:?}"
        );
    }
    assert_eq!(contents(dir.path()), before);
}

#[cfg(unix)]
#[test]
fn the_rights_in_a_newer_folder_stay() {
    use std::os::unix::fs::PermissionsExt as _;

    let dir = folder(r#"{"version":2}"#);
    let file = dir.path().join(FILE_NAME);
    let rights = || fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    crate::rights::restrict_data_dir(dir.path(), dir.path());
    assert_eq!(rights(), 0o644);
    fs::write(&file, r#"{"version":1}"#).unwrap();
    crate::rights::restrict_data_dir(dir.path(), dir.path());
    assert_eq!(rights(), 0o600);
}

/// The first file of a new folder: an app that is too old must not take the rest for its own.
#[test]
fn a_copy_of_a_folder_begins_with_the_number() {
    assert_eq!(crate::files::FILES.first(), Some(&FILE_NAME));
    let old = in_use();
    fs::remove_file(old.path().join("work_days/2026-11.json")).unwrap();
    write(old.path()).unwrap();
    let new = tempfile::tempdir().unwrap();
    let copied = migrate::create_writable(new.path()).unwrap();
    drop(copied.add_data_files(old.path(), new.path()).unwrap());
    assert_eq!(read(new.path()).unwrap(), FolderSchema::Current);
}

/// The facts are taken over there, or a higher number is still on its way to the old folder.
#[test]
fn a_copy_of_a_folder_without_a_number_has_none_either() {
    for save in [save::<Favorites>, save::<Employments>] {
        let old = tempfile::tempdir().unwrap();
        save(old.path()).unwrap();
        let number = old.path().join(FILE_NAME);
        if number.exists() {
            fs::remove_file(number).unwrap();
        }
        let new = tempfile::tempdir().unwrap();
        let target = new.path().join("lab");
        let copied = migrate::create_writable(&target).unwrap();
        let copied = copied.add_data_files(old.path(), &target).unwrap();
        assert!(!target.join(FILE_NAME).exists());
        assert_eq!(read(&target).unwrap(), read(old.path()).unwrap());
        assert!(copied.undo());
        assert!(!target.exists());
    }
}

/// Another computer has used the new folder before the move was given up.
#[test]
fn a_move_that_is_taken_back_leaves_the_number_of_another_computer() {
    let old = tempfile::tempdir().unwrap();
    save::<Favorites>(old.path()).unwrap();
    for has_number in [false, true] {
        if has_number {
            write(old.path()).unwrap();
        }
        let new = tempfile::tempdir().unwrap();
        let copied = migrate::create_writable(new.path()).unwrap();
        let copied = copied.add_data_files(old.path(), new.path()).unwrap();
        fs::write(new.path().join(FILE_NAME), r#"{"version":2}"#).unwrap();
        assert!(!copied.undo(), "the copies are left");
        assert_eq!(text(new.path()), r#"{"version":2}"#);
        assert!(new.path().join("favorites.json").exists());
    }
}

/// The files under the number of a newer version may be its own by now.
#[test]
fn a_move_that_is_taken_back_removes_nothing_from_a_folder_of_a_newer_version() {
    let old = in_use();
    write(old.path()).unwrap();
    // No text either: nobody can tell whose it is.
    for theirs in [&br#"{"version":2}"#[..], &[0xff, 0xfe]] {
        let new = tempfile::tempdir().unwrap();
        let copied = migrate::create_writable(new.path()).unwrap();
        let copied = copied.add_data_files(old.path(), new.path()).unwrap();
        fs::write(new.path().join(FILE_NAME), theirs).unwrap();
        let before = contents(new.path());
        assert!(before.len() > 1, "{before:?}");
        copied.undo();
        assert_eq!(contents(new.path()), before);
    }
}
