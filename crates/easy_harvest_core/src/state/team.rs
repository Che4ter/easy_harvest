use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::overtime_adjustments::OvertimeAdjustmentStore;
use crate::holidays::YearCarryover;

fn default_work_percentage() -> f64 {
    1.0
}

#[derive(Clone, Serialize, Deserialize)]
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

/// Leaves out the name, and the reasons of the adjustments, which are free text.
impl std::fmt::Debug for TeamMember {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TeamMember")
            .field("harvest_user_id", &self.harvest_user_id)
            .field("first_work_day", &self.first_work_day)
            .finish_non_exhaustive()
    }
}

impl TeamMember {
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
}
