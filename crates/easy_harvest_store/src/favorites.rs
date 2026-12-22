//! `favorites.json` in the data folder.

use std::path::Path;

use super::io::LoadProblem;
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::favorites::Favorites;

impl Stored for Favorites {
    const FILE_NAME: &'static str = "favorites.json";
}

/// Load the favorites from `favorites.json` in `data_dir`, or empty ones when the file is missing or
/// cannot be used; the second value says why it cannot.
pub fn load(data_dir: &Path) -> (Tracked<Favorites>, Option<LoadProblem>) {
    Tracked::load(data_dir, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::CorruptFile;

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut fav = Favorites::default();
        fav.record_use(10, 200);
        fav.record_use(10, 200);
        fav.toggle_pin(11, 202);
        Tracked::from(fav).save(dir.path()).expect("save failed");

        // `entries` is private to core: read the loaded value through its JSON form.
        let loaded = serde_json::to_value(&*load(dir.path()).0).unwrap();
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
        let fav = serde_json::to_value(&*load(dir.path()).0).unwrap();
        assert_eq!(fav["entries"], serde_json::json!([]));
    }

    #[test]
    fn load_reports_a_corrupt_file_and_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("favorites.json");
        std::fs::write(&file, b"not json").unwrap();
        let (_, corrupt) = load(dir.path());
        let Some(LoadProblem::Corrupt(corrupt)) = corrupt else {
            panic!("expected a corrupt report");
        };
        assert_eq!(
            corrupt,
            CorruptFile {
                file,
                backup: Some(dir.path().join("favorites.json.corrupt")),
            }
        );
    }

    #[test]
    fn load_of_a_missing_file_reports_nothing() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).1.is_none());
    }

    #[test]
    fn save_into_a_data_dir_that_is_a_file_is_an_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let data_dir = dir.path().join("data");
        std::fs::write(&data_dir, b"x").unwrap();
        let err = Tracked::from(Favorites::default())
            .save(&data_dir)
            .unwrap_err();
        assert!(matches!(err, crate::StoreError::FolderMissing { .. }));
        assert_eq!(err.path(), Some(data_dir.as_path()));
    }
}
