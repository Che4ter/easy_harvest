//! `team_settings.json` in the data folder.

use std::path::{Path, PathBuf};

use super::StoreError;
use super::io::CorruptFile;
use easy_harvest_core::state::team::TeamSettings;

fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("team_settings.json")
}

/// Load the team settings from `team_settings.json` in `data_dir`, or the defaults when the
/// file is missing or corrupt.
///
/// The second value is the corrupt-file report when the file was corrupt.
pub fn load(data_dir: &Path) -> (TeamSettings, Option<CorruptFile>) {
    super::io::load_or_default(&path(data_dir))
}

/// Persist the team settings in `data_dir`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save(team_settings: &TeamSettings, data_dir: &Path) -> Result<(), StoreError> {
    super::io::create_dir(data_dir)?;
    let path = path(data_dir);
    let json = super::io::to_json(&path, team_settings)?;
    super::io::atomic_write(&path, &json)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use easy_harvest_core::holidays::YearCarryover;
    use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
    use easy_harvest_core::state::team::TeamMember;

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut ts = TeamSettings::default();
        let mut carryover = BTreeMap::new();
        carryover.insert(
            2026,
            YearCarryover {
                overtime_hours: 3.5,
                ..Default::default()
            },
        );
        ts.members.push(TeamMember {
            harvest_user_id: 42,
            display_name: "Gian Luca's Report".into(),
            work_percentage: 1.0,
            total_holiday_days_per_year: 25,
            holiday_task_ids: vec![],
            first_work_day: None,
            carryover,
            overtime_adjustments: OvertimeAdjustmentStore::default(),
        });
        save(&ts, dir.path()).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.members.len(), 1);
        assert_eq!(
            loaded.member(42).unwrap().display_name,
            "Gian Luca's Report"
        );
        assert_eq!(loaded.member(42).unwrap().overtime_carryover_for(2026), 3.5);
    }

    #[test]
    fn load_missing_file_returns_default() {
        let dir = tempfile::tempdir().unwrap();
        let ts = load(dir.path()).0;
        assert!(ts.members.is_empty());
    }
}
