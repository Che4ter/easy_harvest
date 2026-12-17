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

// ── Legacy format for backward-compatible migration ─────────────────────────

#[derive(Debug, Deserialize)]
struct LegacyProjectBudget {
    id: u64,
    name: String,
    budget_hours: f64,
    project_ids: Vec<i64>,
    #[serde(default)]
    task_ids: Vec<i64>,
    // The old format's `start_date` and `created_at` are ignored: serde skips unknown fields.
}

/// The format before budgets were keyed by year: one flat list.
#[derive(Debug, Deserialize)]
pub struct LegacyProjectBudgets {
    next_id: u64,
    budgets: Vec<LegacyProjectBudget>,
}

impl LegacyProjectBudgets {
    /// The year-keyed store: the budgets are filed under the year of `today`.
    #[must_use]
    pub fn into_store(self, today: crate::time::Date) -> ProjectBudgetStore {
        let current_year = today.year();
        let budgets: Vec<ProjectBudget> = self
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
        ProjectBudgetStore {
            next_id: self.next_id,
            years,
        }
    }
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
    fn legacy_budgets_are_filed_under_the_year_of_today() {
        let legacy: LegacyProjectBudgets = serde_json::from_value(serde_json::json!({
            "next_id": 4,
            "budgets": [{"id": 1, "name": "Old", "budget_hours": 2.5,
                         "project_ids": [1], "task_ids": [7], "start_date": "2025-01-01"}]
        }))
        .unwrap();
        let store = legacy.into_store(d(2027, 1, 1));
        assert_eq!(store.next_id, 4);
        assert_eq!(store.years.keys().copied().collect::<Vec<_>>(), [2027]);
        let budget = &store.budgets_for(2027)[0];
        assert_eq!((budget.id, budget.name.as_str()), (1, "Old"));
        assert_eq!(budget.budget_hours.to_bits(), 2.5f64.to_bits());
        assert_eq!(
            (budget.project_ids.as_slice(), budget.task_ids.as_slice()),
            (&[1][..], &[7][..])
        );
        assert_eq!(budget.scope, BudgetScope::Me);
    }

    #[test]
    fn an_empty_legacy_list_has_no_year() {
        let legacy: LegacyProjectBudgets =
            serde_json::from_value(serde_json::json!({"next_id": 1, "budgets": []})).unwrap();
        let store = legacy.into_store(d(2026, 6, 15));
        assert!(store.years.is_empty());
    }
}
