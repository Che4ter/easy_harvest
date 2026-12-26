//! What other computers wrote into the files, taken over while the app runs: on each new
//! day, when a page is opened and when the window is shown from the tray.

use std::collections::BTreeSet;

use super::super::stores::note_not_taken_over;
use super::super::{Message, Page, Task, Topic};
use super::{Beside, EasyHarvest, Stored};
use easy_harvest_core::state::employment::Employments;
use easy_harvest_store::tracked::Stored as InOneFile;
use easy_harvest_store::{NotTakenOver, Tracked};

/// Told once for as long as it lasts.
fn not_read(name: &str) -> String {
    format!(
        "The file {name} cannot be read right now, so changes of another computer do not arrive. The app goes on with what it knows and tries again when you open a page."
    )
}

/// Whether nothing is wrong in a file after a look: also when it is gone.
fn is_well(read: &Result<(), NotTakenOver>) -> bool {
    matches!(read, Ok(()) | Err(NotTakenOver::Missing))
}

/// Whether what other computers write into the file of `store` does not arrive. One that never was
/// there is not missed.
fn is_lost<T: InOneFile>(read: &Result<(), NotTakenOver>, store: &Tracked<T>) -> bool {
    match read {
        Ok(()) => false,
        Err(NotTakenOver::Missing) => store.has_seen_file(),
        Err(NotTakenOver::Unreadable(_) | NotTakenOver::Damaged(_)) => true,
    }
}

impl EasyHarvest {
    /// Takes over the files with facts, and lets everything follow that is kept in memory. A file
    /// that is missing or cannot be used is told once and changes nothing: it may be on its way. One
    /// that could not be used so far is used from now on when it is there. A folder that is too new
    /// is closed, and nothing is taken over. Returns who has joined the team.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every load of a changed store.
    pub(in crate::app) fn follow_other_computers(&mut self) -> Vec<i64> {
        if self.look_at_schema() {
            return Vec::new();
        }
        let shown = self.shown_pensum();
        let was_typed = self.typed_fields();
        let known: BTreeSet<_> = self.member_ids().collect();
        let banner = self.pensum.banner();
        self.look_beside_again();
        let joined = self.member_ids().filter(|id| !known.contains(id)).collect();
        if self.pensum.facts.is_err() {
            self.pensum.read_again(&self.settings.data_dir);
        } else {
            self.take_over_facts_or_tell();
        }
        if self.take_over_settings() && !self.pensum.settings_known {
            self.pensum.know_settings();
        }
        self.miss_expected_file();
        self.follow_banner(banner);
        self.bring_facts_up_to_date();
        self.follow_profile(was_typed);
        // Also without a change found here: a save may have read it before.
        self.recompute_expected_hours();
        self.drop_outdated_follow_ups();
        self.remove_entries_of([]);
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

    /// Reads the team and the user's adjustments. One that could not be used when it was loaded is
    /// right from now on when it can be read, or is gone.
    pub(super) fn look_beside_again(&mut self) {
        let team = self.take_over_team();
        let adjustments = self.take_over_own_adjustments();
        let is_team_lost = is_lost(&team, &self.team_settings);
        let are_adjustments_lost = is_lost(&adjustments, &self.overtime_adjustments);
        let reads = [
            (Beside::Team, team, is_team_lost),
            (Beside::Adjustments, adjustments, are_adjustments_lost),
        ];
        for (file, read, is_lost) in reads {
            if is_well(&read) {
                self.pensum.is_well(file);
            }
            // One that could not be loaded has a line of its own.
            let is_lost = is_lost && self.pensum.problem_of(file).is_none();
            self.tell_loss(file.name(), is_lost);
        }
    }

    /// Says once in the banner that the file `name` cannot be read, for as long as `is_lost`.
    pub(super) fn tell_loss(&mut self, name: &'static str, is_lost: bool) {
        if !is_lost {
            if self.pensum.told_losses.remove(name) {
                self.notices.remove(Topic::NotRead(name));
            }
        } else if self.pensum.told_losses.insert(name) {
            self.notices.add(Topic::NotRead(name), not_read(name));
        }
    }

    /// Takes over the user's adjustments that another computer changed.
    ///
    /// # Errors
    ///
    /// The adjustments stay as they are when their file is missing or cannot be used.
    pub(in crate::app) fn take_over_own_adjustments(&mut self) -> Result<(), NotTakenOver> {
        let data_dir = &self.settings.data_dir;
        let read = self.overtime_adjustments.take_over(data_dir);
        if let Err(e) = &read {
            tracing::debug!(error = %e, "could not take over the adjustments");
        }
        read
    }

    fn member_ids(&self) -> impl Iterator<Item = i64> {
        let members = self.team_settings.members.iter();
        members.map(|member| member.harvest_user_id)
    }

    /// The facts in memory, none while they cannot be used.
    pub(in crate::app) fn facts_now(&self) -> Employments {
        let facts = self.pensum.usable();
        facts.map_or_default(|facts| (**facts).clone())
    }

    /// Changes the banner when something else than `before` is wrong with the facts.
    pub(in crate::app) fn follow_banner(&mut self, before: Option<&'static str>) {
        let now = self.pensum.banner();
        if now != before {
            self.clear_facts_banner();
            if let Some(notice) = now {
                self.notices.add(Topic::Facts, notice);
            }
        }
    }

    /// The facts with what their file holds now; nothing is taken over.
    pub(in crate::app) fn facts_in_file(&self) -> Employments {
        let Ok(facts) = self.pensum.usable() else {
            return Employments::default();
        };
        let mut facts = facts.clone();
        note_not_taken_over(facts.take_over(&self.settings.data_dir));
        (*facts).clone()
    }

    /// Takes over what other computers wrote into `employment.json`, without writing it.
    ///
    /// # Errors
    ///
    /// The facts stay as they were when the file is missing, although it was there, or cannot be
    /// used.
    pub(in crate::app) fn take_over_facts(&mut self) -> Result<(), NotTakenOver> {
        self.pensum.note_entries();
        let facts = match &mut self.pensum.facts {
            Ok(facts) if self.pensum.stored != Stored::NotInTheirFile => facts,
            // Only the user decides how it goes on.
            _ => return Ok(()),
        };
        match facts.take_over(&self.settings.data_dir) {
            Ok(()) => self.pensum.stored = Stored::InFile,
            Err(NotTakenOver::Missing) if self.pensum.stored != Stored::InFile => {}
            Err(e) => return Err(e),
        }
        Ok(())
    }

    /// [`Self::take_over_facts`]; the banner says once that it did not work.
    fn take_over_facts_or_tell(&mut self) {
        let problem = self.take_over_facts().err();
        if let Some(e) = &problem {
            tracing::warn!(error = %e, "could not take over the facts");
        }
        self.tell_loss(Employments::FILE_NAME, problem.is_some());
    }
}
