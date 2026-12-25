use std::collections::BTreeMap;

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
    /// No form fills this; only older versions read it, so the key stays in the file.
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
