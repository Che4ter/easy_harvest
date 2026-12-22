//! The answers of the carryover sync for team members.

use super::{EasyHarvest, HolidayStats, Message, Task, TeamMsg, YearBalance};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::stats::first_missing_carryover_year;

impl EasyHarvest {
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
        let next = year + 1;
        let lead_weekly_hours = self.settings.total_weekly_hours;
        if let Some(member) = self.team_settings.member_mut(id) {
            match result {
                Ok((balance, holidays)) => {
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
                Err(_) => {
                    member.carryover.entry(next).or_default();
                }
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
