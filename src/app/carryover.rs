//! What each year starts with, as the settings list it: the calculated years and the figures, which
//! the user can delete. Also the first work day of a member.

use std::collections::BTreeSet;

use super::{EasyHarvest, ListEntry, Load, Person};
use easy_harvest_core::carryover::{Origin, YearStart};
use easy_harvest_core::state::employment::{Employment, FigureOrigin};
use easy_harvest_core::time::Date;

#[cfg(test)]
pub(super) mod tests;

/// A year in the list of the carryovers.
#[derive(Debug, Clone, Copy)]
pub(crate) struct CarryoverRow {
    pub(crate) year: i32,
    /// The user has entered it.
    pub(crate) is_typed: bool,
    /// It is a figure, so it can be deleted: the other years are calculated.
    pub(crate) is_figure: bool,
    pub(crate) start: Load<YearStart>,
}

impl EasyHarvest {
    /// The carryovers of `who`, the newest one first: into each year since the first one, and every
    /// figure. `None` while the history cannot be used.
    pub(crate) fn carryover_rows(&self, who: Person) -> Option<Vec<CarryoverRow>> {
        let (known, starts) = (self.employment_of(who)?, self.year_starts_of(who)?);
        let mut years: BTreeSet<_> = known.figures.keys().copied().collect();
        if let Some(first) = known.first_work_day {
            years.extend(first.year()..=self.now.date().year());
        }
        let rows = years.into_iter().rev().map(|year| {
            let figure = known.figures.get(&year);
            let start = starts.start_of(year);
            CarryoverRow {
                year,
                is_typed: figure.is_some_and(|figure| figure.origin == FigureOrigin::Typed),
                is_figure: figure.is_some(),
                start: start.map_or_else(|| self.without_years(who), Load::Loaded),
            }
        });
        Some(rows.collect())
    }

    /// The facts of `who` for a change. While the history cannot be used the banner says so.
    fn facts_to_change(&mut self, who: Person) -> Option<Employment> {
        if let Some(notice) = self.history_notice() {
            self.notices.add(super::Topic::History, notice);
        }
        self.employment_of(who)
    }

    /// "Recalculate All": the figures that were taken over go, the bookings are read again, and all
    /// years are calculated. Without a start day nothing could take the place of the figures.
    pub(super) fn on_carryover_reset(&mut self, who: Person) {
        let Some(mut known) = self.facts_to_change(who) else {
            return;
        };
        if known.first_work_day.is_none() {
            return;
        }
        known.recalculate_all(self.now.date().year());
        if self.store_employment(who, &known) {
            self.settle_not_counted();
            self.read_past_years_again(who);
        }
    }

    /// Removes the figure of `year`: from now on it is calculated.
    pub(super) fn on_carryover_delete(&mut self, who: Person, year: i32) {
        self.close_delete_question(who, ListEntry::Carryover(year));
        let Some(mut known) = self.facts_to_change(who) else {
            return;
        };
        if known.figures.remove(&year).is_some() && self.store_employment(who, &known) {
            self.note_not_counted(who, year..=year);
        }
    }

    /// Saves the first work day of a member. Returns whether it is saved.
    pub(super) fn set_member_first_work_day(&mut self, id: i64, day: Date) -> bool {
        let who = Person::Member(id);
        let carried = self.start_into(who, day.year());
        let Some(mut known) = self.facts_to_change(who) else {
            return false;
        };
        let is_new = known.first_work_day != Some(day);
        known.enter_first_work_day(day, carried);
        let is_saved = self.store_employment(who, &known);
        if is_saved && is_new {
            self.note_not_counted(who, day.year()..=day.year());
        }
        is_saved
    }

    /// What `year` of `who` starts with; `None` while that is not known.
    pub(super) fn start_into(&self, who: Person, year: i32) -> Option<YearStart> {
        self.year_starts_of(who)?.start_of(year)
    }

    /// The first year of a member that cannot be calculated because their start day is missing: one
    /// after a figure that has none itself.
    pub(crate) fn waits_for_start(&self, id: i64) -> Option<i32> {
        let known = self.employment_of(Person::Member(id))?;
        let (None, Some(&first)) = (known.first_work_day, known.figures.keys().next()) else {
            return None;
        };
        (first..=self.now.date().year()).find(|year| !known.figures.contains_key(year))
    }

    /// Whether the card of the member says that they have no start day: not while a figure is
    /// carried into this year, which is right.
    pub(crate) fn misses_start(&self, id: i64) -> bool {
        let who = Person::Member(id);
        if self.first_work_day(who).is_some() {
            return false;
        }
        let start = self.start_into(who, self.now.date().year());
        start.is_some_and(|start| start.origin == Origin::Nothing || is_nothing(&start))
    }
}

/// Whether it is two zeros.
pub(super) fn is_nothing(start: &YearStart) -> bool {
    start.overtime_hours == 0.0 && start.vacation_days == 0.0
}
