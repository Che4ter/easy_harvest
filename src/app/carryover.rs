//! The answers of the carryover sync for team members, and what becomes of a year carryover
//! that could not be calculated.

use super::{EasyHarvest, HolidayStats, Message, Task, TeamMsg, YearBalance, append_banner};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::stats::first_missing_carryover_year;
use easy_harvest_core::time::Date;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

/// The banner for team members; one line for all of them, since one cause fails them all.
const TEAM_CARRYOVER_FAILED: &str = "The carryover of some team members could not be calculated, so their balances are not complete. It is tried again at the next start.";

/// Removes the automatic entries that are zero, except the one of the first work year, which is
/// zero by definition. Returns whether there were any.
fn remove_zero_carryovers(
    carryover: &mut BTreeMap<i32, YearCarryover>,
    first_work_day: Option<Date>,
) -> bool {
    // Without a first work day nothing would calculate them again.
    let Some(first_work_day) = first_work_day else {
        return false;
    };
    let before = carryover.len();
    carryover.retain(|&year, entry| {
        year == first_work_day.year()
            || entry.is_user_defined
            || entry.overtime_hours != 0.0
            || entry.holiday_hours != 0.0
            || entry.legacy_holiday_days != 0.0
    });
    carryover.len() != before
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
        if !self
            .error_banner
            .as_deref()
            .is_some_and(|b| b.lines().any(|line| line == TEAM_CARRYOVER_FAILED))
        {
            append_banner(&mut self.error_banner, TEAM_CARRYOVER_FAILED.to_owned());
        }
    }

    /// Once per data folder, before the carryover sync: versions before 1.14 stored a zero for
    /// a year whose request failed, which looks like a calculated zero. Such years are removed
    /// here, so the sync calculates them again.
    pub(super) fn recheck_zero_carryovers(&mut self) {
        if self.settings.zero_carryovers_checked.is_some() {
            return;
        }
        let mut team_changed = false;
        for member in &mut self.team_settings.members {
            team_changed |= remove_zero_carryovers(&mut member.carryover, member.first_work_day);
        }
        if team_changed && !self.save_team_or_warn() {
            return;
        }
        remove_zero_carryovers(&mut self.settings.carryover, self.settings.first_work_day);
        self.settings.zero_carryovers_checked = Some(self.now.date());
        self.save_settings_or_warn();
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
        let next = year + 1;
        let lead_weekly_hours = self.settings.total_weekly_hours;
        if let Some(member) = self.team_settings.member_mut(id) {
            let user_defined = member
                .carryover
                .get(&next)
                .is_some_and(|c| c.is_user_defined);
            if !user_defined {
                let epd = member.expected_hours_per_day(lead_weekly_hours);
                member.carryover.insert(
                    next,
                    YearCarryover {
                        overtime_hours: balance.total_balance,
                        holiday_hours: holidays.days_remaining * epd,
                        ..Default::default()
                    },
                );
            }
        }
        self.save_team_or_warn();
        let sync_task = self.update_team(TeamMsg::CarryoverSyncStart(id));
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
            let stats_task = match self.team_settings.member(id) {
                Some(member) => self.load_team_member_stats_task(member),
                None => Task::none(),
            };
            Task::batch([sync_task, stats_task])
        } else {
            sync_task
        }
    }
}
