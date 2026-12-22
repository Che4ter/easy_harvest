//! `overtime_adjustments.json` in the data folder.

use std::path::Path;

use super::io::LoadProblem;
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;

impl Stored for OvertimeAdjustmentStore {
    const FILE_NAME: &'static str = "overtime_adjustments.json";
}

/// Load the adjustments from `overtime_adjustments.json` in `data_dir`, or empty ones when the file is missing or
/// cannot be used; the second value says why it cannot.
pub fn load(data_dir: &Path) -> (Tracked<OvertimeAdjustmentStore>, Option<LoadProblem>) {
    Tracked::load(data_dir, None)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;
    use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = OvertimeAdjustmentStore {
            next_id: 3,
            years: BTreeMap::new(),
        };
        store.adjustments_for_mut(2026).push(OvertimeAdjustment {
            id: 1,
            date: "2026-01-15".into(),
            hours: -10.0,
            reason: "Hours payout".into(),
        });
        Tracked::from(store).save(dir.path()).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.next_id, 3);
        assert_eq!(loaded.adjustments_for(2026).len(), 1);
        assert_eq!(loaded.adjustments_for(2026)[0].reason, "Hours payout");
    }
}
