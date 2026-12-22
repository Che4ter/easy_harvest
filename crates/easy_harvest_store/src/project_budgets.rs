//! `project_budgets.json` in the data folder.

use std::path::Path;

use super::io::LoadProblem;
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::project_budgets::{LegacyProjectBudgets, ProjectBudgetStore};
use easy_harvest_core::time::Date;

impl Stored for ProjectBudgetStore {
    const FILE_NAME: &'static str = "project_budgets.json";

    /// The flat list before budgets were kept per year, filed under the year of `today`.
    fn from_old_format(text: &str, today: Option<Date>) -> Option<Self> {
        let old: LegacyProjectBudgets = serde_json::from_str(text).ok()?;
        Some(old.into_store(today?))
    }
}

/// Load the budgets from `project_budgets.json` in `data_dir`, or empty ones when the file is
/// missing or cannot be used; the second value says why it cannot.
///
/// A legacy flat file is filed under the year of `today`.
pub fn load(data_dir: &Path, today: Date) -> (Tracked<ProjectBudgetStore>, Option<LoadProblem>) {
    Tracked::load(data_dir, Some(today))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::CorruptFile;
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
        Tracked::from(store).save(dir.path()).unwrap();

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
        let Some(LoadProblem::Corrupt(corrupt)) = corrupt else {
            panic!("expected a corrupt report");
        };
        assert_eq!(
            corrupt,
            CorruptFile {
                file,
                backup: Some(dir.path().join("project_budgets.json.corrupt")),
            }
        );
    }
}
