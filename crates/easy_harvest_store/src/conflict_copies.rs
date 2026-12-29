//! Copies that a sync program has put beside a file of the app, because two computers had changed the
//! same file. The app reads only the file with the right name. Nothing is opened or changed here.

use std::fs::DirEntry;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::StoreError;
use super::files::{is_mark, is_marked_store};
use super::leftovers::is_of_month;

const JSON: &str = ".json";
/// The length of `2025-01`.
const MONTH_LENGTH: usize = 7;

/// What a look at the data folder has found.
#[derive(Debug, Default)]
pub struct Found {
    /// The copies in the folders that could be listed, sorted by name.
    pub copies: Vec<PathBuf>,
    /// A [`StoreError::Read`] with its path for each folder that could not be listed: nothing is
    /// known about the copies in it.
    pub not_listed: Vec<StoreError>,
}

/// Looks for copies in `data_dir` and in its `work_days/`, each for itself.
#[must_use]
pub fn find(data_dir: &Path) -> Found {
    let mut found = Found::default();
    match beside_stores(data_dir) {
        Ok(copies) => found.copies = copies,
        Err(e) => found.not_listed.push(e),
    }
    match copies_in(&data_dir.join("work_days"), starts_with_a_month) {
        Ok(copies) => found.copies.extend(copies),
        // Without the data folder nothing says that there are no months.
        Err(StoreError::Read { source, .. })
            if source.kind() == ErrorKind::NotFound && found.not_listed.is_empty() => {}
        Err(e) => found.not_listed.push(e),
    }
    found.copies.sort();
    found
}

/// The copies in `data_dir` itself, sorted by name.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when the folder cannot be listed.
pub(crate) fn beside_stores(data_dir: &Path) -> Result<Vec<PathBuf>, StoreError> {
    let mut copies = copies_in(data_dir, is_marked_store)?;
    copies.sort();
    Ok(copies)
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
        if is_named && is_file(&entry).map_err(not_read)? {
            found.push(entry.path());
        }
    }
    Ok(found)
}

/// Whether `entry` is a file or a link to one. A link nobody can follow counts as a file, so that
/// nothing is hidden; one that leads nowhere does not.
fn is_file(entry: &DirEntry) -> std::io::Result<bool> {
    let kind = entry.file_type()?;
    if !kind.is_symlink() {
        return Ok(kind.is_file());
    }
    Ok(match std::fs::metadata(entry.path()) {
        Ok(target) => target.is_file(),
        Err(e) => e.kind() != ErrorKind::NotFound,
    })
}

/// Whether `stem` is a month with a mark behind it: `2025-01-PC2`.
fn starts_with_a_month(stem: &str) -> bool {
    is_of_month(stem)
        && stem
            .split_at_checked(MONTH_LENGTH)
            .is_some_and(|(_, mark)| is_mark(mark))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::FILES;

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
        let found = find(dir.path());
        assert_eq!(found.copies, wanted);
        assert!(found.not_listed.is_empty(), "{found:?}");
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
        assert_eq!(find(dir.path()).copies, Vec::<PathBuf>::new());
    }

    /// The paths of the folders that could not be listed.
    fn not_listed(found: &Found) -> Vec<&Path> {
        let errors = found.not_listed.iter();
        errors.filter_map(StoreError::path).collect()
    }

    #[test]
    fn each_folder_that_cannot_be_listed_hides_only_its_own_copies() {
        let dir = tempfile::tempdir().unwrap();
        let (copy, months) = (
            dir.path().join("settings-PC2.json"),
            dir.path().join("work_days"),
        );
        std::fs::write(&copy, "cake").unwrap();
        let found = find(dir.path());
        assert_eq!(found.copies, std::slice::from_ref(&copy));
        assert!(found.not_listed.is_empty(), "missing months are none");

        std::fs::write(&months, "a file").unwrap();
        let found = find(dir.path());
        assert_eq!(found.copies, [copy]);
        assert_eq!(not_listed(&found), [months]);
    }

    /// The drive is away, so nothing says that there are no months.
    #[test]
    fn without_the_data_folder_nothing_is_known_about_the_months() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone");
        let found = find(&gone);
        assert_eq!(not_listed(&found), [gone.clone(), gone.join("work_days")]);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_counts_as_what_it_leads_to() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let link = |to: &Path, name: &str| {
            let link = dir.path().join(name);
            symlink(to, &link).unwrap();
            link
        };
        let file = dir.path().join("cake.json");
        std::fs::write(&file, "cake").unwrap();
        link(dir.path(), "settings-folder.json");
        link(&dir.path().join("gone"), "settings-gone.json");
        let to_file = link(&file, "settings-file.json");
        // Leads to itself, so nobody can tell what it is.
        let unclear = link(
            &dir.path().join("settings-unclear.json"),
            "settings-unclear.json",
        );
        assert_eq!(find(dir.path()).copies, [to_file, unclear]);
    }
}
