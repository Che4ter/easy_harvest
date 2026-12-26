use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::overtime_adjustments::OvertimeAdjustmentStore;
use crate::holidays::YearCarryover;
use crate::time::Date;

fn default_work_percentage() -> f64 {
    1.0
}

#[derive(Clone, Serialize, Deserialize)]
pub struct TeamMember {
    pub harvest_user_id: i64,
    pub display_name: String,
    /// The pensum as versions before 1.14 know it, see `Settings::old_work_percentage`.
    #[serde(default = "default_work_percentage", rename = "work_percentage")]
    pub old_work_percentage: f64,
    /// Those versions take a file without it for a damaged one.
    #[serde(rename = "total_holiday_days_per_year")]
    pub old_vacation_days_per_year: u32,
    #[serde(default)]
    pub holiday_task_ids: Vec<i64>,
    #[serde(default, rename = "first_work_day")]
    pub old_first_work_day: Option<Date>,
    #[serde(default, rename = "carryover")]
    pub old_carryover: BTreeMap<i32, YearCarryover>,
    #[serde(default)]
    pub overtime_adjustments: OvertimeAdjustmentStore,
}

/// Leaves out the name, and the reasons of the adjustments, which are free text.
impl std::fmt::Debug for TeamMember {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TeamMember")
            .field("harvest_user_id", &self.harvest_user_id)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TeamSettings {
    pub members: Vec<TeamMember>,
    /// The same mark as `Settings::employment_since`, for this file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employment_since: Option<Date>,
}

impl TeamSettings {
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
            old_work_percentage: 1.0,
            old_vacation_days_per_year: 25,
            holiday_task_ids: vec![],
            old_first_work_day: None,
            old_carryover: BTreeMap::new(),
            overtime_adjustments: OvertimeAdjustmentStore::default(),
        }
    }

    #[test]
    fn work_percentage_defaults_to_full_time_when_missing_from_json() {
        let json = r#"{
            "harvest_user_id": 1,
            "display_name": "Alex",
            "total_holiday_days_per_year": 25
        }"#;
        let m: TeamMember = serde_json::from_str(json).unwrap();
        assert_eq!(m.old_work_percentage, 1.0);
    }

    #[test]
    fn member_and_member_mut_lookup_by_id() {
        let mut ts = TeamSettings {
            members: vec![member(1), member(2)],
            ..TeamSettings::default()
        };
        assert_eq!(ts.member(2).unwrap().harvest_user_id, 2);
        assert!(ts.member(999).is_none());
        ts.member_mut(1).unwrap().display_name = "Renamed".into();
        assert_eq!(ts.member(1).unwrap().display_name, "Renamed");
    }
}
