//! The download caches in `cache/` of the data folder: `project_assignments.json` and
//! `company_users.json`.

use std::path::Path;

use super::StoreError;
use easy_harvest_core::state::cache::{ProjectCache, UserDirectoryCache};

/// Load `cache/project_assignments.json` from `data_dir`. Returns `None` if the file is missing
/// or cannot be parsed.
pub fn load_projects(data_dir: &Path) -> Option<ProjectCache> {
    let path = data_dir.join("cache").join("project_assignments.json");
    super::io::load_json(&path).into_parts().0
}

/// Persist to `<data_dir>/cache/project_assignments.json`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save_projects(cache: &ProjectCache, data_dir: &Path) -> Result<(), StoreError> {
    let dir = data_dir.join("cache");
    super::io::create_dir(&dir)?;
    let path = dir.join("project_assignments.json");
    let json = super::io::to_json(&path, cache)?;
    super::io::atomic_write(&path, &json)
}

/// Load `cache/company_users.json` from `data_dir`. Returns `None` if the file is missing or
/// cannot be parsed.
pub fn load_user_directory(data_dir: &Path) -> Option<UserDirectoryCache> {
    let path = data_dir.join("cache").join("company_users.json");
    super::io::load_json(&path).into_parts().0
}

/// Persist to `<data_dir>/cache/company_users.json`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save_user_directory(cache: &UserDirectoryCache, data_dir: &Path) -> Result<(), StoreError> {
    let dir = data_dir.join("cache");
    super::io::create_dir(&dir)?;
    let path = dir.join("company_users.json");
    let json = super::io::to_json(&path, cache)?;
    super::io::atomic_write(&path, &json)
}

/// Remove both caches: they hold what the account that is logged out could see.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] naming the first file that exists and cannot be removed.
pub fn clear(data_dir: &Path) -> Result<(), StoreError> {
    for name in ["project_assignments.json", "company_users.json"] {
        let path = data_dir.join("cache").join(name);
        match std::fs::remove_file(&path) {
            Err(source) if source.kind() != std::io::ErrorKind::NotFound => {
                return Err(StoreError::Write { path, source });
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::state::cache::test_data::{
        assignments as dummy_assignments, users as dummy_users,
    };
    use easy_harvest_core::time::Timestamp;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_unix_seconds(seconds).unwrap()
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ProjectCache::new(dummy_assignments(), at(1_000_000));
        save_projects(&cache, dir.path()).expect("save failed");

        let loaded = load_projects(dir.path()).expect("load returned None");
        assert_eq!(loaded.assignments.len(), 1);
        assert_eq!(loaded.assignments[0].project.name, "Alpha");
        assert!(loaded.is_valid(at(1_000_000)));
    }

    #[test]
    fn test_load_returns_none_for_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(load_projects(dir.path()).is_none());
    }

    #[test]
    fn test_user_directory_cache_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = UserDirectoryCache::new(dummy_users(), at(2_000_000));
        save_user_directory(&cache, dir.path()).expect("save failed");

        let loaded = load_user_directory(dir.path()).expect("load returned None");
        assert_eq!(loaded.users.len(), 1);
        assert_eq!(loaded.users[0].email, "ada@example.com");
        assert!(loaded.is_valid(at(2_000_000)));
    }

    #[test]
    fn test_user_directory_cache_load_returns_none_for_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(load_user_directory(dir.path()).is_none());
    }
}
