//! Whose hours and vacation are calculated, and what a calculation needs to know of them.

use easy_harvest_core::show::{Decimals, unsigned};
use std::collections::BTreeMap;

use super::EasyHarvest;
use super::pensum::{old_carryover, old_percentage};
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::holidays::{PublicHoliday, YearCarryover, effective_holiday_days};
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::pensum_history::{Carried, ComputedCarryover};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::stats::YearBalanceInput;
use easy_harvest_core::time::Date;

#[cfg(test)]
mod tests;

/// The signed-in user or a team member by Harvest user id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Person {
    Own,
    Member(i64),
}

/// What the balance and the vacation of one person and year are calculated from.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct YearInputs {
    pub(super) year: i32,
    /// `None` while the signed-in user's profile is not loaded.
    pub(super) user_id: Option<i64>,
    pub(super) hours: WorkHours,
    pub(super) carried: Carried,
    pub(super) holiday_task_ids: Vec<i64>,
    /// For a calculated past year the number it was calculated with, otherwise today's.
    pub(super) holiday_days_per_year: u32,
    pub(super) first_work_day: Option<Date>,
    /// The sum of the manual overtime adjustments.
    pub(super) adjustments: f64,
    /// The extra vacation days of the year; 0 before the year of the first work day.
    pub(super) extra_days: f64,
}

impl YearInputs {
    /// What the balance of the year up to `as_of` is calculated from.
    pub(super) fn balance_input<'a>(
        &'a self,
        booked: &'a BookedHours,
        public_holidays: &'a [PublicHoliday],
        as_of: Date,
    ) -> YearBalanceInput<'a> {
        YearBalanceInput {
            booked,
            year: self.year,
            effective_start: self.first_work_day,
            hours: &self.hours,
            public_holidays,
            carryover_hours: self.carried.overtime_hours,
            manual_adjustments_hours: self.adjustments,
            as_of,
        }
    }

    /// The vacation entitlement of the year with the carried and the extra days.
    pub(super) fn total_holiday_days(&self) -> f64 {
        effective_holiday_days(
            self.holiday_days_per_year,
            self.first_work_day,
            self.carried.vacation_days + self.extra_days,
            self.year,
        )
    }
}

/// The full-time week of `weekly` hours at one percentage for all days.
pub(super) fn hours_at(weekly: f64, percentage: Percentage) -> WorkHours {
    WorkHours {
        weekly,
        pensum: Pensum::constant(percentage),
    }
}

/// `days` of vacation, also in hours with the `daily_hours` of today, as on the vacation page.
pub(super) fn vacation_text(days: f64, daily_hours: f64) -> String {
    let (days, hours) = (
        unsigned(days, Decimals::Two),
        unsigned(days * daily_hours, Decimals::Two),
    );
    format!("{days}d ({hours}h)")
}

/// The tasks that count as vacation of `who`: a member without own ones, added before the team
/// lead had chosen any, has those of the lead. `None` for someone who is not in the team.
pub(super) fn vacation_tasks<'a>(
    who: Person,
    settings: &'a Settings,
    team: &'a TeamSettings,
) -> Option<&'a [i64]> {
    let own = match who {
        Person::Own => &settings.holiday_task_ids,
        Person::Member(id) => &team.member(id)?.holiday_task_ids,
    };
    Some(if own.is_empty() {
        &settings.holiday_task_ids
    } else {
        own
    })
}

impl EasyHarvest {
    /// See [`vacation_tasks`].
    pub(crate) fn vacation_tasks(&self, who: Person) -> Option<&[i64]> {
        vacation_tasks(who, &self.settings, &self.team_settings)
    }

    /// Whose data the pages show: the viewed team member, else the signed-in user.
    pub(crate) fn shown_person(&self) -> Person {
        self.impersonated_member()
            .map_or(Person::Own, |m| Person::Member(m.harvest_user_id))
    }

    /// The full-time week of the settings with the person's pensum history.
    ///
    /// Without an entry there, or while it cannot be used, the percentage of the old field
    /// holds for every date; a member who does not exist counts as 100 %.
    pub(crate) fn work_hours(&self, who: Person) -> WorkHours {
        let old_field = || {
            let share = match who {
                Person::Own => Some(self.settings.work_percentage),
                Person::Member(id) => self.team_settings.member(id).map(|m| m.work_percentage),
            };
            Pensum::constant(share.map_or(Percentage::FULL, old_percentage))
        };
        WorkHours {
            weekly: self.settings.total_weekly_hours,
            pensum: self
                .person_pensum(who)
                .map_or_else(old_field, |person| person.pensum.clone()),
        }
    }

    /// The computed carryover of `who` into `year`, unless a typed one in `old` counts.
    fn computed_into(
        &self,
        who: Person,
        year: i32,
        old: &BTreeMap<i32, YearCarryover>,
    ) -> Option<&ComputedCarryover> {
        let is_typed = old.get(&year).is_some_and(|entry| entry.is_user_defined);
        let computed = self.person_pensum(who)?.carryover.get(&year);
        computed.filter(|_| !is_typed)
    }

    /// The vacation days that `entry` of the old field of `who` carries into `year`.
    pub(super) fn vacation_days_into(
        &self,
        who: Person,
        year: i32,
        entry: &YearCarryover,
        hours: &WorkHours,
    ) -> f64 {
        self.person_pensum(who).map_or_else(
            || entry.vacation_days(year, hours),
            |person| person.vacation_days_into(year, entry, hours),
        )
    }

    /// What `who` carries into `year`: the typed entry, else the computed one, else nothing.
    /// Of a person without an entry in the history every entry of the old field counts.
    fn carried_into(
        &self,
        who: Person,
        year: i32,
        old: &BTreeMap<i32, YearCarryover>,
        hours: &WorkHours,
    ) -> Carried {
        if let Some(computed) = self.computed_into(who, year, old) {
            return computed.into();
        }
        let is_known = self.person_pensum(who).is_some();
        old.get(&year)
            .filter(|entry| entry.is_user_defined || !is_known)
            .map_or(
                Carried {
                    vacation_days: 0.0,
                    overtime_hours: 0.0,
                },
                |entry| Carried {
                    vacation_days: self.vacation_days_into(who, year, entry, hours),
                    overtime_hours: entry.overtime_hours,
                },
            )
    }

    /// The vacation days `who` carries into `year` by `entry` of their old carryover field; `None`
    /// while the history cannot be used.
    pub(crate) fn carried_vacation(
        &self,
        who: Person,
        year: i32,
        entry: &YearCarryover,
    ) -> Option<f64> {
        if !self.has_usable_history() {
            return None;
        }
        let computed = old_carryover(who, &self.settings, &self.team_settings)
            .and_then(|(_, old)| self.computed_into(who, year, old));
        let typed = || self.vacation_days_into(who, year, entry, &self.work_hours(who));
        Some(computed.map_or_else(typed, |c| c.vacation_days))
    }

    /// [`Self::carried_vacation`] in days and hours; only the hours while the history cannot be
    /// used.
    pub(crate) fn carried_vacation_text(
        &self,
        who: Person,
        year: i32,
        entry: &YearCarryover,
    ) -> String {
        let daily_hours = self.work_hours(who).daily_hours(self.now.date());
        self.carried_vacation(who, year, entry).map_or_else(
            || format!("{}h", unsigned(entry.holiday_hours, Decimals::Two)),
            |days| vacation_text(days, daily_hours),
        )
    }

    /// `None` when the member does not exist and while the pensum history cannot be used: then
    /// no balance and no vacation is right.
    pub(super) fn year_inputs(&self, who: Person, year: i32) -> Option<YearInputs> {
        if !self.has_usable_history() {
            return None;
        }
        let hours = self.work_hours(who);
        let (user_id, days_per_year, first_work_day, carryover, adjustments) = match who {
            Person::Own => (
                self.harvest_user_id,
                self.settings.total_holiday_days_per_year,
                self.settings.first_work_day,
                &self.settings.carryover,
                &*self.overtime_adjustments,
            ),
            Person::Member(id) => {
                let member = self.team_settings.member(id)?;
                (
                    Some(id),
                    member.total_holiday_days_per_year,
                    member.first_work_day,
                    &member.carryover,
                    &member.overtime_adjustments,
                )
            }
        };
        let carried = self.carried_into(who, year, carryover, &hours);
        let is_past = year < self.now.date().year();
        let result = self
            .computed_into(who, year + 1, carryover)
            .filter(|_| is_past);
        Some(YearInputs {
            year,
            user_id,
            holiday_days_per_year: result
                .and_then(|result| result.vacation_days_per_year)
                .unwrap_or(days_per_year),
            hours,
            carried,
            holiday_task_ids: self.vacation_tasks(who)?.to_vec(),
            first_work_day,
            adjustments: adjustments.adjustments_total(year),
            extra_days: self
                .person_pensum(who)
                .filter(|_| first_work_day.is_none_or(|first| first.year() <= year))
                .map_or(0.0, |person| person.extra_vacation.total(year)),
        })
    }

    /// The vacation days of `year` with the carried and the extra ones; `None` when they are not
    /// known.
    pub(crate) fn vacation_entitlement(&self, who: Person, year: i32) -> Option<f64> {
        self.year_inputs(who, year).map(|i| i.total_holiday_days())
    }
}
