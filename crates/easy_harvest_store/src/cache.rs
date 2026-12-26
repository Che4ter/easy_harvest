//! The download cache in `cache/` of the data folder: `project_assignments.json`.

use std::path::Path;

use super::StoreError;
use easy_harvest_core::state::cache::ProjectCache;

/// Load `cache/project_assignments.json` from `data_dir`. Returns `None` if the file is missing
/// or cannot be parsed.
pub fn load_projects(data_dir: &Path) -> Option<ProjectCache> {
    let path = data_dir.join("cache").join("project_assignments.json");
    super::io::load_json(data_dir, &path).into_parts().0
}

/// Persist to `<data_dir>/cache/project_assignments.json`.
///
/// # Errors
///
/// - As [`super::schema::read`], and [`StoreError::NewerFolder`] when the folder has files of a newer version.
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save_projects(cache: &ProjectCache, data_dir: &Path) -> Result<(), StoreError> {
    super::schema::check(data_dir)?;
    let dir = data_dir.join("cache");
    super::io::create_dir(&dir)?;
    let path = dir.join("project_assignments.json");
    let json = super::io::to_json(&path, cache)?;
    super::schema::write_file(data_dir, &path, &json)
}

/// Remove the cache: it holds what the account that is logged out could see.
///
/// # Errors
///
/// - As [`super::schema::read`], and [`StoreError::NewerFolder`] when the folder has files of a newer version.
/// - Returns [`StoreError::Write`] if the file exists and cannot be removed.
pub fn clear(data_dir: &Path) -> Result<(), StoreError> {
    super::schema::check(data_dir)?;
    let path = data_dir.join("cache").join("project_assignments.json");
    match std::fs::remove_file(&path) {
        Err(source) if source.kind() != std::io::ErrorKind::NotFound => {
            Err(StoreError::Write { path, source })
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::state::cache::test_data::{assignments as dummy_assignments, owner};
    use easy_harvest_core::time::Timestamp;

    fn at(seconds: i64) -> Timestamp {
        Timestamp::from_unix_seconds(seconds).unwrap()
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cache = ProjectCache::new(dummy_assignments(), owner(), at(1_000_000));
        save_projects(&cache, dir.path()).expect("save failed");

        let loaded = load_projects(dir.path()).expect("load returned None");
        assert_eq!(loaded.assignments.len(), 1);
        assert_eq!(loaded.assignments[0].project.name, "Alpha");
        assert!(loaded.is_valid(&owner(), at(1_000_000)));
    }

    #[test]
    fn test_load_returns_none_for_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(load_projects(dir.path()).is_none());
    }

    /// Versions before 1.14 neither write whose list it is nor know the field.
    #[test]
    fn test_older_versions_and_this_one_read_each_others_file() {
        #[derive(serde::Deserialize)]
        struct OlderCache {
            assignments: Vec<easy_harvest_core::models::ProjectAssignment>,
            fetched_at: Timestamp,
        }

        let dir = tempfile::tempdir().expect("tempdir");
        let mut cache = ProjectCache::new(dummy_assignments(), owner(), at(1_000_000));
        save_projects(&cache, dir.path()).expect("save failed");
        let path = dir.path().join("cache").join("project_assignments.json");
        let text = std::fs::read_to_string(&path).expect("no file");
        assert!(text.contains("\"owner\""));
        let older: OlderCache =
            serde_json::from_str(&text).expect("an older version cannot read it");
        assert_eq!(older.assignments[0].project.name, "Alpha");
        assert_eq!(older.fetched_at, cache.fetched_at);

        cache.owner = None;
        save_projects(&cache, dir.path()).expect("save failed");
        let text = std::fs::read_to_string(&path).expect("no file");
        assert!(!text.contains("owner"));
        let loaded = load_projects(dir.path()).expect("load returned None");
        assert_eq!(loaded.owner, None);
        assert_eq!(loaded.assignments.len(), 1);
    }
}
