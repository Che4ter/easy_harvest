//! Copies that a sync program has put beside a file of the app, because two computers had changed the
//! same file. The app reads only the file with the right name. Nothing is opened or changed here.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::StoreError;
use super::files::FILES;
use super::leftovers::is_of_month;

const JSON: &str = ".json";
/// The length of `2025-01`.
const MONTH_LENGTH: usize = 7;

/// The copies in `data_dir` and in its `work_days/`, sorted by name.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when one of the two folders cannot be listed. A missing
///   `work_days/` holds no copy.
pub fn find(data_dir: &Path) -> Result<Vec<PathBuf>, StoreError> {
    let mut found = copies_in(data_dir, starts_with_a_store)?;
    match copies_in(&data_dir.join("work_days"), starts_with_a_month) {
        Ok(months) => found.extend(months),
        Err(StoreError::Read { source, .. }) if source.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    found.sort();
    Ok(found)
}

/// The files in `dir` that `is_copy` names by their name without `.json`.
fn copies_in(dir: &Path, is_copy: fn(&str) -> bool) -> Result<Vec<PathBuf>, StoreError> {
    let not_read = |source| StoreError::Read {
        path: dir.to_path_buf(),
        source,
    };
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(not_read)? {
        let entry = entry.map_err(not_read)?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        let is_named = name
            .split_at_checked(name.len().saturating_sub(JSON.len()))
            .is_some_and(|(stem, end)| end.eq_ignore_ascii_case(JSON) && is_copy(stem));
        // A folder is no copy of a file.
        if is_named && !entry.file_type().map_err(not_read)?.is_dir() {
            found.push(entry.path());
        }
    }
    Ok(found)
}

/// Whether `stem` is the name of a store with a mark behind it.
fn starts_with_a_store(stem: &str) -> bool {
    let mut stores = FILES.iter().filter_map(|file| file.strip_suffix(JSON));
    stores.any(|store| {
        stem.split_at_checked(store.len())
            .is_some_and(|(start, mark)| start.eq_ignore_ascii_case(store) && is_mark(mark))
    })
}

/// Whether `stem` is a month with a mark behind it: `2025-01-PC2`.
fn starts_with_a_month(stem: &str) -> bool {
    is_of_month(stem)
        && stem
            .split_at_checked(MONTH_LENGTH)
            .is_some_and(|(_, mark)| is_mark(mark))
}

/// Whether `rest` is what a sync program puts behind a name. Every one of them begins it with a
/// space or a sign, so `settings2` is another name.
fn is_mark(rest: &str) -> bool {
    rest.chars()
        .next()
        .is_some_and(|first| !first.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the sync programs make of `stem.json`.
    fn copies_of(stem: &str) -> Vec<String> {
        [
            "-PC2",
            "-MacBook Pro von Chell",
            " (Chell's conflicted copy 2026-12-27)",
            " (Chells-PC in Konflikt stehende Kopie 2026-12-27)",
            " (conflicted copy 2026-12-27 101500)",
            "_conflict-20261227-101500",
            ".sync-conflict-20261227-101500-KMQQN77",
            " 2",
            " (1)",
            "(1)",
            "_PC2_Dec-27-1015-2026_Conflict",
            ".Conflict",
            " [conflicted]",
        ]
        .map(|mark| format!("{stem}{mark}.json"))
        .to_vec()
    }

    #[test]
    fn a_copy_of_each_program_is_found_and_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let months = dir.path().join("work_days");
        std::fs::create_dir(&months).unwrap();
        let mut wanted: Vec<PathBuf> = FILES
            .iter()
            .filter_map(|file| file.strip_suffix(".json"))
            .flat_map(copies_of)
            .chain(["Settings (Case Conflict).JSON".to_owned()])
            .map(|name| dir.path().join(name))
            .collect();
        wanted.extend(copies_of("2025-01").iter().map(|name| months.join(name)));
        for file in &wanted {
            std::fs::write(file, "cake").unwrap();
        }
        wanted.sort();
        assert_eq!(find(dir.path()).unwrap(), wanted);
        for file in &wanted {
            assert_eq!(std::fs::read_to_string(file).unwrap(), "cake");
        }
    }

    #[test]
    fn what_the_app_or_somebody_else_makes_is_no_copy() {
        let dir = tempfile::tempdir().unwrap();
        let months = dir.path().join("work_days");
        std::fs::create_dir_all(dir.path().join("settings-old.json")).unwrap();
        std::fs::create_dir(&months).unwrap();
        for file in FILES {
            for end in ["", ".corrupt", ".corrupt-2", ".before-setup", ".nextcloud"] {
                std::fs::write(dir.path().join(format!("{file}{end}")), "").unwrap();
            }
        }
        for name in [
            "settings.4711-3.tmp",
            "settings2.json",
            "cake.json",
            "2025-01-PC2.json",
            "sett\u{ef}ngs-PC2.json",
        ] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        for name in [
            "2025-01.json",
            "2025-01.json.corrupt",
            "2025-01-PC2.4711-3.tmp",
            "2025-012.json",
            "2025-cake.json",
            "settings-PC2.json",
        ] {
            std::fs::write(months.join(name), "").unwrap();
        }
        assert_eq!(find(dir.path()).unwrap(), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_folder_that_cannot_be_listed_is_an_error_and_missing_months_are_none() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(find(dir.path()).unwrap(), Vec::<PathBuf>::new());
        let not_read = |found| matches!(found, Err(StoreError::Read { .. }));
        assert!(not_read(find(&dir.path().join("gone"))));
        std::fs::write(dir.path().join("work_days"), "a file").unwrap();
        assert!(not_read(find(dir.path())));
    }
}
