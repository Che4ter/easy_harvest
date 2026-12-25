//! The projects a user can choose in a form: their own and those they manage.

use super::EasyHarvest;
use easy_harvest_core::search::{Search, SearchText};
use std::collections::BTreeSet;

/// The most projects offered at once, so that the list does not push the form out of the window.
const MOST_OFFERED: usize = 6;

/// The projects that match what was typed.
pub(crate) struct Offered<'a> {
    /// `(id, project, client)` of the first ones.
    pub(crate) projects: Vec<(i64, &'a str, &'a str)>,
    /// Whether there are others.
    pub(crate) has_more: bool,
}

/// `project` with its client, or what is known of the two.
pub(crate) fn project_label(project: &str, client: &str) -> String {
    let project = project_name(project);
    if client.trim().is_empty() {
        project.to_owned()
    } else {
        format!("{project} — {client}")
    }
}

/// The name of a project, or words in its place: never an empty line.
pub(crate) fn project_name(project: &str) -> &str {
    if project.trim().is_empty() {
        "Unnamed project"
    } else {
        project
    }
}

impl EasyHarvest {
    /// `(id, project, client)` of the user's active assignments and of the projects they manage,
    /// each once.
    fn selectable_projects(&self) -> impl Iterator<Item = (i64, &str, &str)> {
        let own = self.assignments.iter().filter(|a| a.is_active);
        let own = own.map(|a| (a.project.id, &*a.project.name, &*a.client.name));
        let managed = self.project_tracking.managed.iter();
        let managed = managed.map(|m| (m.project_id, &*m.project_name, &*m.client_name));
        let mut known = BTreeSet::new();
        own.chain(managed).filter(move |(id, ..)| known.insert(*id))
    }

    /// The projects that match `query` and are not in `chosen`; none before something is typed.
    pub(crate) fn offered_projects(
        &self,
        query: &str,
        chosen: &[(i64, String, String)],
    ) -> Offered<'_> {
        let search = Search::new(query);
        let mut found = self
            .selectable_projects()
            .filter(|_| !search.is_empty())
            .filter(|(id, ..)| !chosen.iter().any(|(chosen, ..)| chosen == id))
            .filter(|(_, project, client)| search.matches(&SearchText::new([*project, *client])))
            .fuse();
        Offered {
            projects: found.by_ref().take(MOST_OFFERED).collect(),
            has_more: found.next().is_some(),
        }
    }

    /// Adds project `id` to `chosen`, unless it is in it or cannot be chosen.
    pub(super) fn with_project(
        &self,
        mut chosen: Vec<(i64, String, String)>,
        id: i64,
    ) -> Vec<(i64, String, String)> {
        let is_chosen = chosen.iter().any(|(chosen, ..)| *chosen == id);
        let found = self.selectable_projects().find(|(found, ..)| *found == id);
        if let Some((id, project, client)) = found.filter(|_| !is_chosen) {
            chosen.push((id, project.to_owned(), client.to_owned()));
        }
        chosen
    }
}
