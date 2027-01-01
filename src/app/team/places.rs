//! The place of each member in the list of cards on the settings page.
//!
//! iced keeps the cursor of a field by its place in a `column`, and a `keyed_column` moves it when
//! a row is added at the end (ICED-09). So nobody moves while the app runs, whoever another computer
//! adds or removes: a date that is being typed would go on in the card of another person.

use super::super::{EasyHarvest, TeamPageState};
use easy_harvest_core::state::team::TeamMember;

impl TeamPageState {
    /// The empty page, on which everybody keeps their place.
    pub(in crate::app) fn for_next_account(&self) -> Self {
        Self {
            places: self.places.clone(),
            ..Self::default()
        }
    }
}

impl EasyHarvest {
    /// Gives the members without a place one behind the others. Called after every message: any one
    /// can take over the team of another computer.
    pub(in crate::app) fn place_new_members(&mut self) {
        for member in &self.team_settings.members {
            if !self.team.places.contains(&member.harvest_user_id) {
                self.team.places.push(member.harvest_user_id);
            }
        }
    }

    /// The members by their place. The place of somebody who was removed stays empty.
    pub(crate) fn placed_members(&self) -> impl Iterator<Item = Option<&TeamMember>> {
        let places = &self.team.places;
        let members = self.team_settings.members.iter();
        let new = members.filter(|member| !places.contains(&member.harvest_user_id));
        let known = places.iter().map(|&id| self.team_settings.member(id));
        known.chain(new.map(Some))
    }
}
