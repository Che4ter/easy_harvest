//! What other computers wrote into the history file, taken over while the app runs: on each new
//! day, when a page is opened and when the window is shown from the tray.

use super::super::startup::{append_banner_once, remove_banner_lines};
use super::super::{Message, Task};
use super::marks::{
    JustRead, add_missing_notes, is_outdated, mark_from, mark_other_input, old_carryover,
};
use super::{EasyHarvest, Person, entry, entry_mut, everyone};
use easy_harvest_core::state::pensum_history::PensumHistory;
use easy_harvest_core::time::Date;
use easy_harvest_store::NotTakenOver;

/// Told once for as long as it lasts.
const NOT_READ: &str = "The file pensum_history.json cannot be read right now, so pensum changes of another computer do not arrive. The app goes on with what it knows and tries again when you open a page.";

/// What other computers changed in the history.
#[derive(Debug, Default)]
pub(in crate::app) struct Arrived {
    /// Whose pensum, carryovers or extra vacation days are others now.
    pub(in crate::app) changed: Vec<Person>,
    /// Whose years have another mark.
    pub(in crate::app) marked: Vec<Person>,
}

impl Arrived {
    fn between(before: &PensumHistory, after: &PensumHistory) -> Self {
        let mut arrived = Self::default();
        for who in everyone(after) {
            let (Some(now), then) = (entry(after, who), entry(before, who)) else {
                continue;
            };
            if then.is_none_or(|t| {
                t.pensum != now.pensum
                    || t.carryover != now.carryover
                    || t.extra_vacation != now.extra_vacation
            }) {
                arrived.changed.push(who);
            }
            let mark = now.recalculate_from;
            if mark.is_some() && mark != then.and_then(|then| then.recalculate_from) {
                arrived.marked.push(who);
            }
        }
        arrived
    }
}

impl EasyHarvest {
    /// Takes over the history file and the team, and lets everything follow that is kept in
    /// memory; `shown_on` is the day the figures on screen are from. A file that is missing or
    /// cannot be used is told once and changes nothing: it may be on its way.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as every load of a changed store.
    pub(in crate::app) fn follow_other_computers(&mut self, shown_on: Date) -> Arrived {
        let shown = self.work_hours(Person::Own).pensum.at(shown_on);
        let before = self.history_now();
        let copies = self.old_fields_with_our_pensum();
        // The other computer calculates with bookings that are half corrected, and removes it.
        let own_mark = self.person_pensum(Person::Own).and_then(|own| {
            let mark = own.recalculate_from;
            mark.filter(|_| self.is_correcting_bookings())
        });
        let just_read = JustRead {
            team: self.take_over_team(),
            adjustments: self.take_over_own_adjustments(),
        };
        if !self.take_over_history_or_tell() {
            return Arrived::default();
        }
        if self.are_settings_behind() {
            self.take_over_settings();
        }
        // The history arrived before the file with its copy.
        for (who, share) in copies {
            if self.old_field(who) == Some(share) {
                self.copy_percentage(who);
            }
        }
        let files = self.other_files();
        let (is_known, year) = (self.pensum.settings_known, self.now.date().year());
        self.bring_pensum_up_to_date(|history| {
            if let Some(own) = entry_mut(history, Person::Own) {
                mark_from(own, own_mark);
            }
            for who in everyone(history).into_iter().filter(|_| is_known) {
                add_missing_notes(history, who, &files);
                mark_other_input(history, who, &files, just_read, year);
            }
        });
        let arrived = Arrived::between(&before, &self.history_now());
        // Also without a change found here: a save may have read it before.
        self.recompute_expected_hours();
        self.recompute_vacation_summary();
        for &who in &arrived.changed {
            self.drop_outdated_follow_up(who);
        }
        // The wizard shows the hours of the pensum that was in force before.
        if self.wizard_step == 2 && self.pensum_today(Person::Own) != shown {
            self.fill_profile_form();
        }
        arrived
    }

    /// [`Self::follow_other_computers`] while the page stays: starts the calculations that are
    /// due and loads the balances on screen that changed.
    pub(in crate::app) fn follow_other_computers_on_page(&mut self) -> Task<Message> {
        let arrived = self.follow_other_computers(self.now.date());
        let jobs = self.start_due_carryover_jobs(&arrived);
        Task::batch([jobs, self.reload_changed_balances(&arrived)])
    }

    /// The history in memory, empty while it cannot be used.
    fn history_now(&self) -> PensumHistory {
        self.pensum
            .history
            .as_ref()
            .map_or_default(|history| (**history).clone())
    }

    /// Everyone whose old field nobody else changed, with its value.
    fn old_fields_with_our_pensum(&self) -> Vec<(Person, f64)> {
        let members = self.team_settings.members.iter();
        members
            .map(|member| Person::Member(member.harvest_user_id))
            .chain([Person::Own])
            .filter(|&who| self.pensum_changed_outside(who).is_none())
            .filter_map(|who| Some((who, self.old_field(who)?)))
            .collect()
    }

    /// Whether the settings in memory do not fit the history: another computer changed both.
    fn are_settings_behind(&self) -> bool {
        let current = old_carryover(Person::Own, &self.settings, &self.team_settings);
        self.pensum_changed_outside(Person::Own).is_some()
            || self
                .person_pensum(Person::Own)
                .zip(current)
                .is_some_and(|(own, (current, _))| is_outdated(own, current))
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
                append_banner_once(&mut self.error_banner, NOT_READ);
            }
        } else if was_told {
            remove_banner_lines(&mut self.error_banner, |line| line == NOT_READ);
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
