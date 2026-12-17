//! Copying the data files when the data folder changes.

use std::path::Path;

use super::StoreError;

/// Copy all known data files from `old_dir` to `new_dir`.
///
/// This makes a folder change non-destructive. Files that do not exist in the
/// old location are skipped silently. Existing files in `new_dir` are
/// overwritten so the old data always wins.
///
/// Returns one error per data file or `work_days/` entry that could not be
/// copied, so the caller can surface them to the user. The `cache/` folder is
/// copied best-effort: a failed copy there is not reported, since the cache is
/// refilled on the next API call. If `new_dir` cannot be created, the result
/// is that single error and nothing is copied.
pub fn migrate_data_files(old_dir: &Path, new_dir: &Path) -> Vec<StoreError> {
    let mut errors: Vec<StoreError> = Vec::new();

    // Ensure the destination exists before attempting any copies.
    if let Err(e) = super::io::create_dir(new_dir) {
        errors.push(e);
        return errors;
    }

    let files = [
        "favorites.json",
        "templates.json",
        "overtime_adjustments.json",
        "project_budgets.json",
        "team_settings.json",
        "project_tracking_layout.json",
    ];
    for name in &files {
        let src = old_dir.join(name);
        let dst = new_dir.join(name);
        if src.exists()
            && let Err(source) = std::fs::copy(&src, &dst)
        {
            errors.push(StoreError::Copy {
                from: src,
                to: dst,
                source,
            });
        }
    }

    // Copy the work_days/ directory recursively.
    let src_wd = old_dir.join("work_days");
    if src_wd.is_dir() {
        let dst_wd = new_dir.join("work_days");
        if let Err(e) = super::io::create_dir(&dst_wd) {
            errors.push(e);
        } else if let Ok(entries) = std::fs::read_dir(&src_wd) {
            for entry in entries.flatten() {
                let src_file = entry.path();
                if src_file.is_file()
                    && let Some(name) = src_file.file_name()
                {
                    let dst_file = dst_wd.join(name);
                    if let Err(source) = std::fs::copy(&src_file, &dst_file) {
                        errors.push(StoreError::Copy {
                            from: src_file,
                            to: dst_file,
                            source,
                        });
                    }
                }
            }
        }
    }

    // Copy the cache/ directory — best-effort, not reported as error since it
    // is just a download cache that will be refreshed on next API call.
    let src_cache = old_dir.join("cache");
    if src_cache.is_dir() {
        let dst_cache = new_dir.join("cache");
        if std::fs::create_dir_all(&dst_cache).is_ok()
            && let Ok(entries) = std::fs::read_dir(&src_cache)
        {
            for entry in entries.flatten() {
                let src_file = entry.path();
                if src_file.is_file()
                    && let Some(name) = src_file.file_name()
                {
                    #[expect(
                        clippy::let_underscore_must_use,
                        reason = "the cache is downloaded again on the next API call"
                    )]
                    let _ = std::fs::copy(&src_file, dst_cache.join(name));
                }
            }
        }
    }

    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_the_project_tracking_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let new = tmp.path().join("new");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("project_tracking_layout.json"), "{\"order\":[]}").unwrap();
        assert!(migrate_data_files(&old, &new).is_empty());
        assert_eq!(
            std::fs::read_to_string(new.join("project_tracking_layout.json")).unwrap(),
            "{\"order\":[]}"
        );
    }
}
