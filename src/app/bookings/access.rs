//! What the page says about bookings that Harvest may keep from the user.

use super::{BookingsPageState, Whose};
use crate::app::EasyHarvest;
use crate::app::project_choice::project_name;

impl EasyHarvest {
    /// Whether Harvest may keep bookings of a project from the user: they do not manage it and are
    /// no administrator. Of a project without an assignment nobody here knows.
    fn may_miss_bookings(&self, project_id: i64) -> bool {
        // The assignments may be a day old; the budgets are loaded at every start.
        let mut budgets = self.project_tracking.managed.iter();
        let has_managed_budget = budgets.any(|m| m.project_id == project_id && !m.personal);
        let assignment = self.assignments.iter().find(|a| a.project.id == project_id);
        !self.harvest_user_is_admin
            && !has_managed_budget
            && assignment.is_some_and(|a| !a.is_project_manager)
    }

    /// The chosen projects that have answered and of which bookings may be missing.
    pub(super) fn incomplete_projects(&self) -> impl Iterator<Item = &(i64, String, String)> {
        let page = &self.bookings;
        let projects = page.projects.iter();
        projects.filter(|(id, ..)| page.has_loaded(*id) && self.may_miss_bookings(*id))
    }

    /// Says of which chosen projects the user sees only their own bookings, and of which perhaps
    /// not all. Nothing about a project that has not answered, and nothing while the user is
    /// chosen: their own bookings are complete.
    pub(crate) fn access_notes(&self) -> Vec<String> {
        let page = &self.bookings;
        if page.whose == Whose::You {
            return Vec::new();
        }
        let has_others = |id: i64| {
            let mut bookings = page.bookings.iter();
            bookings.any(|b| b.project_id == id && Some(b.user_id) != self.harvest_user_id)
        };
        let (some, own): (Vec<_>, Vec<_>) = self
            .incomplete_projects()
            .partition(|(id, ..)| has_others(*id));
        [
            ("You see only your own bookings of", own),
            ("You may not see all bookings of", some),
        ]
        .into_iter()
        .filter(|(_, projects)| !projects.is_empty())
        .map(|(note, projects)| format!("{note} {}.", names(page, &projects)))
        .collect()
    }
}

fn names(page: &BookingsPageState, projects: &[&(i64, String, String)]) -> String {
    if page.projects.len() == 1 {
        return "this project".to_owned();
    }
    let names = projects.iter().map(|(_, project, _)| project_name(project));
    names.collect::<Vec<_>>().join(", ")
}
