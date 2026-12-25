//! The form of a manual budget: its fields, their check, and the projects it shows for a stored
//! budget.

use super::EasyHarvest;
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget, ProjectBudgetStore};
use easy_harvest_core::typed;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Default)]
pub(crate) struct BudgetForm {
    pub name_input: String,
    pub budget_hours_input: String,
    pub project_query: String,
    /// Selected (`project_id`, `project_name`, `client_name`) tuples.
    pub selected_projects: Vec<(i64, String, String)>,
    pub editing_id: Option<u64>,
    pub scope: BudgetScope,
    pub error: Option<String>,
}

#[derive(Debug)]
pub(crate) struct ValidatedBudget {
    pub name: String,
    pub budget_hours: f64,
    pub project_ids: Vec<i64>,
    pub scope: BudgetScope,
    pub editing_id: Option<u64>,
}

impl ValidatedBudget {
    /// Changes the edited budget of `year`, or adds a new one.
    pub(super) fn put_into(self, budgets: &mut ProjectBudgetStore, year: i32) {
        if let Some(id) = self.editing_id {
            let mut of_year = budgets.budgets_for_mut(year).iter_mut();
            if let Some(budget) = of_year.find(|b| b.id == id) {
                budget.name = self.name;
                budget.budget_hours = self.budget_hours;
                budget.project_ids = self.project_ids;
                budget.scope = self.scope;
            }
            return;
        }
        let id = budgets.next_id;
        budgets.next_id += 1;
        budgets.budgets_for_mut(year).push(ProjectBudget {
            id,
            name: self.name,
            budget_hours: self.budget_hours,
            project_ids: self.project_ids,
            task_ids: Vec::new(),
            scope: self.scope,
        });
    }
}

/// Why a budget form was rejected. `Display` is the text the form shows.
#[derive(Debug, thiserror::Error)]
pub(crate) enum BudgetError {
    #[error("Name is required.")]
    Name,
    #[error("Enter a valid positive number for budget hours.")]
    Hours,
    #[error("Select at least one project.")]
    NoProject,
    /// The edited budget is not in the list any more: another computer deleted it.
    #[error("This budget was deleted.")]
    Deleted,
}

impl BudgetForm {
    /// Check the form and return the validated budget.
    ///
    /// # Errors
    ///
    /// - A message if the name is empty, the budget hours are not a positive finite number (as [`typed::number`] reads it), or no project is selected.
    pub(crate) fn validate(&self) -> Result<ValidatedBudget, BudgetError> {
        let name = self.name_input.trim().to_string();
        if name.is_empty() {
            return Err(BudgetError::Name);
        }
        let budget_hours = typed::number(&self.budget_hours_input)
            // also exclude non-finite values (Infinity, NaN) — they pass the
            // `v > 0.0` check but corrupt budget-remaining calculations downstream.
            .filter(|&v| v.is_finite() && v > 0.0)
            .ok_or(BudgetError::Hours)?;
        if self.selected_projects.is_empty() {
            return Err(BudgetError::NoProject);
        }
        let project_ids = self
            .selected_projects
            .iter()
            .map(|(id, _, _)| *id)
            .collect();
        Ok(ValidatedBudget {
            name,
            budget_hours,
            project_ids,
            scope: self.scope,
            editing_id: self.editing_id,
        })
    }
}

impl EasyHarvest {
    /// `(id, project, client)` of each project in `project_ids`. One the user is not assigned to
    /// (any more) is kept, so saving the form does not drop it from the budget; its name comes
    /// from the loaded entries when they hold it.
    pub(super) fn budget_form_projects(&self, project_ids: &[i64]) -> Vec<(i64, String, String)> {
        let names = |&id: &i64| {
            self.known_project(id).map_or_else(
                || (id, format!("Project {id}"), "not assigned to you".into()),
                |(project, client)| (id, project.to_owned(), client.to_owned()),
            )
        };
        project_ids.iter().map(names).collect()
    }

    /// The names of project `id` and its client, as far as something loaded holds them.
    pub(super) fn known_project(&self, id: i64) -> Option<(&str, &str)> {
        if let Some(a) = self.assignments.iter().find(|a| a.project.id == id) {
            return Some((&a.project.name, &a.client.name));
        }
        let mut managed = self.project_tracking.managed.iter();
        if let Some(m) = managed.find(|m| m.project_id == id) {
            return Some((&m.project_name, &m.client_name));
        }
        let mut entries = self.project_tracking.entries.iter();
        let entry = entries.find(|e| e.project.id == id)?;
        Some((&entry.project.name, &entry.client.name))
    }
}
