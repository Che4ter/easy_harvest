use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::overtime_adjustments::OvertimeAdjustmentStore;
use crate::holidays::{YearCarryover, effective_holiday_days};

fn default_work_percentage() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TeamMember {
    pub harvest_user_id: i64,
    pub display_name: String,
    #[serde(default = "default_work_percentage")]
    pub work_percentage: f64,
    pub total_holiday_days_per_year: u32,
    #[serde(default)]
    pub holiday_task_ids: Vec<i64>,
    #[serde(default)]
    pub first_work_day: Option<crate::time::Date>,
    #[serde(default)]
    pub carryover: BTreeMap<i32, YearCarryover>,
    #[serde(default)]
    pub overtime_adjustments: OvertimeAdjustmentStore,
}

impl TeamMember {
    /// Hours this member is expected to work per day, derived from the team
    /// lead's own weekly-hours baseline (`Settings.total_weekly_hours`) and
    /// this member's individual `work_percentage`. Mirrors
    /// `Settings::expected_hours_per_day`.
    pub fn expected_hours_per_day(&self, lead_weekly_hours: f64) -> f64 {
        (lead_weekly_hours * self.work_percentage) / 5.0
    }

    pub fn effective_holiday_days_for(&self, year: i32, lead_weekly_hours: f64) -> f64 {
        effective_holiday_days(
            self.total_holiday_days_per_year,
            self.first_work_day,
            &self.carryover,
            self.expected_hours_per_day(lead_weekly_hours),
            year,
        )
    }

    pub fn overtime_carryover_for(&self, year: i32) -> f64 {
        self.carryover.get(&year).map_or(0.0, |c| c.overtime_hours)
    }

    /// True when no carryover entry exists for `year` — callers use this to
    /// show a warning indicator, since stats still compute (falling back to
    /// 0.0 carryover) but may understate the member's true balance.
    pub fn missing_carryover_for(&self, year: i32) -> bool {
        !self.carryover.contains_key(&year)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TeamSettings {
    pub members: Vec<TeamMember>,
}

impl TeamSettings {
    pub fn path(data_dir: &Path) -> PathBuf {
        data_dir.join("team_settings.json")
    }

    /// The second value is the corrupt-file report when the file was corrupt.
    pub fn load(data_dir: &Path) -> (Self, Option<crate::store::io::CorruptFile>) {
        crate::store::io::load_or_default(&Self::path(data_dir))
    }

    /// Persist the team settings in `data_dir`.
    ///
    /// # Errors
    ///
    /// - Returns [`crate::store::StoreError::Write`] from creating the directory or the atomic write of the file, or [`crate::store::StoreError::Serialize`] when the value cannot be turned into JSON.
    pub fn save(&self, data_dir: &Path) -> Result<(), crate::store::StoreError> {
        crate::store::io::create_dir(data_dir)?;
        let path = Self::path(data_dir);
        let json = crate::store::io::to_json(&path, self)?;
        crate::store::io::atomic_write(&path, &json)
    }

    pub fn member(&self, harvest_user_id: i64) -> Option<&TeamMember> {
        self.members
            .iter()
            .find(|m| m.harvest_user_id == harvest_user_id)
    }

    pub fn member_mut(&mut self, harvest_user_id: i64) -> Option<&mut TeamMember> {
        self.members
            .iter_mut()
            .find(|m| m.harvest_user_id == harvest_user_id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(id: i64) -> TeamMember {
        TeamMember {
            harvest_user_id: id,
            display_name: "Alex".into(),
            work_percentage: 1.0,
            total_holiday_days_per_year: 25,
            holiday_task_ids: vec![],
            first_work_day: None,
            carryover: BTreeMap::new(),
            overtime_adjustments: OvertimeAdjustmentStore::default(),
        }
    }

    #[test]
    fn missing_carryover_true_when_absent() {
        let m = member(1);
        assert!(m.missing_carryover_for(2026));
    }

    #[test]
    fn missing_carryover_false_when_present() {
        let mut m = member(1);
        m.carryover.insert(2026, YearCarryover::default());
        assert!(!m.missing_carryover_for(2026));
    }

    #[test]
    fn overtime_carryover_for_defaults_to_zero() {
        let m = member(1);
        assert_eq!(m.overtime_carryover_for(2026), 0.0);
    }

    #[test]
    fn expected_hours_per_day_scales_lead_weekly_hours_by_percentage() {
        let mut m = member(1);
        m.work_percentage = 0.5;
        assert!((m.expected_hours_per_day(42.0) - 4.2).abs() < 1e-9);
    }

    #[test]
    fn work_percentage_defaults_to_full_time_when_missing_from_json() {
        let json = r#"{
            "harvest_user_id": 1,
            "display_name": "Alex",
            "total_holiday_days_per_year": 25
        }"#;
        let m: TeamMember = serde_json::from_str(json).unwrap();
        assert_eq!(m.work_percentage, 1.0);
    }

    #[test]
    fn member_and_member_mut_lookup_by_id() {
        let mut ts = TeamSettings {
            members: vec![member(1), member(2)],
        };
        assert_eq!(ts.member(2).unwrap().harvest_user_id, 2);
        assert!(ts.member(999).is_none());
        ts.member_mut(1).unwrap().display_name = "Renamed".into();
        assert_eq!(ts.member(1).unwrap().display_name, "Renamed");
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut ts = TeamSettings::default();
        let mut m = member(42);
        m.display_name = "Gian Luca's Report".into();
        m.carryover.insert(
            2026,
            YearCarryover {
                overtime_hours: 3.5,
                ..Default::default()
            },
        );
        ts.members.push(m);
        ts.save(dir.path()).unwrap();

        let loaded = TeamSettings::load(dir.path()).0;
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
        let ts = TeamSettings::load(dir.path()).0;
        assert!(ts.members.is_empty());
    }
}
