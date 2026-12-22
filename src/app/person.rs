//! Whose hours and vacation are calculated, and what a calculation needs to know of them.

use super::EasyHarvest;
use easy_harvest_core::holidays::effective_holiday_days;
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::time::Date;

#[cfg(test)]
mod tests;

/// The signed-in user or a team member by Harvest user id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Person {
    Own,
    Member(i64),
}

/// What the balance and the vacation of one person and year are calculated from.
pub(super) struct YearInputs {
    /// `None` while the signed-in user's profile is not loaded.
    pub(super) user_id: Option<i64>,
    pub(super) hours: WorkHours,
    pub(super) carried: Carried,
    pub(super) holiday_task_ids: Vec<i64>,
    /// The entitlement of the year with the carried days.
    pub(super) total_holiday_days: f64,
    pub(super) first_work_day: Option<Date>,
    /// The sum of the manual overtime adjustments.
    pub(super) adjustments: f64,
}

/// What the year before hands over.
pub(super) struct Carried {
    pub(super) vacation_days: f64,
    pub(super) overtime_hours: f64,
}

impl EasyHarvest {
    /// Whose data the pages show: the viewed team member, else the signed-in user.
    pub(crate) fn shown_person(&self) -> Person {
        self.impersonated_member()
            .map_or(Person::Own, |m| Person::Member(m.harvest_user_id))
    }

    /// The full-time week of the settings with the person's pensum.
    ///
    /// A percentage of 0 or out of range, and a member who does not exist, count as 100 %.
    pub(crate) fn work_hours(&self, who: Person) -> WorkHours {
        let share = match who {
            Person::Own => Some(self.settings.work_percentage),
            Person::Member(id) => self.team_settings.member(id).map(|m| m.work_percentage),
        };
        let percentage = share.and_then(Percentage::new).unwrap_or(Percentage::FULL);
        WorkHours {
            weekly: self.settings.total_weekly_hours,
            pensum: Pensum::constant(percentage),
        }
    }

    /// `None` when the member does not exist.
    pub(super) fn year_inputs(&self, who: Person, year: i32) -> Option<YearInputs> {
        let hours = self.work_hours(who);
        let (user_id, days_per_year, first_work_day, carryover, holiday_task_ids, adjustments) =
            match who {
                Person::Own => (
                    self.harvest_user_id,
                    self.settings.total_holiday_days_per_year,
                    self.settings.first_work_day,
                    &self.settings.carryover,
                    &self.settings.holiday_task_ids,
                    &*self.overtime_adjustments,
                ),
                Person::Member(id) => {
                    let member = self.team_settings.member(id)?;
                    (
                        Some(id),
                        member.total_holiday_days_per_year,
                        member.first_work_day,
                        &member.carryover,
                        &member.holiday_task_ids,
                        &member.overtime_adjustments,
                    )
                }
            };
        let carried = carryover.get(&year).map_or(
            Carried {
                vacation_days: 0.0,
                overtime_hours: 0.0,
            },
            |entry| Carried {
                vacation_days: entry.vacation_days(year, &hours),
                overtime_hours: entry.overtime_hours,
            },
        );
        Some(YearInputs {
            user_id,
            total_holiday_days: effective_holiday_days(
                days_per_year,
                first_work_day,
                carried.vacation_days,
                year,
            ),
            hours,
            carried,
            holiday_task_ids: holiday_task_ids.clone(),
            first_work_day,
            adjustments: adjustments.adjustments_total(year),
        })
    }

    /// The vacation days of `year` with the carried ones; `None` when they are not known.
    pub(crate) fn vacation_entitlement(&self, who: Person, year: i32) -> Option<f64> {
        self.year_inputs(who, year).map(|i| i.total_holiday_days)
    }
}
