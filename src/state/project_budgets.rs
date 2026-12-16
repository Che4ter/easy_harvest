use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Whose hours a manual budget counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BudgetScope {
    #[default]
    Me,
    MeAndTeam,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectBudget {
    pub id: u64,
    pub name: String,
    pub budget_hours: f64,
    pub project_ids: Vec<i64>,
    #[serde(default)]
    pub task_ids: Vec<i64>,
    #[serde(default)]
    pub scope: BudgetScope,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectBudgetStore {
    pub next_id: u64,
    pub years: BTreeMap<i32, Vec<ProjectBudget>>,
}

impl Default for ProjectBudgetStore {
    fn default() -> Self {
        Self {
            next_id: 1,
            years: BTreeMap::new(),
        }
    }
}

impl ProjectBudgetStore {
    pub fn budgets_for(&self, year: i32) -> &[ProjectBudget] {
        self.years.get(&year).map_or(&[], Vec::as_slice)
    }

    pub fn budgets_for_mut(&mut self, year: i32) -> &mut Vec<ProjectBudget> {
        self.years.entry(year).or_default()
    }

    /// The second value is the corrupt-file report when the file was corrupt.
    /// A legacy flat file is filed under the year of `today`.
    pub fn load(
        data_dir: &Path,
        today: crate::time::Date,
    ) -> (Self, Option<crate::state::io::CorruptFile>) {
        let path = data_dir.join("project_budgets.json");
        // Try new year-keyed format first (silent failure — old format tried next).
        if let Some(store) = super::io::try_load_json::<Self>(&path) {
            return (store, None);
        }
        // Try migrating from the old flat format.
        let (legacy, backup) = super::io::load_json::<LegacyProjectBudgets>(&path).into_parts();
        if let Some(old) = legacy {
            let current_year = today.year();
            let budgets: Vec<ProjectBudget> = old
                .budgets
                .into_iter()
                .map(|b| ProjectBudget {
                    id: b.id,
                    name: b.name,
                    budget_hours: b.budget_hours,
                    project_ids: b.project_ids,
                    task_ids: b.task_ids,
                    scope: BudgetScope::default(),
                })
                .collect();
            let mut years = BTreeMap::new();
            if !budgets.is_empty() {
                years.insert(current_year, budgets);
            }
            let store = Self {
                next_id: old.next_id,
                years,
            };
            return (store, None);
        }
        (Self::default(), backup)
    }

    /// Persist the budgets to `project_budgets.json` in `data_dir`.
    ///
    /// # Errors
    ///
    /// - Returns [`super::StoreError::Write`] from creating the directory or the atomic write of the file, or [`super::StoreError::Serialize`] when the value cannot be turned into JSON.
    pub fn save(&self, data_dir: &Path) -> Result<(), super::StoreError> {
        super::io::create_dir(data_dir)?;
        let path = data_dir.join("project_budgets.json");
        let json = super::io::to_json(&path, self)?;
        super::io::atomic_write(&path, &json)
    }
}

// ── Legacy format for backward-compatible migration ─────────────────────────

#[derive(Deserialize)]
struct LegacyProjectBudget {
    id: u64,
    name: String,
    budget_hours: f64,
    project_ids: Vec<i64>,
    #[serde(default)]
    task_ids: Vec<i64>,
    // Ignored fields from the old format
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field of the old file format, parsed but never read"
    )]
    start_date: Option<String>,
    #[serde(default)]
    #[expect(
        dead_code,
        reason = "field of the old file format, parsed but never read"
    )]
    created_at: Option<String>,
}

#[derive(Deserialize)]
struct LegacyProjectBudgets {
    next_id: u64,
    budgets: Vec<LegacyProjectBudget>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::time::Date;

    fn d(y: i32, m: u32, day: u32) -> Date {
        Date::new(y, m, day).unwrap()
    }

    #[test]
    fn legacy_budget_without_scope_loads_as_me() {
        let json = r#"{"next_id":2,"years":{"2026":[{"id":1,"name":"A","budget_hours":10.0,"project_ids":[1]}]}}"#;
        let store: ProjectBudgetStore = serde_json::from_str(json).unwrap();
        assert_eq!(store.budgets_for(2026)[0].scope, BudgetScope::Me);
    }

    #[test]
    fn default_is_empty() {
        let store = ProjectBudgetStore::default();
        assert_eq!(store.next_id, 1);
        assert!(store.years.is_empty());
        assert!(store.budgets_for(2026).is_empty());
    }

    #[test]
    fn budgets_for_mut_creates_entry() {
        let mut store = ProjectBudgetStore::default();
        assert!(!store.years.contains_key(&2026));
        let budgets = store.budgets_for_mut(2026);
        budgets.push(ProjectBudget {
            id: 1,
            name: "Test".into(),
            budget_hours: 100.0,
            project_ids: vec![42],
            task_ids: vec![],
            scope: BudgetScope::Me,
        });
        assert_eq!(store.budgets_for(2026).len(), 1);
        assert!(store.budgets_for(2025).is_empty());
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
        store.save(dir.path()).unwrap();

        let loaded = ProjectBudgetStore::load(dir.path(), d(2026, 6, 15)).0;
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

        let loaded = ProjectBudgetStore::load(dir.path(), d(2026, 6, 15)).0;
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
            let loaded = ProjectBudgetStore::load(dir.path(), today).0;
            assert_eq!(loaded.years.keys().copied().collect::<Vec<_>>(), [year]);
            assert_eq!(loaded.budgets_for(year).len(), 1);
        }
    }

    #[test]
    fn load_reports_a_corrupt_file_and_its_backup() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("project_budgets.json");
        std::fs::write(&file, b"not json").unwrap();
        let (store, corrupt) = ProjectBudgetStore::load(dir.path(), d(2026, 6, 15));
        assert!(store.budgets_for(2026).is_empty());
        assert_eq!(
            corrupt,
            Some(crate::state::io::CorruptFile {
                file,
                backup: Some(dir.path().join("project_budgets.json.corrupt")),
            })
        );
    }
}
