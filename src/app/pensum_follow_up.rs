//! What to look at after a saved pensum change: vacation that is still booked with the old hours,
//! which the user can correct in Harvest, and what was entered by hand in the years it affects.

use super::pensum::{entry_mut, mark_from, typed_years};
use super::person::vacation_text;
use super::{EasyHarvest, HarvestClient, Message, Page, PensumMsg, Person, Task, UpdateTimeEntry};
use easy_harvest_core::holidays::{YearCarryover, swiss_public_holidays};
use easy_harvest_core::pensum::{ROUNDING_HOURS, StaleBooking, WorkHours, stale_bookings};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::time::Date;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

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
}

/// What is known after one saved change of one person. It is not stored.
#[derive(Debug)]
pub(super) struct FollowUp {
    /// The number of its last request; an answer with another one is dropped.
    number: u64,
    before: WorkHours,
    after: WorkHours,
    state: State,
    /// The bookings a correction was sent for, as they were. Their new hours can be a full or
    /// half day of the old pensum again, and must not be corrected a second time.
    sent: Vec<StaleBooking>,
    /// Why the last correction stopped.
    stopped: Option<String>,
    /// Dropping it stops the requests.
    requests: Option<iced::task::Handle>,
}

/// What a correction did.
#[derive(Debug, Clone)]
pub struct Correction {
    /// The bookings it sent, also one that failed: Harvest may have changed it all the same.
    sent: Vec<StaleBooking>,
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
    before: WorkHours,
    after: WorkHours,
    sent: Vec<StaleBooking>,
}

/// What the list of a person shows about their last change.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ListedFollowUp {
    pub(crate) bookings: Vec<String>,
    /// Adjustments and typed carryovers.
    pub(crate) by_hand: Vec<String>,
    pub(crate) problems: Vec<String>,
    /// What runs now; until it ends there is nothing to press.
    pub(crate) running: Option<&'static str>,
    pub(crate) can_try_again: bool,
    /// The button that corrects the bookings.
    pub(crate) correct: Option<String>,
    /// Why there is no such button although bookings could be corrected.
    pub(crate) hint: Option<&'static str>,
}

/// Neighbouring days with the same text.
struct Run {
    first: Date,
    last: Date,
    booked: String,
    correct: String,
    is_locked: bool,
}

/// From `first` to the end of next year, one range per year.
fn years_since(first: Date, today: Date) -> Vec<(Date, Date)> {
    (first.year()..=today.year() + 1)
        .filter_map(Date::year_bounds)
        .map(|(start, end)| (start.max(first), end))
        .collect()
}

fn open_bookings(bookings: &[StaleBooking]) -> impl Iterator<Item = &StaleBooking> {
    bookings.iter().filter(|booking| !booking.is_locked)
}

impl Reading {
    /// Whether `booking` has the hours a correction sent for it.
    fn is_corrected(&self, booking: &StaleBooking) -> bool {
        self.sent.iter().any(|sent| {
            sent.entry_id == booking.entry_id
                && (sent.correct - booking.booked).abs() <= ROUNDING_HOURS
        })
    }

    /// Reads the years one after the other.
    async fn run(&self, client: &HarvestClient, user_id: i64) -> Result<Vec<StaleBooking>, String> {
        let mut found = Vec::new();
        for (from, to) in &self.years {
            let entries = client
                .list_all_time_entries(user_id, &from.iso(), &to.iso())
                .await
                .map_err(|e| super::report(&e))?;
            let stale = stale_bookings(&entries, &self.task_ids, &self.before, &self.after);
            found.extend(
                stale
                    .into_iter()
                    .filter(|booking| !self.is_corrected(booking)),
            );
        }
        Ok(found)
    }
}

/// Reads the bookings again, corrects those that are still as `listed`, one after the other up to
/// the first error, and reads what is left.
async fn correct(
    client: &HarvestClient,
    user_id: i64,
    mut reading: Reading,
    listed: &[StaleBooking],
) -> Correction {
    let mut correction = Correction {
        sent: Vec::new(),
        stopped: None,
        left: reading.run(client, user_id).await,
    };
    let Ok(now) = &correction.left else {
        return correction;
    };
    for booking in open_bookings(now).filter(|booking| listed.contains(booking)) {
        let update = UpdateTimeEntry {
            project_id: None,
            task_id: None,
            spent_date: None,
            hours: Some(booking.correct),
            notes: None,
        };
        correction.sent.push(booking.clone());
        if let Err(e) = client.update_time_entry(booking.entry_id, &update).await {
            let date = booking.date.swiss();
            let cause = super::report(&e);
            correction.stopped = Some(format!("The correction stopped at {date}: {cause}"));
            break;
        }
    }
    if !correction.sent.is_empty() {
        reading.sent.extend(correction.sent.iter().cloned());
        correction.left = reading.run(client, user_id).await;
    }
    correction
}

/// Both hours with one decimal, or with two when one does not tell them apart.
fn hours_texts(booked: f64, correct: f64) -> (String, String) {
    let short = (format!("{booked:.1} h"), format!("{correct:.1} h"));
    if short.0 == short.1 {
        (format!("{booked:.2} h"), format!("{correct:.2} h"))
    } else {
        short
    }
}

impl Run {
    fn of(booking: &StaleBooking) -> Self {
        let (booked, correct) = hours_texts(booking.booked, booking.correct);
        Self {
            first: booking.date,
            last: booking.date,
            booked,
            correct,
            is_locked: booking.is_locked,
        }
    }

    /// Whether `next` has the same text and no work day lies between the two.
    fn continues_with(&self, next: &Self, hours: &WorkHours) -> bool {
        let is_work_day = |day: Date| hours.target(day, &swiss_public_holidays(day.year())) > 0.0;
        let mut between = std::iter::successors(self.last.add_days(1), |day| day.add_days(1))
            .take_while(|&day| day < next.first);
        self.last < next.first
            && (&self.booked, &self.correct, self.is_locked)
                == (&next.booked, &next.correct, next.is_locked)
            && !between.any(is_work_day)
    }
}

impl std::fmt::Display for Run {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (booked, correct) = (&self.booked, &self.correct);
        if self.first == self.last {
            write!(f, "{}: {booked}, now {correct}", self.first.swiss())?;
        } else {
            let (first, last) = (self.first.swiss(), self.last.swiss());
            write!(f, "{first} to {last}: {booked} per day, now {correct}")?;
        }
        if self.is_locked {
            f.write_str(" (locked in Harvest)")?;
        }
        Ok(())
    }
}

/// One line per run of days in `bookings`, which are sorted by date. Days off do not end a run.
fn booking_lines(bookings: &[StaleBooking], hours: &WorkHours) -> Vec<String> {
    let mut runs: Vec<Run> = Vec::new();
    for next in bookings.iter().map(Run::of) {
        match runs.iter_mut().find(|run| run.continues_with(&next, hours)) {
            Some(run) => run.last = next.last,
            None => runs.push(next),
        }
    }
    runs.iter().map(ToString::to_string).collect()
}

/// The adjustments and the typed carryovers from `year` on, with what the user sees elsewhere.
fn by_hand_lines(
    year: i32,
    adjustments: &OvertimeAdjustmentStore,
    carryover: &BTreeMap<i32, YearCarryover>,
    hours: &WorkHours,
) -> Vec<String> {
    let adjusted = adjustments.years.range(year..).flat_map(|(_, all)| all);
    let adjusted = adjusted.map(|adjustment| {
        let date = Date::parse_iso(&adjustment.date);
        let date = date.map_or_else(|| adjustment.date.clone(), Date::swiss);
        let (hours, reason) = (adjustment.hours, &adjustment.reason);
        format!("Adjustment of {date}: {hours:+.2}h ({reason})")
    });
    let typed = carryover.range(year..).filter(|(_, c)| c.is_user_defined);
    let typed = typed.map(|(&into, c)| {
        let vacation = vacation_text(c.vacation_days(into, hours), into, hours);
        let (from, overtime) = (into - 1, c.overtime_hours);
        format!("Carryover {from} \u{2192} {into}: {vacation} vacation, {overtime:+.1}h overtime")
    });
    adjusted.chain(typed).collect()
}

fn correct_label(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("Correct 1 booking in Harvest".to_owned()),
        _ => Some(format!("Correct {count} bookings in Harvest")),
    }
}

impl FollowUp {
    fn is_correcting(&self) -> bool {
        matches!(self.state, State::Correcting(_))
    }

    /// The bookings, problems and buttons; without the button that corrects.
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
            State::Listed(bookings) => listed.bookings = booking_lines(bookings, &self.after),
            State::Correcting(bookings) => {
                listed.bookings = booking_lines(bookings, &self.after);
                listed.running = Some("The bookings are being corrected");
            }
        }
        listed
    }
}

impl EasyHarvest {
    /// What was found after the last change of `who`, as long as their hours are still those of
    /// that change: another computer may have changed them too.
    fn follow_up(&self, who: Person) -> Option<&FollowUp> {
        let follow_up = self.pensum.follow_ups.get(&who)?;
        (follow_up.after == self.work_hours(who)).then_some(follow_up)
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

    /// The first day on which `after` gives other hours than `before`; `None` without any.
    fn first_changed_day(
        &self,
        who: Person,
        before: &WorkHours,
        after: &WorkHours,
    ) -> Option<Date> {
        let first_work_day = self.first_work_day(who);
        let periods = before.pensum.changed_periods(&after.pensum, first_work_day);
        let first = periods.first()?.from;
        first.or_else(|| Date::new(self.first_known_year(who), 1, 1))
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
        if let State::Listed(bookings) = &follow_up.state {
            let correct = correct_label(open_bookings(bookings).count());
            match who {
                Person::Own if self.impersonating.is_none() => listed.correct = correct,
                Person::Own => {
                    listed.hint = correct.map(|_| "Exit the read-only view to correct them.");
                }
                Person::Member(_) => {
                    listed.hint = correct.map(|_| "The app corrects only your own bookings.");
                }
            }
        }
        (listed != ListedFollowUp::default()).then_some(listed)
    }

    /// After a saved change of `who`, whose hours were `before`: looks for what no longer fits.
    pub(super) fn start_follow_up(&mut self, who: Person, before: WorkHours) -> Task<Message> {
        let after = self.work_hours(who);
        if before == after {
            // A change deleted twice: the list of the first time stays.
            return Task::none();
        }
        self.pensum.follow_ups.remove(&who);
        if self.first_changed_day(who, &before, &after).is_none() {
            return Task::none();
        }
        let follow_up = FollowUp {
            number: 0,
            before,
            after,
            state: State::Reading,
            sent: Vec::new(),
            stopped: None,
            requests: None,
        };
        self.pensum.follow_ups.insert(who, follow_up);
        self.read_bookings(who)
    }

    /// Forgets what was found for `who` when it belongs to other hours than theirs now, and stops
    /// a correction with those.
    pub(super) fn drop_outdated_follow_up(&mut self, who: Person) {
        if self.follow_up(who).is_none() {
            self.pensum.follow_ups.remove(&who);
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
            sent: follow_up.sent.clone(),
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

    /// The follow-up of `who` that waits for the answer `number`.
    fn answered(&mut self, who: Person, number: u64) -> Option<&mut FollowUp> {
        let follow_up = self.pensum.follow_ups.get_mut(&who)?;
        (follow_up.number == number).then_some(follow_up)
    }

    pub(super) fn on_bookings_read(
        &mut self,
        who: Person,
        number: u64,
        found: Result<Vec<StaleBooking>, String>,
    ) {
        if let Some(follow_up) = self.answered(who, number) {
            follow_up.state = found.map_or_else(State::Unread, State::Listed);
        }
    }

    /// Closes the list of `who`. A running correction goes on, and its list stays to show the
    /// result.
    pub(super) fn close_follow_up(&mut self, who: Person) {
        let follow_ups = &mut self.pensum.follow_ups;
        if follow_ups.get(&who).is_some_and(|f| !f.is_correcting()) {
            follow_ups.remove(&who);
        }
    }

    /// Gives the listed bookings of the user, and of nobody else, their new hours in Harvest.
    pub(super) fn correct_bookings(&mut self) -> Task<Message> {
        let who = Person::Own;
        if self.impersonating.is_some() {
            return Task::none();
        }
        let Some(State::Listed(listed)) = self.follow_up(who).map(|f| &f.state) else {
            return Task::none();
        };
        let listed = listed.clone();
        let Some(first_year) = open_bookings(&listed).map(|b| b.date.year()).min() else {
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
            State::Correcting(listed.clone()),
            async move { correct(&client, user_id, reading, &listed).await },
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
        let Some(follow_up) = self.answered(who, number) else {
            return Task::none();
        };
        let is_done = correction
            .left
            .as_ref()
            .is_ok_and(|left| open_bookings(left).next().is_none());
        follow_up.stopped = correction.stopped.filter(|_| !is_done);
        follow_up.state = correction.left.map_or_else(State::Unread, State::Listed);
        follow_up.sent.extend(correction.sent);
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
