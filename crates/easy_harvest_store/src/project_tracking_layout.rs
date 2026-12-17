//! `project_tracking_layout.json` in the data folder.

use std::path::Path;

use super::StoreError;
use easy_harvest_core::state::project_tracking_layout::ProjectTrackingLayout;

const FILE_NAME: &str = "project_tracking_layout.json";

/// Load the layout from `project_tracking_layout.json` in `data_dir`, or the default when the
/// file is missing or cannot be parsed.
pub fn load(data_dir: &Path) -> ProjectTrackingLayout {
    super::io::try_load_json::<ProjectTrackingLayout>(&data_dir.join(FILE_NAME)).unwrap_or_default()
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
        assert_eq!(load(dir.path()), layout);
    }

    #[test]
    fn corrupt_file_loads_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), "{not json").unwrap();
        assert_eq!(load(dir.path()), ProjectTrackingLayout::default());
    }
}
