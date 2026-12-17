//! `project_tracking_layout.json` in the data folder.

use std::path::Path;

use super::StoreError;
use easy_harvest_core::state::project_tracking_layout::ProjectTrackingLayout;

const FILE_NAME: &str = "project_tracking_layout.json";

/// Load the layout from `project_tracking_layout.json` in `data_dir`, or the default when the
/// file is missing or cannot be parsed.
///
/// The second value is the corrupt-file report when the file was corrupt; the
/// file is then backed up to `project_tracking_layout.json.corrupt`.
pub fn load(data_dir: &Path) -> (ProjectTrackingLayout, Option<super::io::CorruptFile>) {
    let (layout, corrupt) =
        super::io::load_json::<ProjectTrackingLayout>(&data_dir.join(FILE_NAME)).into_parts();
    (layout.unwrap_or_default(), corrupt)
}

/// Persist the layout to `project_tracking_layout.json` in `data_dir`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save(layout: &ProjectTrackingLayout, data_dir: &Path) -> Result<(), StoreError> {
    super::io::create_dir(data_dir)?;
    let path = data_dir.join(FILE_NAME);
    let json = super::io::to_json(&path, layout)?;
    super::io::atomic_write(&path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::state::project_tracking_layout::CardKey::{Harvest as H, Manual as M};

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ProjectTrackingLayout {
            order: vec![M(2), H(1)],
            hidden: vec![H(1)],
        };
        save(&layout, dir.path()).unwrap();
        assert_eq!(load(dir.path()).0, layout);
    }

    #[test]
    fn corrupt_file_loads_default_with_backup_and_report() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(FILE_NAME);
        std::fs::write(&path, "{not json").unwrap();
        let (layout, report) = load(dir.path());
        assert_eq!(layout, ProjectTrackingLayout::default());
        let backup = path.with_extension("json.corrupt");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "{not json");
        let report = report.unwrap();
        assert_eq!(report.file, path);
        assert_eq!(report.backup, Some(backup));
    }

    #[test]
    fn missing_file_loads_default_without_report() {
        let dir = tempfile::tempdir().unwrap();
        let (layout, report) = load(dir.path());
        assert_eq!(layout, ProjectTrackingLayout::default());
        assert!(report.is_none());
    }
}
