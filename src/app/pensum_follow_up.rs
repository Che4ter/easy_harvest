//! What to look at after a saved pensum change: vacation that is still booked with the old hours,
//! which the user can correct in Harvest, and what was entered by hand in the years it affects.

use super::pensum::{entry_mut, mark_from, typed_years};
use super::{
    EasyHarvest, HarvestClient, Message, Page, PensumMsg, Person, Task, TimeEntry, UpdateTimeEntry,
};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{ROUNDING_HOURS, StaleBooking, WorkHours, stale_bookings};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::time::Date;
use std::collections::BTreeMap;

mod listed;
#[cfg(test)]
mod tests;

pub use listed::Group;
use listed::{ListedFollowUp, by_hand_lines, open_bookings};

const NOT_CONNECTED: &str = "Harvest is not connected yet";

/// Where the search for bookings of the old hours stands.
#[derive(Debug)]
enum State {
    Reading,
    /// With the reason.
    Unread(String),
    Listed(Vec<StaleBooking>),
    /// With the list as it was when the correction started.
    Correcting(Vec<StaleBooking>),
    /// The hours were changed in another way since. Nothing is shown until the next saved change
    /// compares with the earlier hours again.
    Outdated,
}

/// The hours a correction sent for a booking.
#[derive(Debug, Clone, Copy)]
struct Corrected {
    hours: f64,
    /// How many earlier hours there were. With the hours sent the booking has nothing to do with
    /// those any more, although it can be a full or half day of them again.
    settled: usize,
}

/// What is known after the saved changes of one person. It is not stored.
#[derive(Debug)]
pub(super) struct FollowUp {
    /// The number of its last request; an answer with another one is dropped.
    number: u64,
    /// The hours before each change since the last list that was finished or closed, newest first.
    before: Vec<WorkHours>,
    after: WorkHours,
    state: State,
    /// By entry.
    corrected: BTreeMap<i64, Corrected>,
    /// Why the last correction stopped.
    stopped: Option<String>,
    /// Dropping it stops the requests.
    requests: Option<iced::task::Handle>,
}

/// What a correction did.
#[derive(Debug, Clone)]
pub struct Correction {
    /// The entries it sent, also one that failed: Harvest may have changed it all the same.
    sent: Vec<(i64, Corrected)>,
    stopped: Option<String>,
    /// What Harvest holds after it.
    left: Result<Vec<StaleBooking>, String>,
}

/// What a reading asks Harvest for and compares the answer with.
#[derive(Debug)]
struct Reading {
    /// `None` while the user's profile is not loaded.
    user_id: Option<i64>,
    /// One range per year, in order.
    years: Vec<(Date, Date)>,
    task_ids: Vec<i64>,
    before: Vec<WorkHours>,
    after: WorkHours,
    corrected: BTreeMap<i64, Corrected>,
}

/// From `first` to the end of next year, one range per year.
fn years_since(first: Date, today: Date) -> Vec<(Date, Date)> {
    (first.year()..=today.year() + 1)
        .filter_map(Date::year_bounds)
        .map(|(start, end)| (start.max(first), end))
        .collect()
}

impl Reading {
    /// The earlier hours `entry` can still have.
    fn hours_before(&self, entry: &TimeEntry) -> &[WorkHours] {
        let corrected = self.corrected.get(&entry.id);
        let settled = corrected
            .filter(|corrected| (corrected.hours - entry.hours).abs() <= ROUNDING_HOURS)
            .map_or(0, |corrected| corrected.settled);
        let newer = self.before.len().saturating_sub(settled);
        self.before.get(..newer).unwrap_or_default()
    }

    /// Reads the years one after the other.
    async fn run(&self, client: &HarvestClient, user_id: i64) -> Result<Vec<StaleBooking>, String> {
        let mut found = Vec::new();
        for (from, to) in &self.years {
            let entries = client
                .list_all_time_entries(user_id, &from.iso(), &to.iso())
                .await
                .map_err(|e| super::report(&e))?;
            let before = |entry: &TimeEntry| self.hours_before(entry);
            found.extend(stale_bookings(
                &entries,
                &self.task_ids,
                before,
                &self.after,
            ));
        }
        Ok(found)
    }
}

/// Reads the bookings again, corrects those that are still as `pressed`, one after the other up to
/// the first error, and reads what is left.
async fn correct(
    client: &HarvestClient,
    user_id: i64,
    mut reading: Reading,
    pressed: &[StaleBooking],
) -> Correction {
    let mut correction = Correction {
        sent: Vec::new(),
        stopped: None,
        left: reading.run(client, user_id).await,
    };
    let Ok(now) = &correction.left else {
        return correction;
    };
    for (booking, hours) in open_bookings(now).filter(|(booking, _)| pressed.contains(booking)) {
        let update = UpdateTimeEntry {
            project_id: None,
            task_id: None,
            spent_date: None,
            hours: Some(hours),
            notes: None,
        };
        let settled = reading.before.len();
        let corrected = Corrected { hours, settled };
        correction.sent.push((booking.entry_id, corrected));
        if let Err(e) = client.update_time_entry(booking.entry_id, &update).await {
            let date = booking.date.swiss();
            let cause = super::report(&e);
            correction.stopped = Some(format!("The correction stopped at {date}: {cause}"));
            break;
        }
    }
    if !correction.sent.is_empty() {
        reading.corrected.extend(correction.sent.iter().copied());
        correction.left = reading.run(client, user_id).await;
    }
    let is_pressed = |id| pressed.iter().any(|booking| booking.entry_id == id);
    if let Ok(left) = &correction.left
        && !open_bookings(left).any(|(booking, _)| is_pressed(booking.entry_id))
    {
        correction.stopped = None;
    }
    correction
}

impl FollowUp {
    fn is_correcting(&self) -> bool {
        matches!(self.state, State::Correcting(_))
    }

    /// Whether nothing was left to correct, also by hand in Harvest.
    fn is_finished(&self) -> bool {
        matches!(&self.state, State::Listed(bookings) if bookings.is_empty())
    }

    /// The bookings, problems and buttons.
    fn listed(&self) -> ListedFollowUp {
        let mut listed = ListedFollowUp {
            problems: self.stopped.iter().cloned().collect(),
            ..ListedFollowUp::default()
        };
        match &self.state {
            State::Reading => listed.running = Some("Looking for vacation with the old hours"),
            State::Unread(cause) => {
                let problem = format!("The booked vacation could not be read: {cause}");
                listed.problems.push(problem);
                listed.can_try_again = true;
            }
            State::Listed(bookings) => listed.add_bookings(bookings, &self.after),
            State::Correcting(bookings) => {
                listed.add_bookings(bookings, &self.after);
                listed.take_buttons();
                listed.running = Some("The bookings are being corrected");
            }
            State::Outdated => {}
        }
        listed
    }
}

impl EasyHarvest {
    /// What was found after the last change of `who`, as long as their hours are still those of
    /// that change: another computer may have changed them too.
    fn follow_up(&self, who: Person) -> Option<&FollowUp> {
        let follow_up = self.pensum.follow_ups.get(&who)?;
        let is_outdated =
            matches!(follow_up.state, State::Outdated) || follow_up.after != self.work_hours(who);
        (!is_outdated).then_some(follow_up)
    }

    /// The first year the app has something of `who` for: the one before the first carryover, or
    /// the first with an adjustment; this year when there is neither.
    fn first_known_year(&self, who: Person) -> i32 {
        let (adjustments, old) = self.entered_by_hand(who).unzip();
        let computed = self
            .person_pensum(who)
            .map(|person| person.carryover.keys());
        let computed = computed.into_iter().flatten().copied();
        let typed = old.map(typed_years).into_iter().flatten();
        let carried_from = computed.chain(typed).map(|into| into - 1);
        let adjusted = adjustments
            .into_iter()
            .flat_map(|a| a.years.keys().copied());
        let known = carried_from.chain(adjusted).min();
        known.map_or(self.now.date().year(), |year| {
            year.min(self.now.date().year())
        })
    }

    /// The first day on which `after` gives other hours than one of `before`; `None` without any.
    fn first_changed_day(
        &self,
        who: Person,
        before: &[WorkHours],
        after: &WorkHours,
    ) -> Option<Date> {
        let first_work_day = self.first_work_day(who);
        let first_of = |before: &WorkHours| {
            let periods = before.pensum.changed_periods(&after.pensum, first_work_day);
            let first = periods.first()?.from;
            first.or_else(|| Date::new(self.first_known_year(who), 1, 1))
        };
        before.iter().filter_map(first_of).min()
    }

    /// The adjustments and the old carryover field of `who`.
    fn entered_by_hand(
        &self,
        who: Person,
    ) -> Option<(&OvertimeAdjustmentStore, &BTreeMap<i32, YearCarryover>)> {
        match who {
            Person::Own => Some((&self.overtime_adjustments, &self.settings.carryover)),
            Person::Member(id) => {
                let member = self.team_settings.member(id)?;
                Some((&member.overtime_adjustments, &member.carryover))
            }
        }
    }

    /// What the list of `who` shows about their last change; `None` when nothing was found.
    pub(crate) fn pensum_follow_up(&self, who: Person) -> Option<ListedFollowUp> {
        let follow_up = self.follow_up(who)?;
        let (before, after) = (&follow_up.before, &follow_up.after);
        let mut listed = follow_up.listed();
        if let (Some(first), Some((adjustments, carryover))) = (
            self.first_changed_day(who, before, after),
            self.entered_by_hand(who),
        ) {
            listed.by_hand = by_hand_lines(first.year(), adjustments, carryover, after);
        }
        let hint = match who {
            Person::Own if self.impersonating.is_none() => None,
            Person::Own => Some("Exit the read-only view to correct them."),
            Person::Member(_) => Some("The app corrects only your own bookings."),
        };
        if hint.is_some() && listed.take_buttons() {
            listed.hint = hint;
        }
        (listed != ListedFollowUp::default()).then_some(listed)
    }

    /// After a saved change of `who`, whose hours were `before`: looks for what no longer fits
    /// since the last list that was finished or closed.
    pub(super) fn start_follow_up(&mut self, who: Person, before: WorkHours) -> Task<Message> {
        let after = self.work_hours(who);
        if before == after {
            // A change deleted twice: the list of the first time stays.
            return Task::none();
        }
        self.drop_outdated_follow_up(who);
        let earlier = self.pensum.follow_ups.remove(&who);
        let (mut hours, corrected) = earlier.map_or_default(|earlier| {
            let mut hours = earlier.before;
            if earlier.after != before {
                // They were changed in another way since.
                hours.insert(0, earlier.after);
            }
            (hours, earlier.corrected)
        });
        hours.insert(0, before);
        if self.first_changed_day(who, &hours, &after).is_none() {
            return Task::none();
        }
        let follow_up = FollowUp {
            number: 0,
            before: hours,
            after,
            state: State::Reading,
            corrected,
            stopped: None,
            requests: None,
        };
        self.pensum.follow_ups.insert(who, follow_up);
        self.read_bookings(who)
    }

    /// Drops the list of `who` when it belongs to other hours than theirs now, and stops a
    /// correction with those. The earlier hours of an unfinished list stay.
    pub(super) fn drop_outdated_follow_up(&mut self, who: Person) {
        if self.follow_up(who).is_some() {
            return;
        }
        let follow_ups = &mut self.pensum.follow_ups;
        if follow_ups.get(&who).is_some_and(FollowUp::is_finished) {
            follow_ups.remove(&who);
        } else if let Some(follow_up) = follow_ups.get_mut(&who) {
            follow_up.state = State::Outdated;
            follow_up.requests = None;
        }
    }

    /// Whether the user's bookings are being corrected.
    pub(super) fn is_correcting_bookings(&self) -> bool {
        let own = self.pensum.follow_ups.get(&Person::Own);
        own.is_some_and(FollowUp::is_correcting)
    }

    fn reading(&self, who: Person) -> Option<Reading> {
        let follow_up = self.follow_up(who)?;
        let (before, after) = (&follow_up.before, &follow_up.after);
        let first = self.first_changed_day(who, before, after)?;
        let (user_id, task_ids) = match who {
            Person::Own => (self.harvest_user_id, &self.settings.holiday_task_ids),
            Person::Member(id) => (Some(id), &self.team_settings.member(id)?.holiday_task_ids),
        };
        Some(Reading {
            user_id,
            years: years_since(first, self.now.date()),
            task_ids: task_ids.clone(),
            before: before.clone(),
            after: after.clone(),
            corrected: follow_up.corrected.clone(),
        })
    }

    /// Runs `future` for the follow-up of `who`, which is in `state` until the answer arrives as
    /// the message made with the number of this request.
    fn request<T: Send + 'static>(
        &mut self,
        who: Person,
        state: State,
        future: impl Future<Output = T> + Send + 'static,
        to_message: impl Fn(u64, T) -> PensumMsg + Send + 'static,
    ) -> Task<Message> {
        let Some(follow_up) = self.pensum.follow_ups.get_mut(&who) else {
            return Task::none();
        };
        self.follow_up_gen += 1;
        let number = self.follow_up_gen;
        let (task, requests) = Task::perform(future, move |answer| {
            Message::Pensum(to_message(number, answer))
        })
        .abortable();
        follow_up.number = number;
        follow_up.state = state;
        follow_up.requests = Some(requests.abort_on_drop());
        task
    }

    fn set_follow_up_state(&mut self, who: Person, state: State) {
        if let Some(follow_up) = self.pensum.follow_ups.get_mut(&who) {
            follow_up.state = state;
        }
    }

    /// Reads the bookings of `who` since the first changed day.
    fn read_bookings(&mut self, who: Person) -> Task<Message> {
        let Some(reading) = self.reading(who) else {
            return Task::none();
        };
        if reading.task_ids.is_empty() || reading.years.is_empty() {
            self.set_follow_up_state(who, State::Listed(Vec::new()));
            return Task::none();
        }
        match self.own_requests(reading.user_id) {
            Ok((client, user_id)) => self.request(
                who,
                State::Reading,
                async move { reading.run(&client, user_id).await },
                move |number, found| PensumMsg::BookingsRead(who, number, found),
            ),
            Err(profile_first) => {
                self.set_follow_up_state(who, State::Unread(NOT_CONNECTED.to_owned()));
                profile_first
            }
        }
    }

    /// Reads the bookings of `who` again after an error.
    pub(super) fn read_bookings_again(&mut self, who: Person) -> Task<Message> {
        match self.follow_up(who).map(|follow_up| &follow_up.state) {
            Some(State::Unread(_)) => self.read_bookings(who),
            _ => Task::none(),
        }
    }

    /// Shows `found` for `who`, whose follow-up waits for the answer `number`. When the hours were
    /// changed in another way since, it was compared with the wrong ones and is not shown.
    fn show_answer(
        &mut self,
        who: Person,
        number: u64,
        found: Result<Vec<StaleBooking>, String>,
    ) -> Option<&mut FollowUp> {
        let is_outdated = self.follow_up(who).is_none();
        let follow_ups = &mut self.pensum.follow_ups;
        let follow_up = follow_ups.get_mut(&who).filter(|f| f.number == number)?;
        follow_up.state = if is_outdated {
            State::Outdated
        } else {
            found.map_or_else(State::Unread, State::Listed)
        };
        Some(follow_up)
    }

    pub(super) fn on_bookings_read(
        &mut self,
        who: Person,
        number: u64,
        found: Result<Vec<StaleBooking>, String>,
    ) {
        self.show_answer(who, number, found);
    }

    /// Closes the list of `who`. A running correction goes on, and its list stays to show the
    /// result.
    pub(super) fn close_follow_up(&mut self, who: Person) {
        let follow_ups = &mut self.pensum.follow_ups;
        if follow_ups.get(&who).is_some_and(|f| !f.is_correcting()) {
            follow_ups.remove(&who);
        }
    }

    /// Gives the listed bookings of the user in `group`, and those of nobody else, their new hours
    /// in Harvest.
    pub(super) fn correct_bookings(&mut self, group: &Group) -> Task<Message> {
        let who = Person::Own;
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(State::Listed(listed)) = self.follow_up(who).map(|f| &f.state) else {
            return Task::none();
        };
        let listed = listed.clone();
        let mut pressed = listed.clone();
        pressed.retain(|booking| Group::of(booking) == *group);
        let years = open_bookings(&pressed).map(|(booking, _)| booking.date.year());
        let Some(first_year) = years.min() else {
            return Task::none();
        };
        let (client, user_id) = match self.own_requests(self.harvest_user_id) {
            Ok(request) => request,
            Err(profile_first) => {
                self.set_follow_up_state(who, State::Unread(NOT_CONNECTED.to_owned()));
                return profile_first;
            }
        };
        // Marked before anything is sent: when the correction ends early, however that happens,
        // the carryovers built on these years are calculated again all the same.
        let past = Some(first_year).filter(|&year| year < self.now.date().year());
        let is_marked = self.change_history_or_warn(|history| {
            if let Some(own) = entry_mut(history, who) {
                mark_from(own, past);
            }
        });
        if !is_marked {
            return Task::none();
        }
        // The save may have brought a change of another computer.
        let Some(reading) = self.reading(who) else {
            return self.start_carryover_job(who);
        };
        self.carryover_jobs.stop(who);
        if let Some(follow_up) = self.pensum.follow_ups.get_mut(&who) {
            follow_up.stopped = None;
        }
        self.request(
            who,
            State::Correcting(listed),
            async move { correct(&client, user_id, reading, &pressed).await },
            PensumMsg::BookingsCorrected,
        )
    }

    /// Shows what a correction left, and calculates and loads again what it changed.
    pub(super) fn on_bookings_corrected(
        &mut self,
        number: u64,
        correction: Correction,
    ) -> Task<Message> {
        let who = Person::Own;
        let is_changed = !correction.sent.is_empty();
        if is_changed {
            self.mark_booked_pages_stale();
        }
        let Some(follow_up) = self.show_answer(who, number, correction.left) else {
            return Task::none();
        };
        follow_up.stopped = correction.stopped;
        follow_up.corrected.extend(correction.sent);
        // No job ran meanwhile.
        let job = self.start_carryover_job(who);
        let shown = if is_changed {
            self.reload_booked_page()
        } else {
            Task::none()
        };
        Task::batch([job, shown])
    }

    /// Loads the open page again when it shows bookings or the balance of the user.
    fn reload_booked_page(&mut self) -> Task<Message> {
        let is_own = self.shown_person() == Person::Own;
        match self.page {
            Page::Day if is_own => self.reload_day(),
            Page::Stats if is_own => self.on_stats_refresh(),
            _ => self.reload_stale_page(),
        }
    }
}
