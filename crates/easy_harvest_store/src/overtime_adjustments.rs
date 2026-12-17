//! `overtime_adjustments.json` in the data folder.

use std::path::Path;

use super::StoreError;
use super::io::CorruptFile;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;

/// Load the adjustments from `overtime_adjustments.json` in `data_dir`, or the defaults when
/// the file is missing or corrupt.
///
/// The second value is the corrupt-file report when the file was corrupt.
pub fn load(data_dir: &Path) -> (OvertimeAdjustmentStore, Option<CorruptFile>) {
    super::io::load_or_default(&data_dir.join("overtime_adjustments.json"))
}

/// Persist the adjustments to `overtime_adjustments.json` in `data_dir`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save(adjustments: &OvertimeAdjustmentStore, data_dir: &Path) -> Result<(), StoreError> {
    super::io::create_dir(data_dir)?;
    let path = data_dir.join("overtime_adjustments.json");
    let json = super::io::to_json(&path, adjustments)?;
    super::io::atomic_write(&path, &json)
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
        save(&store, dir.path()).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.next_id, 3);
        assert_eq!(loaded.adjustments_for(2026).len(), 1);
        assert_eq!(loaded.adjustments_for(2026)[0].reason, "Hours payout");
    }
}
