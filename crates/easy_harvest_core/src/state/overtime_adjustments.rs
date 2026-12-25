use std::collections::BTreeMap;

use crate::time::Date;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OvertimeAdjustment {
    pub id: u64,
    pub date: String,
    pub hours: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OvertimeAdjustmentStore {
    pub next_id: u64,
    pub years: BTreeMap<i32, Vec<OvertimeAdjustment>>,
}

impl OvertimeAdjustmentStore {
    pub fn adjustments_for(&self, year: i32) -> &[OvertimeAdjustment] {
        self.years.get(&year).map_or(&[], Vec::as_slice)
    }

    /// For tests: feature `test-utils` gives it to those of dependent crates.
    #[cfg(any(test, feature = "test-utils"))]
    pub fn adjustments_for_mut(&mut self, year: i32) -> &mut Vec<OvertimeAdjustment> {
        self.years.entry(year).or_default()
    }

    /// Adds an adjustment to the year of `date`, with a number no other one has had.
    pub fn add(&mut self, date: Date, hours: f64, reason: String) {
        let id = self.next_id;
        self.next_id += 1;
        let adjustment = OvertimeAdjustment {
            id,
            date: date.iso(),
            hours,
            reason,
        };
        self.years.entry(date.year()).or_default().push(adjustment);
    }

    pub fn remove(&mut self, year: i32, id: u64) {
        if let Some(adjustments) = self.years.get_mut(&year) {
            adjustments.retain(|a| a.id != id);
        }
    }

    pub fn adjustments_total(&self, year: i32) -> f64 {
        self.adjustments_for(year).iter().map(|a| a.hours).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_empty() {
        let store = OvertimeAdjustmentStore::default();
        assert_eq!(store.next_id, 0);
        assert!(store.years.is_empty());
        assert!(store.adjustments_for(2026).is_empty());
        assert_eq!(store.adjustments_total(2026), 0.0);
    }

    #[test]
    fn the_number_of_a_removed_adjustment_is_not_given_again() {
        let mut store = OvertimeAdjustmentStore::default();
        let day = |month| Date::new(2026, month, 1).unwrap();
        store.add(day(3), 8.0, "Bonus".into());
        store.add(day(6), -4.5, "Payout".into());
        store.remove(2026, 1);
        store.add(day(7), 1.0, "Cake".into());
        let ids: Vec<_> = store.adjustments_for(2026).iter().map(|a| a.id).collect();
        assert_eq!(ids, [0, 2]);
        assert_eq!(store.adjustments_for(2026)[1].date, "2026-07-01");
    }

    #[test]
    fn adjustments_total_sums_correctly() {
        let mut store = OvertimeAdjustmentStore::default();
        let adjs = store.adjustments_for_mut(2026);
        adjs.push(OvertimeAdjustment {
            id: 1,
            date: "2026-03-01".into(),
            hours: 8.0,
            reason: "Bonus".into(),
        });
        adjs.push(OvertimeAdjustment {
            id: 2,
            date: "2026-06-01".into(),
            hours: -4.5,
            reason: "Payout".into(),
        });
        assert!((store.adjustments_total(2026) - 3.5).abs() < f64::EPSILON);
        assert_eq!(store.adjustments_total(2025), 0.0);
    }
}
