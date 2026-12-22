//! The projects the budget form shows for a stored budget.

use super::EasyHarvest;

impl EasyHarvest {
    /// `(id, project, client)` of each project in `project_ids`. One the user is not assigned to
    /// (any more) is kept, so saving the form does not drop it from the budget; its name comes
    /// from the loaded entries when they hold it.
    pub(super) fn budget_form_projects(&self, project_ids: &[i64]) -> Vec<(i64, String, String)> {
        project_ids
            .iter()
            .map(|&id| {
                let assigned = self.assignments.iter().find(|a| a.project.id == id);
                if let Some(a) = assigned {
                    return (id, a.project.name.clone(), a.client.name.clone());
                }
                let mut entries = self.project_tracking.entries.iter();
                entries.find(|e| e.project.id == id).map_or_else(
                    || (id, format!("Project {id}"), "not assigned to you".into()),
                    |e| (id, e.project.name.clone(), e.client.name.clone()),
                )
            })
            .collect()
    }
}
