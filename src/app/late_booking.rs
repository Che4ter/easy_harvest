//! An own booking of a past year that is created, changed or deleted after the carryovers were
//! calculated.

use super::pensum::{entry_mut, mark_from, old_carryover, typed_years_of};
use super::startup::{append_banner_once, remove_banner_lines};
use super::{EasyHarvest, Message, Person, Task};
use easy_harvest_core::time::Date;
use std::collections::BTreeSet;

/// In the line about a change that does not count.
const TAKEN_OVER: &str = "which was taken over from an older version.";

/// How that line ends.
const RECALCULATE: &str =
    "\u{201c}Recalculate All\u{201d} in the settings counts it and calculates all years again.";

/// Its end when nothing calculates the year: without a start day nobody knows what it began with.
const ENTER: &str = "Enter the right figure in the settings, under Carryover.";

/// The part of that line about the carryover into the year `into`.
fn not_counted_into(into: i32) -> String {
    format!("the carryover into {into}, {TAKEN_OVER}")
}

impl EasyHarvest {
    /// After an own booking on `date` was created, changed or deleted: calculates the carryovers
    /// from a past year on again. One that was taken over from an older version stays, and the
    /// banner says what it does not count.
    pub(super) fn follow_own_booking(&mut self, date: Date) -> Task<Message> {
        let who = Person::Own;
        let (year, this_year) = (date.year(), self.now.date().year());
        let (Some(person), Some((current, old))) = (
            self.person_pensum(who),
            old_carryover(who, &self.settings, &self.team_settings),
        ) else {
            return Task::none();
        };
        let typed = typed_years_of(person, current.first_work_day, old);
        let is_before_start = current
            .first_work_day
            .is_some_and(|first| year < first.year());
        if year >= this_year || is_before_start || typed.contains(&(year + 1)) {
            return Task::none();
        }
        let is_marked = |year| person.recalculate_from.is_some_and(|mark| mark <= year);
        let taken_over = person
            .carryover
            .range(year + 1..=this_year)
            .find(|(into, result)| {
                result.adopted && !typed.contains(into) && !is_marked(**into - 1)
            });
        if let Some((into, _)) = taken_over {
            let first_known = person.carryover.keys().chain(&typed).min();
            let is_calculated = current.first_work_day.is_some() || first_known != Some(into);
            let line = format!(
                "Your change in {year} is not in {} {}",
                not_counted_into(*into),
                if is_calculated { RECALCULATE } else { ENTER }
            );
            append_banner_once(&mut self.error_banner, &line);
            return Task::none();
        }
        let is_saved = self.change_history_or_warn(|history| {
            if let Some(person) = entry_mut(history, who) {
                mark_from(person, Some(year));
            }
        });
        if is_saved {
            self.start_carryover_job(who)
        } else {
            Task::none()
        }
    }

    /// After the carryovers of the user into `years` were calculated with every booking.
    pub(super) fn forget_counted(&mut self, years: &BTreeSet<i32>) {
        remove_banner_lines(&mut self.error_banner, |line| {
            years
                .iter()
                .any(|&into| line.contains(&not_counted_into(into)))
        });
    }

    /// Before "Recalculate All" counts them: removes the lines about changes that do not count.
    pub(super) fn forget_not_counted(&mut self) {
        remove_banner_lines(&mut self.error_banner, |line| line.ends_with(RECALCULATE));
    }

    /// After another start day was saved: nothing that was taken over is left before it, and every
    /// year after it is calculated again.
    pub(super) fn forget_taken_over(&mut self) {
        remove_banner_lines(&mut self.error_banner, |line| line.contains(TAKEN_OVER));
    }
}
