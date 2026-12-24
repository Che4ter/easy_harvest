//! `team_settings.json` in the data folder.

use std::path::Path;

use super::io::LoadProblem;
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::team::TeamSettings;

impl Stored for TeamSettings {
    const FILE_NAME: &'static str = "team_settings.json";
}

/// Load the team settings from `team_settings.json` in `data_dir`, or empty ones when the file is missing or
/// cannot be used; the second value says why it cannot.
pub fn load(data_dir: &Path) -> (Tracked<TeamSettings>, Option<LoadProblem>) {
    Tracked::load(data_dir, None)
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
        Tracked::from(ts).save(dir.path()).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.members.len(), 1);
        assert_eq!(
            loaded.member(42).unwrap().display_name,
            "Gian Luca's Report"
        );
        assert_eq!(
            loaded.member(42).unwrap().carryover[&2026].overtime_hours,
            3.5
        );
    }

    #[test]
    fn load_missing_file_returns_default() {
        let dir = tempfile::tempdir().unwrap();
        let ts = load(dir.path()).0;
        assert!(ts.members.is_empty());
    }
}
