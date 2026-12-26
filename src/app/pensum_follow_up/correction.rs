//! Giving the listed bookings of the user their new hours in Harvest: one after the other, each
//! read again right before its change. `update` takes every step, so what a request may have
//! changed is known before it starts, however the correction ends.

use super::listed::{Group, open_bookings};
use super::{BTreeMap, NOT_CONNECTED, State};
use crate::app::Topic;
use crate::app::pensum::stale_after;
use crate::app::{
    EasyHarvest, HarvestClient, Message, PensumMsg, Person, Task, TimeEntry, UpdateTimeEntry,
};
use easy_harvest_core::pensum::{CorrectHours, ROUNDING_HOURS, StaleBooking};
use std::collections::BTreeSet;

/// Which part of a day a booking is, known since a button was pressed for it and as long as it has
/// the hours it had then or got from the app. With other hours someone changed it.
#[derive(Debug, Clone, Copy)]
pub(in crate::app) struct BookedPart {
    is_full_day: bool,
    hours: f64,
    /// The hours of a change whose outcome is not known: the booking has these or still `hours`.
    sent: Option<f64>,
}

impl BookedPart {
    fn is_of(&self, hours: f64) -> bool {
        let is_same = |known: f64| (known - hours).abs() <= ROUNDING_HOURS;
        is_same(self.hours) || self.sent.is_some_and(is_same)
    }
}

/// The known parts by entry.
pub(in crate::app) type BookedParts = BTreeMap<i64, BookedPart>;

/// The correction that runs.
#[derive(Debug)]
pub(super) struct Correction {
    client: HarvestClient,
    user_id: i64,
    /// The list as it was when the button was pressed.
    pub(super) listed: Vec<StaleBooking>,
    /// The bookings the button is for.
    pressed: Vec<StaleBooking>,
    /// How many of them are done or were left alone.
    done: usize,
}

/// What Harvest answered to one step of a correction.
#[derive(Debug, Clone)]
pub(crate) enum CorrectionStep {
    /// Whether the next booking is still as it was listed.
    Read(Result<bool, String>),
    /// The change of the booking.
    Sent(Result<(), FailedChange>),
}

/// Why the change of a booking failed.
#[derive(Debug, Clone)]
pub(crate) struct FailedChange {
    cause: String,
    /// Harvest may have changed it all the same.
    is_unknown: bool,
}

/// Whether `entry` is a full day, where that is known.
pub(super) fn known_part(parts: &BookedParts, entry: &TimeEntry) -> Option<bool> {
    let part = parts.get(&entry.id)?;
    part.is_of(entry.hours).then_some(part.is_full_day)
}

/// Whether Harvest still has `booking` as it was listed.
async fn is_as_listed(
    client: &HarvestClient,
    user_id: i64,
    booking: &StaleBooking,
) -> Result<bool, String> {
    let day = booking.date.iso();
    let entries = client.list_all_time_entries(user_id, &day, &day).await;
    let entries = entries.map_err(|e| crate::app::report(&e))?;
    Ok(entries.iter().any(|entry| {
        entry.id == booking.entry_id
            && entry.task.id == booking.task_id
            && entry.spent_date == day
            && entry.hours.total_cmp(&booking.booked).is_eq()
            && !entry.is_locked
            && !entry.is_running
    }))
}

async fn change_hours(client: &HarvestClient, id: i64, hours: f64) -> Result<(), FailedChange> {
    let update = UpdateTimeEntry {
        project_id: None,
        task_id: None,
        spent_date: None,
        hours: Some(hours),
        notes: None,
    };
    match client.update_time_entry(id, &update).await {
        Ok(_) => Ok(()),
        Err(e) => Err(FailedChange {
            cause: crate::app::report(&e),
            is_unknown: e.outcome_unknown(),
        }),
    }
}

impl Correction {
    /// The next booking with its new hours.
    fn next(&self) -> Option<(&StaleBooking, f64)> {
        open_bookings(self.pressed.get(self.done..)?).next()
    }

    /// Whether `left` still has one of its bookings that could be corrected.
    pub(super) fn is_left_in(&self, left: &[StaleBooking]) -> bool {
        let mut left = open_bookings(left);
        left.any(|(booking, _)| self.pressed.iter().any(|p| p.entry_id == booking.entry_id))
    }
}

impl EasyHarvest {
    /// Gives the listed bookings of the user in `group`, and those of nobody else, their new hours
    /// in Harvest.
    pub(in crate::app) fn correct_bookings(&mut self, group: &Group) -> Task<Message> {
        let who = Person::Own;
        let Some(State::Listed(listed)) = self.follow_up(who).map(|f| &f.state) else {
            return Task::none();
        };
        let listed = listed.clone();
        let in_group = open_bookings(&listed).map(|(booking, _)| booking);
        let pressed: Vec<_> = in_group
            .filter(|&booking| Group::of(booking) == *group)
            .cloned()
            .collect();
        if pressed.is_empty() {
            return Task::none();
        }
        if self.is_installing() {
            self.notices
                .add(Topic::UpdateRuns, crate::app::leaving::UPDATE_RUNS);
            return Task::none();
        }
        let (client, user_id) = match self.own_requests(self.harvest_user_id) {
            Ok(request) => request,
            Err(profile_first) => {
                self.set_follow_up_state(who, State::Unread(NOT_CONNECTED.to_owned()));
                return profile_first;
            }
        };
        // Stale before anything is sent: when the correction ends early, however that happens,
        // the carryovers built on these years are calculated again all the same.
        let this_year = self.now.date().year();
        let years = pressed.iter().map(|booking| booking.date.year());
        let past: BTreeSet<_> = years.filter(|&year| year < this_year).collect();
        let saved = self.by_user().change_history_with_files(|history, files| {
            for &year in &past {
                stale_after(history, who, year, files);
            }
        });
        if self.warn_history_not_saved(saved).is_none() {
            return Task::none();
        }
        // Those from before that no job has counted yet stay.
        self.pensum.corrected_years.extend(past);
        for booking in &pressed {
            if let CorrectHours::Sure { was_full_day, .. } = booking.correct {
                self.remember_part(booking, was_full_day, None);
            }
        }
        self.carryover_jobs.stop(who);
        if let Some(follow_up) = self.pensum.follow_ups.get_mut(&who) {
            follow_up.stopped = None;
            follow_up.state = State::Correcting(Correction {
                client,
                user_id,
                listed,
                pressed,
                done: 0,
            });
        }
        self.read_next_booking()
    }

    /// Remembers the part of `booking` with the hours it is listed with and those that are `sent`.
    fn remember_part(&mut self, booking: &StaleBooking, is_full_day: bool, sent: Option<f64>) {
        let parts = &mut self.pensum.booked_parts;
        let known = parts.get(&booking.entry_id);
        if sent.is_none() && known.is_some_and(|part| part.is_of(booking.booked)) {
            // It may know of a change without an answer.
            return;
        }
        let part = BookedPart {
            is_full_day,
            hours: booking.booked,
            sent,
        };
        parts.insert(booking.entry_id, part);
    }

    /// Harvest answered the change of `booking`: only the hours it has now stay known. When a
    /// booking of an unsure group was refused, the user can still decide otherwise.
    fn settle_part(&mut self, booking: &StaleBooking, is_changed: bool) {
        let parts = &mut self.pensum.booked_parts;
        if !is_changed && matches!(booking.correct, CorrectHours::MaybeRight { .. }) {
            parts.remove(&booking.entry_id);
        } else if let Some(part) = parts.get_mut(&booking.entry_id) {
            let sent = part.sent.take().filter(|_| is_changed);
            part.hours = sent.unwrap_or(part.hours);
        }
    }

    fn correction(&mut self) -> Option<&mut Correction> {
        match &mut self.pensum.follow_ups.get_mut(&Person::Own)?.state {
            State::Correcting(correction) => Some(correction),
            _ => None,
        }
    }

    /// Reads the next booking again, or after the last one the list.
    fn read_next_booking(&mut self) -> Task<Message> {
        let Some(correction) = self.correction() else {
            return Task::none();
        };
        let Some((booking, _)) = correction.next() else {
            return self.read_bookings(Person::Own);
        };
        let (booking, client, user_id) = (
            booking.clone(),
            correction.client.clone(),
            correction.user_id,
        );
        self.request(
            Person::Own,
            async move { is_as_listed(&client, user_id, &booking).await },
            |number, is_same| PensumMsg::CorrectionStep(number, CorrectionStep::Read(is_same)),
        )
    }

    /// Goes on with the correction after the answer `number`.
    pub(in crate::app) fn on_correction_step(
        &mut self,
        number: u64,
        step: CorrectionStep,
    ) -> Task<Message> {
        if !self.is_awaited(Person::Own, number) {
            return Task::none();
        }
        self.leaving.steps.step();
        // Another computer may have changed the hours: then these are the wrong ones to send.
        let is_current = self.follow_up(Person::Own).is_some();
        let scope = self.vacation_scope(Person::Own);
        let Some(correction) = self.correction() else {
            return Task::none();
        };
        let Some((booking, hours)) = correction.next() else {
            return Task::none();
        };
        let booking = booking.clone();
        let is_vacation = scope.is_some_and(|s| s.covers(booking.task_id, booking.date));
        match step {
            CorrectionStep::Read(Ok(true)) if is_current && is_vacation => {
                return self.send_hours(&booking, hours);
            }
            CorrectionStep::Read(Ok(_)) => correction.done += 1,
            CorrectionStep::Read(Err(cause)) => self.stop_correction(&booking, &cause),
            CorrectionStep::Sent(Ok(())) => {
                correction.done += 1;
                self.settle_part(&booking, true);
            }
            CorrectionStep::Sent(Err(failed)) => {
                if !failed.is_unknown {
                    self.settle_part(&booking, false);
                }
                self.stop_correction(&booking, &failed.cause);
            }
        }
        if !is_current {
            // The job counts what it changed.
            self.drop_outdated_follow_up(Person::Own);
            return self.follow_correction();
        }
        self.read_next_booking()
    }

    fn send_hours(&mut self, booking: &StaleBooking, hours: f64) -> Task<Message> {
        if let CorrectHours::Sure { was_full_day, .. }
        | CorrectHours::MaybeRight { was_full_day, .. } = booking.correct
        {
            self.remember_part(booking, was_full_day, Some(hours));
        }
        self.mark_booked_pages_stale();
        let Some(correction) = self.correction() else {
            return Task::none();
        };
        let (client, id) = (correction.client.clone(), booking.entry_id);
        self.request(
            Person::Own,
            async move { change_hours(&client, id, hours).await },
            |number, sent| PensumMsg::CorrectionStep(number, CorrectionStep::Sent(sent)),
        )
    }

    /// Leaves the bookings from `booking` on alone and says why.
    fn stop_correction(&mut self, booking: &StaleBooking, cause: &str) {
        if let Some(correction) = self.correction() {
            correction.done = correction.pressed.len();
        }
        let date = booking.date.swiss();
        let text = format!("The correction stopped at {date}: {cause}");
        if let Some(follow_up) = self.pensum.follow_ups.get_mut(&Person::Own) {
            follow_up.stopped = Some(text.clone());
        }
        self.leaving.note_failure(Topic::Correction, text);
    }
}
