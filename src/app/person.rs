//! Whose hours and vacation are calculated, and what a calculation needs to know of them.

use easy_harvest_core::show::{Decimals, unsigned};

use super::pensum::old_percentage;
use super::{EasyHarvest, Load};
use easy_harvest_core::carryover::{Facts, YearFacts, YearStarts, year_starts};
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::employment::Employment;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::Date;

#[cfg(test)]
mod tests;

/// The signed-in user or a team member by Harvest user id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Person {
    Own,
    Member(i64),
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

/// What the years of a person are calculated from, besides the overtime adjustments and the bookings.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entered {
    pub employment: Employment,
    pub weekly_hours: f64,
    pub vacation_tasks: Vec<i64>,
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

    pub(super) fn first_work_day(&self, who: Person) -> Option<Date> {
        match who {
            Person::Own => self.settings.first_work_day,
            Person::Member(id) => self.team_settings.member(id)?.first_work_day,
        }
    }

    /// Calls `read` with the facts of `who`; `None` while they are not known.
    pub(super) fn with_facts<T>(
        &self,
        who: Person,
        read: impl FnOnce(&Facts<'_>) -> T,
    ) -> Option<T> {
        let entered = Entered {
            employment: self.employment_of(who)?,
            weekly_hours: self.settings.total_weekly_hours,
            vacation_tasks: self.vacation_tasks(who)?.to_vec(),
        };
        self.with_entered(who, &entered, read)
    }

    /// [`Self::with_facts`] with `entered` in the place of what is saved.
    pub(super) fn with_entered<T>(
        &self,
        who: Person,
        entered: &Entered,
        read: impl FnOnce(&Facts<'_>) -> T,
    ) -> Option<T> {
        let adjustments = match who {
            Person::Own => &*self.overtime_adjustments,
            Person::Member(id) => &self.team_settings.member(id)?.overtime_adjustments,
        };
        let years = adjustments.years.keys();
        let adjustments = years.map(|&year| (year, adjustments.adjustments_total(year)));
        Some(read(&Facts {
            employment: &entered.employment,
            weekly_hours: entered.weekly_hours,
            vacation_tasks: &entered.vacation_tasks,
            adjustments: &adjustments.collect(),
        }))
    }

    /// What each year of `who` starts with, up to this one; `None` while the facts are not known.
    pub(crate) fn year_starts_of(&self, who: Person) -> Option<YearStarts> {
        let this_year = self.now.date().year();
        self.with_facts(who, |facts| year_starts(facts, self.booked(who), this_year))
    }

    /// What `year` of `who` is calculated from, besides its bookings. `None` for somebody who is not
    /// in the team, while the facts are not known, and while a year before it is not loaded.
    pub(super) fn year_inputs(&self, who: Person, year: i32) -> Option<YearFacts> {
        let this_year = self.now.date().year();
        let inputs = self.with_facts(who, |facts| {
            let starts = year_starts(facts, self.booked(who), this_year);
            Some(facts.year(year, starts.start_of(year)?))
        });
        inputs.flatten()
    }

    /// [`Self::year_inputs`] with the reason when there are none.
    pub(super) fn year_of(&self, who: Person, year: i32) -> Load<YearFacts> {
        match self.year_inputs(who, year) {
            Some(inputs) => Load::Loaded(inputs),
            None => self.without_years(who),
        }
    }

    /// What is shown in place of a figure of `who` that is not known.
    pub(super) fn without_years<T>(&self, who: Person) -> Load<T> {
        if !self.has_usable_history() {
            Load::NotLoaded
        } else if self.are_years_coming(who) {
            Load::LoadingYears
        } else {
            Load::YearsMissing
        }
    }

    /// The vacation days of `year` with the carried and the extra ones; `None` when they are not
    /// known.
    pub(crate) fn vacation_entitlement(&self, who: Person, year: i32) -> Option<f64> {
        self.year_inputs(who, year).map(|inputs| inputs.entitlement)
    }

    /// `days` of vacation, also in hours with those of a day of today.
    pub(crate) fn vacation_text(&self, who: Person, days: f64) -> String {
        vacation_text(days, self.work_hours(who).daily_hours(self.now.date()))
    }
}
