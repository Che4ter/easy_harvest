//! What other computers wrote into the history file, taken over while the app runs: on each new
//! day, when a page is opened and when the window is shown from the tray.

use crate::app::Topic;
use std::collections::BTreeSet;

use super::super::stores::note_not_taken_over;
use super::super::{Message, Page, Task};
use super::{EasyHarvest, Person};
use easy_harvest_core::state::pensum_history::PensumHistory;
use easy_harvest_store::NotTakenOver;

/// Told once for as long as it lasts.
const NOT_READ: &str = "The file pensum_history.json cannot be read right now, so pensum changes of another computer do not arrive. The app goes on with what it knows and tries again when you open a page.";

impl EasyHarvest {
    /// Takes over the history file and the other files with facts, and lets everything follow that is
    /// kept in memory. A history file that is missing or cannot be used is told once and changes
    /// nothing: it may be on its way. One that could not be used so far is used from now on when it
    /// is there. A folder that is too new is closed, and nothing is taken over. Returns who has joined
    /// the team.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every load of a changed store.
    pub(in crate::app) fn follow_other_computers(&mut self) -> Vec<i64> {
        if self.look_at_schema() {
            return Vec::new();
        }
        let shown = self.shown_pensum();
        let copies = self.old_fields_with_our_pensum();
        let known: BTreeSet<_> = self.member_ids().collect();
        self.take_over_team();
        let joined = self.member_ids().filter(|id| !known.contains(id)).collect();
        self.take_over_own_adjustments();
        let was_missed = !self.has_usable_history();
        if was_missed {
            self.read_history_again();
        } else if !self.take_over_history_or_tell() {
            return joined;
        }
        self.take_over_settings();
        // The history arrived before the file with its copy.
        for (who, share) in copies {
            if self.old_field(who) == Some(share) {
                self.copy_percentage(who);
            }
        }
        self.bring_pensum_up_to_date();
        // Also without a change found here: a save may have read it before.
        self.recompute_expected_hours();
        self.drop_outdated_follow_ups();
        if was_missed && self.has_usable_history() {
            self.remove_entries_of([]);
        }
        self.settle_not_counted();
        self.tell_other_pensum(shown);
        joined
    }

    /// [`Self::follow_other_computers`] while the page stays: loads the cards of those who have
    /// joined the team.
    pub(in crate::app) fn follow_other_computers_on_page(&mut self) -> Task<Message> {
        let mut joined = self.follow_other_computers();
        joined.retain(|_| self.page == Page::Team);
        let cards = joined.into_iter().map(|id| self.load_team_member_stats(id));
        Task::batch(cards.collect::<Vec<_>>())
    }

    /// Takes over the user's adjustments that another computer changed. Without a file there
    /// is none, also when there was one; a file that cannot be read now changes nothing.
    pub(in crate::app) fn take_over_own_adjustments(&mut self) {
        let data_dir = &self.settings.data_dir;
        if let Err(e) = self.overtime_adjustments.take_over_or_empty(data_dir) {
            tracing::debug!(error = %e, "could not take over the adjustments");
        }
    }

    fn member_ids(&self) -> impl Iterator<Item = i64> {
        let members = self.team_settings.members.iter();
        members.map(|member| member.harvest_user_id)
    }

    /// The history in memory, empty while it cannot be used.
    pub(in crate::app) fn history_now(&self) -> PensumHistory {
        self.pensum
            .history
            .as_ref()
            .map_or_default(|history| (**history).clone())
    }

    /// Reads a history that could not be used so far, and changes the banner when that changed.
    fn read_history_again(&mut self) {
        let before = self.pensum.banner();
        self.pensum.read_again(&self.settings.data_dir);
        let now = self.pensum.banner();
        if now != before {
            self.clear_history_banner();
            if let Some(notice) = now {
                self.notices.add(Topic::History, notice);
            }
        }
    }

    /// Everyone whose old field nobody else changed, with its value; nobody while the history
    /// cannot be used, because then that is not known.
    fn old_fields_with_our_pensum(&self) -> Vec<(Person, f64)> {
        if !self.has_usable_history() {
            return Vec::new();
        }
        let members = self.team_settings.members.iter();
        members
            .map(|member| Person::Member(member.harvest_user_id))
            .chain([Person::Own])
            .filter(|&who| self.pensum_changed_outside(who).is_none())
            .filter_map(|who| Some((who, self.old_field(who)?)))
            .collect()
    }

    /// The history with what its file holds now; nothing is taken over.
    pub(in crate::app) fn history_in_file(&self) -> PensumHistory {
        let Ok(history) = &self.pensum.history else {
            return PensumHistory::default();
        };
        let mut history = history.clone();
        note_not_taken_over(history.take_over(&self.settings.data_dir));
        (*history).clone()
    }

    /// Takes over what other computers wrote into the history file, without writing it.
    ///
    /// # Errors
    ///
    /// The history stays as it was when the file is missing, although it was there, or cannot be
    /// used.
    pub(in crate::app) fn take_over_history(&mut self) -> Result<(), NotTakenOver> {
        let Ok(history) = &mut self.pensum.history else {
            // Only the user decides how it goes on.
            return Ok(());
        };
        match history.take_over(&self.settings.data_dir) {
            Ok(()) => self.pensum.in_file = true,
            Err(NotTakenOver::Missing) if !self.pensum.in_file => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// Returns whether the history is as in its file.
    fn take_over_history_or_tell(&mut self) -> bool {
        let problem = self.take_over_history().err();
        let was_told = std::mem::replace(&mut self.pensum.is_loss_told, problem.is_some());
        if let Some(e) = &problem {
            tracing::warn!(error = %e, "could not take over the pensum history");
            if !was_told {
                self.notices.add(Topic::HistoryNotRead, NOT_READ);
            }
        } else if was_told {
            self.notices.remove(Topic::HistoryNotRead);
        }
        problem.is_none()
    }

    /// After a save that also read what others wrote: an old field changed by nobody here may
    /// come from this version on another computer, which wrote the history first.
    pub(in crate::app) fn reread_history_if_changed_outside(&mut self) {
        let members = self.team_settings.members.iter();
        let mut people = members
            .map(|m| Person::Member(m.harvest_user_id))
            .chain([Person::Own]);
        if !people.any(|who| self.pensum_changed_outside(who).is_some()) {
            return;
        }
        if let Err(e) = self.take_over_history() {
            tracing::warn!(error = %e, "could not read the pensum history again");
        }
    }
}
