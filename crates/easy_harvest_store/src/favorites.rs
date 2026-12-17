//! `favorites.json` in the data folder.

use std::path::Path;

use super::StoreError;
use super::io::CorruptFile;
use easy_harvest_core::state::favorites::Favorites;

/// Load the favorites from `favorites.json` in `data_dir`, or the defaults when the file is
/// missing or corrupt.
///
/// The second value is the corrupt-file report when the file was corrupt.
pub fn load(data_dir: &Path) -> (Favorites, Option<CorruptFile>) {
    let path = data_dir.join("favorites.json");
    super::io::load_or_default(&path)
}

/// Persist the favorites to `favorites.json` in `data_dir`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save(favorites: &Favorites, data_dir: &Path) -> Result<(), StoreError> {
    super::io::create_dir(data_dir)?;
    let path = data_dir.join("favorites.json");
    let json = super::io::to_json(&path, favorites)?;
    super::io::atomic_write(&path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut fav = Favorites::default();
        fav.record_use(10, 200);
        fav.record_use(10, 200);
        fav.toggle_pin(11, 202);
        save(&fav, dir.path()).expect("save failed");

        // `entries` is private to core: read the loaded value through its JSON form.
        let loaded = serde_json::to_value(load(dir.path()).0).unwrap();
        let entries = loaded["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 2);
        let backend = entries.iter().find(|e| e["task_id"] == 200).unwrap();
        assert_eq!(backend["use_count"], 2);
        let dev = entries.iter().find(|e| e["task_id"] == 202).unwrap();
        assert_eq!(dev["is_pinned"], true);
    }

    #[test]
    fn test_load_returns_default_for_missing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let fav = serde_json::to_value(load(dir.path()).0).unwrap();
        assert_eq!(fav["entries"], serde_json::json!([]));
    }

    #[test]
    fn load_reports_a_corrupt_file_and_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("favorites.json");
        std::fs::write(&file, b"not json").unwrap();
        let (_, corrupt) = load(dir.path());
        assert_eq!(
            corrupt,
            Some(CorruptFile {
                file,
                backup: Some(dir.path().join("favorites.json.corrupt")),
            })
        );
    }

    #[test]
    fn load_of_a_missing_file_reports_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(load(dir.path()).1, None);
    }

    #[test]
    fn save_into_a_data_dir_that_is_a_file_is_a_write_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        std::fs::write(&data_dir, b"x").unwrap();
        let err = save(&Favorites::default(), &data_dir).unwrap_err();
        assert!(matches!(err, StoreError::Write { .. }));
        assert_eq!(err.path(), Some(data_dir.as_path()));
    }
}
