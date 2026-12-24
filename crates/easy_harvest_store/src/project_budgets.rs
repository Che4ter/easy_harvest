//! `project_budgets.json` in the data folder.

use std::path::Path;

use super::io::LoadProblem;
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::project_budgets::ProjectBudgetStore;

impl Stored for ProjectBudgetStore {
    const FILE_NAME: &'static str = "project_budgets.json";
}

/// Load the budgets from `project_budgets.json` in `data_dir`, or empty ones when the file is
/// missing or cannot be used; the second value says why it cannot.
pub fn load(data_dir: &Path) -> (Tracked<ProjectBudgetStore>, Option<LoadProblem>) {
    Tracked::load(data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::CorruptFile;
    use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};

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

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.next_id, 3);
        assert_eq!(loaded.budgets_for(2025).len(), 1);
        assert_eq!(loaded.budgets_for(2025)[0].name, "Alpha");
        assert_eq!(loaded.budgets_for(2026).len(), 1);
        assert_eq!(loaded.budgets_for(2026)[0].project_ids, vec![11, 12]);
    }

    #[test]
    fn load_reports_a_corrupt_file_and_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("project_budgets.json");
        std::fs::write(&file, b"not json").unwrap();
        let (store, corrupt) = load(dir.path());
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
