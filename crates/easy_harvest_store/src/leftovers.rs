//! Files nobody needs any more.
//!
//! The list of company users that versions before 1.14 kept, and the temporary files of saves that
//! never finished: the process was killed between creating the file and renaming it, or a version
//! before 1.14 could not write it.

use std::path::Path;

use super::files::{FILES, is_marked_store};
use super::schema;
use easy_harvest_core::time::Timestamp;

/// The age from which a temporary file is left over. A save takes moments, but another computer
/// can be the one writing, and its clock and the sync both run late.
const LEFT_OVER_SECONDS: i64 = 24 * 60 * 60;

/// Remove the temporary files in `data_dir` that no running save can still need at `now`. Best
/// effort: they take space and nothing else.
pub fn remove_stale_temp_files(data_dir: &Path, now: Timestamp) {
    if let Err(e) = schema::check(data_dir) {
        tracing::info!(error = %e, "leaving the temporary files");
        return;
    }
    for dir in [
        data_dir.to_path_buf(),
        data_dir.join("work_days"),
        data_dir.join("cache"),
    ] {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .ok()
                .filter(std::fs::Metadata::is_file)
                .and_then(|m| m.modified().ok())
                .is_some_and(|at| {
                    now.seconds_since(Timestamp::from_system_time(at)) > LEFT_OVER_SECONDS
                });
            if old
                && is_temp_name(&entry.file_name().to_string_lossy())
                && let Err(e) = std::fs::remove_file(entry.path())
            {
                tracing::warn!(path = %entry.path().display(), error = %e, "could not remove a temporary file");
            }
        }
    }
}

/// Remove the lists of company users that versions before 1.14 write to `cache/`. Best effort.
///
/// Names and e-mail addresses do not belong into a folder that may be synced. The backup of a
/// damaged list and the copy a sync program makes of a conflict start with the same name.
pub fn remove_company_users(data_dir: &Path) {
    if let Err(e) = schema::check(data_dir) {
        tracing::info!(error = %e, "leaving the lists of company users");
        return;
    }
    let Ok(entries) = std::fs::read_dir(data_dir.join("cache")) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // A temporary file may belong to a save of another computer; it goes when it is old.
        if name.starts_with("company_users")
            && !name.ends_with(".tmp")
            && let Err(e) = std::fs::remove_file(entry.path())
        {
            tracing::warn!(path = %entry.path().display(), error = %e, "could not remove a list of company users");
        }
    }
}

/// Whether `name` is one the atomic write, the copy of a folder or the check of one makes:
/// `<store>.<numbers>.tmp`. Also of a backup or of the copy a sync program made of a store or a month:
/// `2025-01.json.4711-3.tmp`, `settings-PC2.4711-3.tmp`.
pub(crate) fn is_temp_name(name: &str) -> bool {
    let numbers = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    // The process id and the counter. Many a file of somebody else begins like a store, so its
    // number has to look like one of the app: not `Templates (old).2024.tmp`.
    let is_own_count = |s: &str| {
        s.split_once('-').is_some_and(|(id, n)| {
            [id, n]
                .iter()
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        })
    };
    let known = |s: &str| {
        numbers(s)
            || matches!(s, "project_assignments" | "company_users" | "write-test")
            || FILES
                .iter()
                .any(|file| file.strip_suffix(".json") == Some(s))
            || is_of_month(s)
    };
    name.strip_suffix(".tmp")
        .and_then(|rest| rest.rsplit_once('.'))
        .is_some_and(|(store, count)| {
            (known(store) && numbers(count)) || (is_marked_store(store) && is_own_count(count))
        })
}

/// Whether `name` starts with a month: `2025-01`.
pub(crate) fn is_of_month(name: &str) -> bool {
    let mut bytes = name.bytes();
    let is_month = (0..7).all(|at| {
        bytes.next().is_some_and(|byte| match at {
            4 => byte == b'-',
            _ => byte.is_ascii_digit(),
        })
    });
    is_month && bytes.next().is_none_or(|byte| !byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_old_temporary_files_of_the_app_are_removed() {
        let dir = tempfile::tempdir().unwrap();
        let months = dir.path().join("work_days");
        std::fs::create_dir(&months).unwrap();
        let temp = [
            dir.path().join("settings.0.tmp"),
            dir.path().join("employment.0.tmp"),
            dir.path().join("settings-PC2.4711-3.tmp"),
            dir.path().join("team_settings (1).4711-3.tmp"),
            months.join("2025-01.4711-3.tmp"),
            months.join("2025-01-PC2.4711-3.tmp"),
            months.join("2025-01.json.4711-3.tmp"),
            dir.path().join("write-test.4711.tmp"),
        ];
        let kept = [
            dir.path().join("settings.json"),
            dir.path().join("report.1.tmp"),
            dir.path().join("report-PC2.1.tmp"),
            dir.path().join("report-PC2.4711-3.tmp"),
            dir.path().join("Templates (old).2024.tmp"),
            dir.path().join("settings-PC2.4711-.tmp"),
            dir.path().join("settings2.1.tmp"),
            dir.path().join("2025-cake.1.tmp"),
            dir.path().join("2025-01.cake.tmp"),
        ];
        for file in temp.iter().chain(&kept) {
            std::fs::write(file, "x").unwrap();
        }
        let written = std::fs::metadata(&temp[0]).unwrap().modified().unwrap();
        let written = Timestamp::from_system_time(written);
        let later = |seconds: i64| {
            let epoch = Timestamp::from_unix_seconds(0).unwrap();
            Timestamp::from_unix_seconds(written.seconds_since(epoch) + seconds).unwrap()
        };

        remove_stale_temp_files(dir.path(), later(60));
        assert!(temp.iter().all(|file| file.exists()));
        remove_stale_temp_files(dir.path(), later(LEFT_OVER_SECONDS + 60));
        assert!(!temp.iter().any(|file| file.exists()));
        assert!(kept.iter().all(|file| file.exists()));
    }
}
