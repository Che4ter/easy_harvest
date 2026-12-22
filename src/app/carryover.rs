//! The carryover from year to year, for the user and the team members: the sync that calculates
//! missing years, its results, and what becomes of a year that could not be calculated. Results
//! are kept in the pensum history; the settings and the team get a copy.

use super::pensum::{clear_computed, entry_mut};
use super::startup::append_banner_once;
use super::{EasyHarvest, HolidayStats, Message, Person, Task, YearBalance, append_banner};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::pensum_history::{ComputedCarryover, PersonPensum};
use easy_harvest_core::stats::first_missing_carryover_year;
use easy_harvest_core::time::Date;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// The banner for team members; one line for all of them, since one cause fails them all.
const TEAM_CARRYOVER_FAILED: &str = "The carryover of some team members could not be calculated, so their balances are not complete. It is tried again at the next start.";

/// Removes the carryovers of zero that were taken over from the old fields, except the one of the
/// first work year, which is zero by definition.
fn remove_adopted_zeros(person: &mut PersonPensum, first_work_day: Option<Date>) {
    // Without a first work day nothing would calculate them again.
    let Some(first_work_day) = first_work_day else {
        return;
    };
    person.carryover.retain(|&year, computed| {
        year == first_work_day.year()
            || !computed.adopted
            || computed.overtime_hours != 0.0
            || computed.vacation_days != 0.0
    });
}

impl EasyHarvest {
    /// Says that the carryover into `year` could not be calculated. It stays missing, so the
    /// next start calculates it.
    pub(super) fn warn_carryover_failed(&mut self, year: i32, cause: &str) {
        append_banner(
            &mut self.error_banner,
            format!(
                "The carryover into {year} could not be calculated ({cause}), so your balance is not complete. It is tried again at the next start, or now with \"Recalculate All\" in the settings."
            ),
        );
    }

    /// Says once that the carryover of a team member could not be calculated.
    pub(super) fn warn_team_carryover_failed(&mut self) {
        append_banner_once(&mut self.error_banner, TEAM_CARRYOVER_FAILED);
    }

    /// Once per data folder, before the carryover sync: versions before 1.14 stored a zero for
    /// a year whose request failed, which looks like a calculated zero. Such years are removed
    /// here, so the sync calculates them again.
    pub(super) fn recheck_zero_carryovers(&mut self) {
        if self.settings.zero_carryovers_checked.is_some() || !self.can_change_carryover() {
            return;
        }
        let mut starts = vec![(Person::Own, self.settings.first_work_day)];
        let members = self.team_settings.members.iter();
        starts.extend(members.map(|m| (Person::Member(m.harvest_user_id), m.first_work_day)));
        let saved = self.change_history_or_warn(|history| {
            for (who, first_work_day) in starts {
                if let Some(person) = entry_mut(history, who) {
                    remove_adopted_zeros(person, first_work_day);
                }
            }
        });
        if !saved {
            return;
        }
        self.settings.zero_carryovers_checked = Some(self.now.date());
        self.mark_old_fields_unsaved(Person::Own);
        self.copy_pensum_to_old_fields();
    }

    /// The carryover field of older versions; `None` for a member who does not exist.
    fn old_carryover_mut(&mut self, who: Person) -> Option<&mut BTreeMap<i32, YearCarryover>> {
        match who {
            Person::Own => Some(&mut self.settings.carryover),
            Person::Member(id) => Some(&mut self.team_settings.member_mut(id)?.carryover),
        }
    }

    /// Answers of syncs that already run for `people` are dropped when they arrive.
    pub(super) fn supersede_carryover_syncs(&mut self, people: &[Person]) {
        for who in people {
            match who {
                Person::Own => self.carryover_sync_gen += 1,
                Person::Member(id) => *self.team.carryover_sync_gen.entry(*id).or_default() += 1,
            }
        }
    }

    /// Drops the computed carryovers of `who` in the history; the typed ones stay. The caller
    /// updates the old fields. Returns `false` when that was not saved and nothing changed.
    fn reset_carryover(&mut self, who: Person) -> bool {
        let is_reset = self.change_history_or_warn(|history| clear_computed(history, &[who]));
        if is_reset {
            self.supersede_carryover_syncs(&[who]);
        }
        is_reset
    }

    /// Recalculate All: drops the computed carryovers of `who` and starts their sync.
    pub(super) fn on_carryover_reset(&mut self, who: Person) -> Task<Message> {
        if !self.reset_carryover(who) {
            return Task::none();
        }
        self.copy_pensum_to_old_fields();
        self.recompute_vacation_summary();
        self.start_carryover_sync(who)
    }

    /// Removes the carryover into `year`, typed or computed.
    pub(super) fn on_carryover_delete(&mut self, who: Person, year: i32) -> Task<Message> {
        let is_removed = self.change_history_or_warn(|history| {
            if let Some(person) = entry_mut(history, who) {
                person.carryover.remove(&year);
            }
        });
        if !is_removed {
            return Task::none();
        }
        if let Some(old) = self.old_carryover_mut(who) {
            old.remove(&year);
        }
        self.mark_old_fields_unsaved(who);
        self.copy_pensum_to_old_fields();
        self.recompute_vacation_summary();
        Task::none()
    }

    /// Sets a member's first work day. Another one makes the computed carryovers wrong, so they
    /// are calculated again.
    pub(super) fn set_member_first_work_day(
        &mut self,
        id: i64,
        date: Option<Date>,
    ) -> Task<Message> {
        let who = Person::Member(id);
        let Some(member) = self.team_settings.member(id) else {
            return Task::none();
        };
        if member.first_work_day != date && !self.reset_carryover(who) {
            return Task::none();
        }
        if let Some(member) = self.team_settings.member_mut(id) {
            member.first_work_day = date;
        }
        self.mark_old_fields_unsaved(who);
        self.copy_pensum_to_old_fields();
        self.team.first_work_day_inputs.remove(&id);
        self.start_carryover_sync(who)
    }

    /// Starts loading the first year without a carryover; later years chain from each result,
    /// because a year depends on the one before it.
    pub(super) fn start_carryover_sync(&mut self, who: Person) -> Task<Message> {
        if self.basis_for_new_carryover(who).is_none() {
            return Task::none();
        }
        let current_year = self.now.date().year();
        let (first_work_day, carryover) = match who {
            Person::Own => (self.settings.first_work_day, &self.settings.carryover),
            Person::Member(id) => match self.team_settings.member(id) {
                Some(member) => (member.first_work_day, &member.carryover),
                None => return Task::none(),
            },
        };
        let Some(year) = first_work_day
            .and_then(|first| first_missing_carryover_year(carryover, first.year(), current_year))
        else {
            return Task::none();
        };
        match who {
            Person::Own => self.load_carryover_sync_task(year, self.carryover_sync_gen),
            Person::Member(id) => {
                let r#gen = *self.team.carryover_sync_gen.entry(id).or_default();
                self.load_team_carryover_sync_task(id, year, r#gen)
            }
        }
    }

    /// Stores what the year before hands over to `year`, in the history and its copy, unless
    /// the user typed that year. Returns `false` when nothing could be stored.
    pub(super) fn store_carryover(
        &mut self,
        who: Person,
        year: i32,
        balance: &YearBalance,
        holidays: &HolidayStats,
    ) -> bool {
        let Some(old) = self.old_carryover_mut(who) else {
            return false;
        };
        if old.get(&year).is_some_and(|entry| entry.is_user_defined) {
            return true;
        }
        if !self.can_change_carryover() {
            return false;
        }
        // Another computer may have calculated the other years with other settings meanwhile.
        let read = self.reread_history();
        if !self.warn_history_not_saved(read) {
            return false;
        }
        let Some(computed_for) = self.basis_for_new_carryover(who) else {
            return false;
        };
        let computed = ComputedCarryover {
            vacation_days: holidays.days_remaining,
            overtime_hours: balance.total_balance,
            adopted: false,
        };
        let saved = self.change_history_or_warn(|history| {
            if let Some(person) = entry_mut(history, who) {
                person.carryover.insert(year, computed);
                person.computed_for = Some(computed_for);
            }
        });
        if !saved {
            return false;
        }
        self.copy_pensum_to_old_fields();
        self.recompute_vacation_summary();
        true
    }

    /// Stores the user's next-year carryover, then continues the chain. A failed request or save
    /// ends it; the next start tries again.
    pub(super) fn on_settings_carryover_sync_loaded(
        &mut self,
        r#gen: u64,
        year: i32,
        result: Result<(YearBalance, HolidayStats), String>,
    ) -> Task<Message> {
        if r#gen != self.carryover_sync_gen {
            // Superseded by a newer reset.
            return Task::none();
        }
        let next = year + 1;
        match result {
            Ok((balance, holidays)) => {
                if self.store_carryover(Person::Own, next, &balance, &holidays) {
                    self.start_carryover_sync(Person::Own)
                } else {
                    Task::none()
                }
            }
            Err(e) => {
                self.warn_carryover_failed(next, &e);
                Task::none()
            }
        }
    }

    /// Stores the member's next-year carryover, continues the chain and refreshes their statistics once it is complete.
    pub(super) fn on_team_carryover_sync_loaded(
        &mut self,
        id: i64,
        r#gen: u64,
        year: i32,
        result: Result<(YearBalance, HolidayStats), String>,
    ) -> Task<Message> {
        if self.team.carryover_sync_gen.get(&id).copied().unwrap_or(0) != r#gen {
            // Superseded by a newer reset for this member — discard.
            return Task::none();
        }
        let Ok((balance, holidays)) = result else {
            // Nothing is stored and the chain ends; the next start tries again.
            self.warn_team_carryover_failed();
            return Task::none();
        };
        let who = Person::Member(id);
        if !self.store_carryover(who, year + 1, &balance, &holidays) {
            return Task::none();
        }
        let sync_task = self.start_carryover_sync(who);
        // If that was the last missing year, the member's displayed
        // stats (computed earlier against incomplete carryover, since
        // this chain runs sequentially over potentially many years)
        // are now stale — refresh them. Without this, a card can show
        // wrong overtime/vacation numbers until the next manual
        // Refresh or Team page revisit.
        let current_year = self.now.date().year();
        let chain_finished = self.team_settings.member(id).is_some_and(|m| {
            m.first_work_day.is_some_and(|fwd| {
                first_missing_carryover_year(&m.carryover, fwd.year(), current_year).is_none()
            })
        });
        if chain_finished {
            Task::batch([sync_task, self.load_team_member_stats_task(id)])
        } else {
            sync_task
        }
    }
}
