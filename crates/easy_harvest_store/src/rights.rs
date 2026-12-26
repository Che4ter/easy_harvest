//! Takes the rights of other users from files and folders the app made earlier.
//!
//! Versions before 1.14 made them with the rights the system gives by default, which on many
//! computers lets every user read them.

use std::fs::DirEntry;
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

use super::migrate::{is_of_the_system, is_own_name, is_same_folder};
use super::schema;

/// The bits a file for the user alone does not have: 0600 at most.
const NOT_IN_FILE: u32 = 0o177;
/// The bits a folder for the user alone does not have: 0700 at most.
const NOT_IN_FOLDER: u32 = 0o077;

/// The folders of the app in its data folder.
const SUBFOLDERS: [&str; 2] = ["work_days", "cache"];

/// Lets only the user into `dir`, a folder that is the app's alone, and its logs, its lock file and
/// the pointer to the data folder. A failure is logged only.
pub fn restrict_app_dir(dir: &Path) {
    let is_own = |name: &str| {
        ["easy_harvest.", "instance.lock", "bootstrap."]
            .iter()
            .any(|start| name.starts_with(start))
    };
    log_failure(dir, restrict(dir, true, is_own));
}

/// Lets only the user read the files of the app in `data_dir`, and open its folders. A failure is
/// logged only.
///
/// The user can have chosen a folder that holds other things too. Those stay as they are, and so
/// does the folder then, unless it is `default`, which is the app's alone. A subfolder that is a link
/// is left alone, with what it leads to.
pub fn restrict_data_dir(data_dir: &Path, default: &Path) {
    if let Err(e) = schema::check(data_dir) {
        tracing::info!(error = %e, "leaving the rights in the data folder");
        return;
    }
    let is_default = is_same_folder(data_dir, default);
    log_failure(data_dir, restrict(data_dir, is_default, is_own_name));
    for name in SUBFOLDERS {
        let dir = data_dir.join(name);
        if dir.is_symlink() {
            continue;
        }
        log_failure(&dir, restrict(&dir, is_default, is_own_name_below));
    }
}

/// Whether the app makes files of this `name` in one of the [`SUBFOLDERS`]: a month, the projects or
/// the company users, each with backups and temporary files.
fn is_own_name_below(name: &str) -> bool {
    let is_month = |stem: &str| {
        stem.split_once('-').is_some_and(|(year, month)| {
            let is_number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
            is_number(year) && is_number(month)
        })
    };
    name.split_once('.').is_some_and(|(stem, _)| {
        is_month(stem) || stem == "project_assignments" || stem.starts_with("company_users")
    })
}

/// Restricts the files in `dir` that `is_own` names, and `dir` itself if it `is_app_dir` or holds
/// nothing else. Goes on after a failure and returns the first one. A folder that is not there is
/// none.
fn restrict(dir: &Path, is_app_dir: bool, is_own: fn(&str) -> bool) -> io::Result<()> {
    let entries = match std::fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?.collect::<io::Result<Vec<_>>>()?,
    };
    let is_named =
        |entry: &DirEntry, is: fn(&str) -> bool| is(&entry.file_name().to_string_lossy());
    let (own, others): (Vec<_>, Vec<_>) = entries.iter().partition(|e| is_named(e, is_own));
    let mut result = Ok(());
    for entry in &own {
        // The type of a link is not that of its target, which can be anywhere.
        if entry.file_type().is_ok_and(|kind| kind.is_file()) {
            result = result.and(remove_bits(&entry.path(), NOT_IN_FILE));
        }
    }
    let is_only_own = !own.is_empty() && others.iter().all(|e| is_named(e, is_of_the_system));
    if is_app_dir || is_only_own {
        result = result.and(remove_bits(dir, NOT_IN_FOLDER));
    }
    result
}

fn remove_bits(path: &Path, bits: u32) -> io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    if permissions.mode() & bits == 0 {
        return Ok(());
    }
    permissions.set_mode(permissions.mode() & !bits);
    std::fs::set_permissions(path, permissions)
}

/// Once for each folder: a file system without rights would fail for every file at every start.
fn log_failure(dir: &Path, result: io::Result<()>) {
    if let Err(e) = result {
        tracing::warn!(path = %dir.display(), error = %e, "other users may be able to read files of the app");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// Makes `files` in a folder that everybody can read.
    fn folder(files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for file in files {
            let path = dir.path().join(file);
            let parent = path.parent().unwrap();
            std::fs::create_dir_all(parent).unwrap();
            std::fs::write(&path, "x").unwrap();
            set(&path, 0o644);
            set(parent, 0o755);
        }
        dir
    }

    fn set(path: &Path, mode: u32) {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    fn mode(path: &Path) -> u32 {
        path.metadata().unwrap().permissions().mode() & 0o777
    }

    fn no_default() -> PathBuf {
        PathBuf::from("/nonexistent/easy_harvest")
    }

    #[test]
    fn everything_of_the_app_is_for_the_user_alone() {
        let own = [
            "settings.json",
            "team_settings.json",
            "team_settings.json.corrupt-2",
            "pensum_history.json.before-setup",
            "settings.4711-1.tmp",
            "work_days/2025-01.json",
            "work_days/2025-01.json.corrupt",
            "work_days/2025-01.4711-3.tmp",
            "cache/project_assignments.json",
            "cache/company_users.json",
        ];
        let dir = folder(&own);
        std::fs::write(dir.path().join(".DS_Store"), "x").unwrap();
        restrict_data_dir(dir.path(), &no_default());
        for file in own {
            assert_eq!(mode(&dir.path().join(file)), 0o600, "{file}");
        }
        for name in ["", "work_days", "cache"] {
            assert_eq!(mode(&dir.path().join(name)), 0o700, "{name:?}");
        }
    }

    #[test]
    fn a_folder_with_other_things_keeps_its_rights_and_theirs() {
        let others = ["cake.txt", "cache/portal.png", "work_days/notes.txt"];
        let own = ["settings.json", "work_days/2025-01.json"];
        let dir = folder(&[&others[..], &own[..]].concat());
        restrict_data_dir(dir.path(), &no_default());
        for file in others {
            assert_eq!(mode(&dir.path().join(file)), 0o644, "{file}");
        }
        for name in ["", "work_days", "cache"] {
            assert_eq!(mode(&dir.path().join(name)), 0o755, "{name:?}");
        }
        for file in own {
            assert_eq!(mode(&dir.path().join(file)), 0o600, "{file}");
        }
        // Nobody chose the default folder: what else lies there came with a sync, for example.
        restrict_data_dir(dir.path(), dir.path());
        assert_eq!(mode(dir.path()), 0o700);
        assert_eq!(mode(&dir.path().join("cake.txt")), 0o644);
    }

    #[test]
    fn a_right_that_is_missing_is_not_given() {
        let dir = folder(&["settings.json"]);
        set(&dir.path().join("settings.json"), 0o444);
        restrict_data_dir(dir.path(), &no_default());
        assert_eq!(mode(&dir.path().join("settings.json")), 0o400);
    }

    #[test]
    fn the_target_of_a_link_keeps_its_rights() {
        let elsewhere = folder(&["shared.json"]);
        let shared = elsewhere.path().join("shared.json");
        let dir = folder(&["favorites.json"]);
        std::os::unix::fs::symlink(&shared, dir.path().join("settings.json")).unwrap();
        restrict_data_dir(dir.path(), &no_default());
        assert_eq!(mode(&shared), 0o644);
        assert_eq!(mode(&dir.path().join("favorites.json")), 0o600);
    }

    /// The user made the link, and what it leads to can hold other things.
    #[test]
    fn a_subfolder_that_is_a_link_leads_nowhere() {
        let elsewhere = folder(&["project_assignments.json", "cake.txt"]);
        let dir = folder(&["settings.json"]);
        std::os::unix::fs::symlink(elsewhere.path(), dir.path().join("cache")).unwrap();
        restrict_data_dir(dir.path(), dir.path());
        assert_eq!(mode(elsewhere.path()), 0o755);
        let projects = elsewhere.path().join("project_assignments.json");
        assert_eq!(mode(&projects), 0o644);
        assert_eq!(mode(&dir.path().join("settings.json")), 0o600);
    }

    #[test]
    fn a_folder_of_the_app_is_restricted_with_its_files_and_may_be_missing() {
        let own = [
            "easy_harvest.2026-12-01.log",
            "instance.lock",
            "bootstrap.json",
        ];
        let dir = folder(&own);
        restrict_app_dir(dir.path());
        assert_eq!(mode(dir.path()), 0o700);
        for file in own {
            assert_eq!(mode(&dir.path().join(file)), 0o600, "{file}");
        }
        restrict(&dir.path().join("missing"), true, |_| true).unwrap();
    }
}
