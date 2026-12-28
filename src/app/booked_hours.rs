//! The hours booked on the shown day while a Harvest timer may be running, and which pages must
//! reload after a booking.

use super::entry_save::{QuickChange, SaveError};
use super::{EasyHarvest, Message, Page, Task, TimeEntry};
use crate::app::Topic;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::state::work_day::in_whole_minutes;
use easy_harvest_core::time::{Date, Timestamp};
use std::collections::{BTreeMap, BTreeSet};

#[cfg(test)]
mod tests;

/// Booking state of the day page.
#[derive(Debug, Clone)]
pub(crate) struct BookingState {
    /// The number of the last create or update request; only ever increased.
    pub last_request: u64,
    /// When the hours of the running entry were last read from Harvest.
    pub hours_read_at: Timestamp,
    /// The entries whose deletion Harvest has not answered yet, with their dates.
    deleting: BTreeMap<i64, Date>,
    /// The entries whose timer Harvest was asked to start or stop and has not answered yet.
    pub(super) timers_under_way: BTreeSet<i64>,
}

impl BookingState {
    #[must_use]
    pub(crate) fn new(now: Timestamp) -> Self {
        Self {
            last_request: 0,
            hours_read_at: now,
            deleting: BTreeMap::new(),
            timers_under_way: BTreeSet::new(),
        }
    }

    /// Notes the request that deletes entry `id` of `date`; `false` when one is on its way.
    pub(super) fn start_deletion(&mut self, id: i64, date: Date) -> bool {
        self.deleting.insert(id, date).is_none()
    }

    /// Harvest has answered the request that deletes entry `id` with `result`; returns its date
    /// when it can be gone.
    pub(super) fn end_deletion(&mut self, id: i64, result: &Result<(), SaveError>) -> Option<Date> {
        let date = self.deleting.remove(&id);
        date.filter(|_| !matches!(result, Err(SaveError::Refused(_))))
    }

    /// Forgets the changes of the account that was left: their answers do not count any more.
    pub(super) fn forget_changes(&mut self) {
        self.deleting.clear();
        self.timers_under_way.clear();
    }
}

/// What Harvest said that a person has booked in `year`.
#[derive(Debug, Clone)]
pub(crate) struct YearBookings {
    pub year: i32,
    pub hours: BookedHours,
    /// The day of the request: what was booked later is not in them.
    asked_on: Date,
}

impl YearBookings {
    pub(crate) const fn new(year: i32, hours: BookedHours, asked_on: Date) -> Self {
        Self {
            year,
            hours,
            asked_on,
        }
    }

    /// The day up to which a balance can count them: `today`, once they are of today.
    pub(crate) fn count_until(&self, today: Date) -> Date {
        self.asked_on.min(today)
    }
}

impl EasyHarvest {
    /// Whether the request that deletes entry `id` has no answer yet.
    pub(crate) fn is_deleting_entry(&self, id: i64) -> bool {
        self.booking.deleting.contains_key(&id)
    }

    /// The hours of `entry` now: a running one has grown since Harvest sent its hours.
    pub(crate) fn live_hours(&self, entry: &TimeEntry) -> f64 {
        if !entry.is_running {
            return entry.hours;
        }
        let seconds = self
            .now_stamp
            .seconds_since(self.booking.hours_read_at)
            .max(0);
        // Saturates after 68 years; avoids a cast.
        entry.hours + f64::from(i32::try_from(seconds).unwrap_or(i32::MAX)) / 3600.0
    }

    /// The hours booked on the shown day, a running timer included.
    pub(crate) fn booked_hours(&self) -> f64 {
        self.entries.iter().map(|e| self.live_hours(e)).sum()
    }

    /// The booked hours that are compared with the recorded work time: all but vacation, in which
    /// nobody works.
    pub(crate) fn booked_work_hours(&self) -> f64 {
        self.work_hours_without(None)
    }

    /// [`Self::booked_work_hours`] without the entry `left_out`.
    fn work_hours_without(&self, left_out: Option<i64>) -> f64 {
        let is_counted = |e: &&TimeEntry| Some(e.id) != left_out && !self.is_vacation(e);
        let hours = |e: &TimeEntry| {
            if e.is_running {
                self.live_hours(e)
            } else {
                in_whole_minutes(e.hours)
            }
        };
        self.entries.iter().filter(is_counted).map(hours).sum()
    }

    /// Whether `entry` is on one of the user's own vacation tasks.
    fn is_vacation(&self, entry: &TimeEntry) -> bool {
        self.settings.holiday_task_ids.contains(&entry.task.id)
    }

    /// The recorded work time of the shown day that no entry covers yet, leaving out vacation and
    /// the entry being edited. It follows the work-day timer, not the expected daily hours: bookings
    /// should match what was worked.
    pub(crate) fn hours_to_fill(&self) -> f64 {
        let editing = self.entry_form.as_ref().and_then(|f| f.editing_id);
        let booked = self.work_hours_without(editing);
        self.work_day_store
            .get_or_default(self.current_date)
            .unbooked_hours(booked, self.now_stamp, &self.zone)
    }

    /// Another timer was started, so Harvest has stopped every other one: the entries keep the hours
    /// they have now, and one of an earlier day has ended too.
    pub(super) fn stop_other_timers(&mut self) -> Task<Message> {
        let earlier = self.running_since.take().map(|timer| timer.date);
        let running = self.entries.iter().filter(|e| e.is_running);
        let running: Vec<_> = running.map(|e| (e.clone(), self.live_hours(e))).collect();
        let mut stopped = earlier;
        for (entry, hours) in running {
            stopped = stopped.or(Date::parse_iso(&entry.spent_date));
            let ended = TimeEntry {
                hours,
                is_running: false,
                ..entry.clone()
            };
            self.apply_booking_to_budgets(Some(&entry), Some(&ended));
            if let Some(slot) = self.entries.iter_mut().find(|e| e.id == ended.id) {
                *slot = ended;
            }
        }
        self.booking.hours_read_at = self.now_stamp;
        if let Some(date) = stopped {
            self.follow_own_booking(date);
        }
        // Nobody knows the hours of a timer from an earlier day.
        if earlier.is_some() {
            self.reload_budgets()
        } else {
            Task::none()
        }
    }

    /// After a booking, or a new day: the Vacation, Billable, Projects and Bookings pages load
    /// again when they are next opened.
    pub(super) fn mark_booked_pages_stale(&mut self) {
        self.vacation.stale = true;
        self.billable.stale = true;
        self.project_tracking.stale = true;
        self.bookings.stale = true;
    }

    /// What Harvest answered to a change of an own booking, for the page to take over. A failure
    /// is told in the banner; Harvest can have made the change all the same, so the other pages load
    /// again. `None` also while a member of the team is shown: the lists hold their bookings.
    pub(super) fn take_own_answer<T>(
        &mut self,
        topic: Topic,
        change: QuickChange,
        result: Result<T, SaveError>,
    ) -> Option<T> {
        self.mark_booked_pages_stale();
        match &result {
            Ok(_) => {
                self.notices.remove(topic);
                // What the timer does now is known, whatever was said about it before.
                if let Topic::TimerStart(id) | Topic::TimerStop(id) = topic {
                    self.notices.remove(Topic::TimerStart(id));
                    self.notices.remove(Topic::TimerStop(id));
                }
            }
            Err(e) => self.notices.tell(topic, change.failed(e)),
        }
        self.leaving.is_update_left_to_user |= result.is_err();
        result.ok().filter(|_| self.impersonating.is_none())
    }

    /// Asks for the shown day again when nobody knows whether Harvest made the change; another
    /// person's day does not show it.
    pub(super) fn look_at_unconfirmed<T>(
        &mut self,
        result: &Result<T, SaveError>,
    ) -> Task<Message> {
        if self.impersonating.is_none() && matches!(result, Err(SaveError::Unconfirmed(_))) {
            self.reload_day()
        } else {
            Task::none()
        }
    }

    /// After a new day: the pages that count up to today load again too when they are next opened.
    pub(super) fn mark_figures_stale(&mut self) {
        // Planned vacation turns into used vacation, and so on.
        self.mark_booked_pages_stale();
        self.stats.stale = true;
        self.team.stale = true;
    }

    /// Reloads the open page if it is stale.
    pub(super) fn reload_stale_page(&mut self) -> Task<Message> {
        let page = self.page.clone();
        match page {
            Page::Vacation | Page::Billable | Page::ProjectTracking
                if self.harvest_user_id.is_some() =>
            {
                self.dispatch_page_load(&page)
            }
            _ => self.reload_stale_figures(),
        }
    }

    /// Reloads the open page if it counts up to today and its bookings are of another day, or
    /// could not be read.
    pub(super) fn reload_stale_figures(&mut self) -> Task<Message> {
        match self.page {
            _ if self.harvest_user_id.is_none() => Task::none(),
            Page::Stats if self.stats.stale => self.load_stats(),
            Page::Team if self.team.stale => self.on_team_refresh(),
            Page::Team => self.load_failed_cards(),
            _ => Task::none(),
        }
    }
}
