//! `project_tracking_layout.json` in the data folder.

use std::path::Path;

use super::io::LoadProblem;
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::project_tracking_layout::ProjectTrackingLayout;

impl Stored for ProjectTrackingLayout {
    const FILE_NAME: &'static str = "project_tracking_layout.json";
}

/// Load the layout from `project_tracking_layout.json` in `data_dir`, or empty ones when the file is missing or
/// cannot be used; the second value says why it cannot.
pub fn load(data_dir: &Path) -> (Tracked<ProjectTrackingLayout>, Option<LoadProblem>) {
    Tracked::load(data_dir, None)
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
        Tracked::from(layout.clone()).save(dir.path()).unwrap();
        assert_eq!(*load(dir.path()).0, layout);
    }

    #[test]
    fn corrupt_file_loads_default_with_backup_and_report() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(ProjectTrackingLayout::FILE_NAME);
        std::fs::write(&path, "{not json").unwrap();
        let (layout, report) = load(dir.path());
        assert_eq!(*layout, ProjectTrackingLayout::default());
        let backup = path.with_extension("json.corrupt");
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), "{not json");
        let Some(LoadProblem::Corrupt(report)) = report else {
            panic!("expected a corrupt report");
        };
        assert_eq!(report.file, path);
        assert_eq!(report.backup, Some(backup));
    }

    #[test]
    fn missing_file_loads_default_without_report() {
        let dir = tempfile::tempdir().unwrap();
        let (layout, report) = load(dir.path());
        assert_eq!(*layout, ProjectTrackingLayout::default());
        assert!(report.is_none());
    }
}
