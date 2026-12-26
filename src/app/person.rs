//! Whose hours and vacation are calculated, and what a calculation needs to know of them.

use easy_harvest_core::show::{Decimals, unsigned};

use super::pensum::{Beside, entry};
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
pub(super) fn vacation_text(days: f64, daily_hours: Option<f64>) -> String {
    let text = format!("{}d", unsigned(days, Decimals::Two));
    let Some(daily_hours) = daily_hours else {
        return text;
    };
    let hours = unsigned(days * daily_hours, Decimals::Two);
    format!("{text} ({hours}h)")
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

    /// The full-time week of the settings with the pensum of the person; `None` while one of them is
    /// not known. The corrections and the team say nothing about it.
    pub(crate) fn work_hours(&self, who: Person) -> Option<WorkHours> {
        if self.pensum.problem_of(Beside::Settings).is_some() {
            return None;
        }
        if let Person::Member(id) = who {
            self.team_settings.member(id)?;
        }
        let known = entry(self.pensum.facts.as_ref().ok()?, who)?;
        Some(WorkHours {
            weekly: self.settings.total_weekly_hours,
            pensum: known.pensum.clone(),
        })
    }

    pub(crate) fn first_work_day(&self, who: Person) -> Option<Date> {
        self.facts_of(who)?.first_work_day
    }

    /// Calls `read` with the facts of `who`; `None` while they are not known.
    pub(super) fn with_facts<T>(
        &self,
        who: Person,
        read: impl FnOnce(&Facts<'_>) -> T,
    ) -> Option<T> {
        let entered = Entered {
            employment: self.facts_of(who)?.clone(),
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
        if !self.has_usable_facts() {
            Load::NotLoaded
        } else if let Some(why) = self.facts_notice_of(who) {
            Load::NoEntry(why)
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

    /// `days` of vacation, also in hours with those of a day of today when they are known.
    pub(crate) fn vacation_text(&self, who: Person, days: f64) -> String {
        let hours = self.work_hours(who);
        let daily_hours = hours.map(|hours| hours.daily_hours(self.now.date()));
        vacation_text(days, daily_hours)
    }
}
