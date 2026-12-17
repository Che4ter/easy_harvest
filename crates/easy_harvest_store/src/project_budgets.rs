//! `project_budgets.json` in the data folder.

use std::path::Path;

use super::StoreError;
use super::io::CorruptFile;
use easy_harvest_core::state::project_budgets::{LegacyProjectBudgets, ProjectBudgetStore};
use easy_harvest_core::time::Date;

/// Load the budgets from `project_budgets.json` in `data_dir`, or the defaults when the file
/// is missing or corrupt.
///
/// The second value is the corrupt-file report when the file was corrupt.
/// A legacy flat file is filed under the year of `today`.
pub fn load(data_dir: &Path, today: Date) -> (ProjectBudgetStore, Option<CorruptFile>) {
    let path = data_dir.join("project_budgets.json");
    // Try new year-keyed format first (silent failure — old format tried next).
    if let Some(store) = super::io::try_load_json::<ProjectBudgetStore>(&path) {
        return (store, None);
    }
    // Try migrating from the old flat format.
    let (legacy, backup) = super::io::load_json::<LegacyProjectBudgets>(&path).into_parts();
    if let Some(old) = legacy {
        return (old.into_store(today), None);
    }
    (ProjectBudgetStore::default(), backup)
}

/// Persist the budgets to `project_budgets.json` in `data_dir`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save(budgets: &ProjectBudgetStore, data_dir: &Path) -> Result<(), StoreError> {
    super::io::create_dir(data_dir)?;
    let path = data_dir.join("project_budgets.json");
    let json = super::io::to_json(&path, budgets)?;
    super::io::atomic_write(&path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = ProjectBudgetStore::default();
        store.budgets_for_mut(2025).push(ProjectBudget {
            id: 1,
            name: "Alpha".into(),
            budget_hours: 50.0,
            project_ids: vec![10],
            task_ids: vec![20, 30],
            scope: BudgetScope::Me,
        });
        store.budgets_for_mut(2026).push(ProjectBudget {
            id: 2,
            name: "Beta".into(),
            budget_hours: 200.0,
            project_ids: vec![11, 12],
            task_ids: vec![],
            scope: BudgetScope::Me,
        });
        store.next_id = 3;
        save(&store, dir.path()).unwrap();

        let loaded = load(dir.path(), d(2026, 6, 15)).0;
        assert_eq!(loaded.next_id, 3);
        assert_eq!(loaded.budgets_for(2025).len(), 1);
        assert_eq!(loaded.budgets_for(2025)[0].name, "Alpha");
        assert_eq!(loaded.budgets_for(2026).len(), 1);
        assert_eq!(loaded.budgets_for(2026)[0].project_ids, vec![11, 12]);
    }

    #[test]
    fn migrate_legacy_format() {
        let dir = tempfile::tempdir().unwrap();
        let legacy_json = serde_json::json!({
            "next_id": 5,
            "budgets": [
                {
                    "id": 1,
                    "name": "Old Budget",
                    "budget_hours": 100.0,
                    "project_ids": [42],
                    "task_ids": [],
                    "start_date": "2025-01-01",
                    "created_at": "2025-06-01T10:00:00"
                }
            ]
        });
        std::fs::write(
            dir.path().join("project_budgets.json"),
            serde_json::to_string_pretty(&legacy_json).unwrap(),
        )
        .unwrap();

        let loaded = load(dir.path(), d(2026, 6, 15)).0;
        assert_eq!(loaded.next_id, 5);
        assert_eq!(loaded.years.len(), 1);
        let budgets = loaded.budgets_for(2026);
        assert_eq!(budgets.len(), 1);
        assert_eq!(budgets[0].name, "Old Budget");
        assert_eq!(budgets[0].id, 1);
    }

    #[test]
    fn migration_files_budgets_under_the_year_of_today() {
        for (today, year) in [(d(2026, 12, 31), 2026), (d(2027, 1, 1), 2027)] {
            let dir = tempfile::tempdir().unwrap();
            let legacy = serde_json::json!({
                "next_id": 2,
                "budgets": [{"id": 1, "name": "Old", "budget_hours": 1.0,
                             "project_ids": [1], "task_ids": []}]
            });
            std::fs::write(dir.path().join("project_budgets.json"), legacy.to_string()).unwrap();
            let loaded = load(dir.path(), today).0;
            assert_eq!(loaded.years.keys().copied().collect::<Vec<_>>(), [year]);
            assert_eq!(loaded.budgets_for(year).len(), 1);
        }
    }

    #[test]
    fn load_reports_a_corrupt_file_and_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("project_budgets.json");
        std::fs::write(&file, b"not json").unwrap();
        let (store, corrupt) = load(dir.path(), d(2026, 6, 15));
        assert!(store.budgets_for(2026).is_empty());
        assert_eq!(
            corrupt,
            Some(CorruptFile {
                file,
                backup: Some(dir.path().join("project_budgets.json.corrupt")),
            })
        );
    }
}
