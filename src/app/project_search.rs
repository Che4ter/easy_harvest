//! The search on the Projects page: which cards are listed while something is in its field.

use super::EasyHarvest;
use super::project_tracking::visible_and_hidden_cards;
use easy_harvest_core::search::{Search, SearchText};
use easy_harvest_core::state::project_tracking_layout::CardKey;

#[cfg(test)]
mod tests;

impl EasyHarvest {
    pub(super) fn on_project_search_changed(&mut self, text: String) {
        self.project_tracking.search = text;
        self.project_tracking.drag = None;
    }

    /// The visible and the hidden cards of the Projects page in display order; while something is
    /// searched for, only those that match.
    pub(crate) fn listed_cards(&self) -> (Vec<CardKey>, Vec<CardKey>) {
        let (mut visible, mut hidden) = visible_and_hidden_cards(&self.project_tracking);
        let search = Search::new(&self.project_tracking.search);
        if !search.is_empty() {
            let is_wanted = |&key: &CardKey| search.matches(&self.card_names(key));
            visible.retain(is_wanted);
            hidden.retain(is_wanted);
        }
        (visible, hidden)
    }

    /// What a card is found by: its project and client, or the name of the manual budget and the
    /// projects and clients in it.
    fn card_names(&self, key: CardKey) -> SearchText {
        let projects = &self.project_tracking;
        match key {
            CardKey::Harvest(id) => {
                let card = projects.managed.iter().find(|m| m.project_id == id);
                SearchText::new(
                    card.into_iter()
                        .flat_map(|m| [&*m.project_name, &*m.client_name]),
                )
            }
            CardKey::Manual(id) => {
                let budgets = projects.budgets.budgets_for(projects.year);
                let budget = budgets.iter().find(|b| b.id == id);
                let inside = budget.into_iter().flat_map(|b| &b.project_ids);
                let names = inside.filter_map(|&id| self.known_project(id));
                let names = names.flat_map(|(project, client)| [project, client]);
                SearchText::new(budget.map(|b| &*b.name).into_iter().chain(names))
            }
        }
    }
}
