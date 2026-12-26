//! An own booking of a past year that is created, changed or deleted after the carryovers were
//! calculated.

use super::pensum::{old_carryover, stale_after, typed_years_of};
use super::{EasyHarvest, Message, Person, Task, Topic};
use easy_harvest_core::time::Date;
use std::collections::BTreeSet;

/// How that line ends.
const RECALCULATE: &str =
    "\u{201c}Recalculate All\u{201d} in the settings counts it and calculates all years again.";

/// Its end when nothing calculates the year: without a start day nobody knows what it began with.
const ENTER: &str = "Enter the right figure in the settings, under Carryover.";

impl EasyHarvest {
    /// After an own booking on `date` was created, changed or deleted: calculates the carryovers
    /// from a past year on again. One that was taken over from an older version stays, and the
    /// banner says what it does not count.
    pub(super) fn follow_own_booking(&mut self, date: Date) -> Task<Message> {
        let who = Person::Own;
        let (year, this_year) = (date.year(), self.now.date().year());
        if year < this_year {
            self.read_past_years_again(who);
        }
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
        if year >= this_year || is_before_start {
            return Task::none();
        }
        // Nothing of it goes beyond the next figure the user has typed. When that is the one into the
        // next year, only the figure below it is marked, for the day the typed one goes.
        let is_typed = typed.contains(&(year + 1));
        let next_typed = typed.range(year + 1..).next().copied();
        let reach = year + 1..next_typed.unwrap_or(this_year + 1);
        let wrong = self.wrong_years(who);
        let taken_over = person
            .carryover
            .range(reach)
            .find(|(into, result)| result.adopted && !wrong.contains(&(**into - 1)));
        if let Some((into, _)) = taken_over {
            let first_known = person.carryover.keys().chain(&typed).min();
            let is_calculated = current.first_work_day.is_some() || first_known != Some(into);
            let line = format!(
                "Your change in {year} is not in the carryover into {into}, which was taken over \
                 from an older version. {}",
                if is_calculated { RECALCULATE } else { ENTER }
            );
            let topic = Topic::NotCounted {
                into: *into,
                is_calculated,
            };
            self.notices.add(topic, line);
            return Task::none();
        }
        let saved = self.change_history_with_files(|history, files| {
            stale_after(history, who, year, files);
        });
        if self.warn_history_not_saved(saved).is_some() && !is_typed {
            self.start_carryover_job(who)
        } else {
            Task::none()
        }
    }

    /// After the carryovers of the user into `years` were calculated with every booking.
    pub(super) fn forget_counted(&mut self, years: &BTreeSet<i32>) {
        self.notices.remove_where(
            |topic| matches!(topic, Topic::NotCounted { into, .. } if years.contains(&into)),
        );
    }

    /// Before "Recalculate All" counts them: removes the lines about changes that do not count.
    pub(super) fn forget_not_counted(&mut self) {
        self.notices.remove_where(|topic| {
            matches!(
                topic,
                Topic::NotCounted {
                    is_calculated: true,
                    ..
                }
            )
        });
    }

    /// After another start day was saved: nothing that was taken over is left before it, and every
    /// year after it is calculated again.
    pub(super) fn forget_taken_over(&mut self) {
        self.notices
            .remove_where(|topic| matches!(topic, Topic::NotCounted { .. }));
    }
}
