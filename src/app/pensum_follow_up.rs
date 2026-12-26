//! What to look at after a saved pensum change: vacation that is still booked with the old hours,
//! which the user can correct in Harvest, and what was entered by hand in the years it affects.

use super::pensum::{is_same, typed_years};
use super::{EasyHarvest, HarvestClient, Message, Page, PensumMsg, Person, Task};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::{StaleBooking, VacationScope, WorkHours, stale_bookings};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::Carried;
use easy_harvest_core::time::Date;
use std::collections::BTreeMap;

mod correction;
mod listed;
#[cfg(test)]
mod tests;

pub(super) use correction::BookedParts;
pub(crate) use correction::CorrectionStep;
use correction::{Correction, known_part};
pub(crate) use listed::Group;
use listed::{ListedFollowUp, by_hand_lines};

const NOT_CONNECTED: &str = "Harvest is not connected yet";

/// Where the search for bookings of the old hours stands.
#[derive(Debug)]
enum State {
    Reading,
    /// With the reason.
    Unread(String),
    Listed(Vec<StaleBooking>),
    Correcting(Correction),
    /// Another computer changed the pensum since. Nothing is shown until the next saved change
    /// compares with the earlier hours again.
    Outdated,
}

/// What is known after the saved changes of one person. It is not stored.
#[derive(Debug)]
pub(super) struct FollowUp {
    /// The number of its last request; an answer with another one is dropped.
    number: u64,
    /// The hours before each change since the last list that was finished or closed, newest first.
    before: Vec<WorkHours>,
    after: WorkHours,
    /// What counted as vacation when the bookings were read.
    scope: VacationScope,
    state: State,
    /// Why the last correction stopped.
    stopped: Option<String>,
    /// Dropping it stops the requests.
    requests: Option<iced::task::Handle>,
}

/// What a reading asks Harvest for and compares the answer with.
#[derive(Debug)]
struct Reading {
    /// `None` while the user's profile is not loaded.
    user_id: Option<i64>,
    /// One range per year, in order.
    years: Vec<(Date, Date)>,
    scope: VacationScope,
    before: Vec<WorkHours>,
    after: WorkHours,
    parts: BookedParts,
}

/// From `first` to the end of next year, one range per year.
fn years_since(first: Date, today: Date) -> Vec<(Date, Date)> {
    (first.year()..=today.year() + 1)
        .filter_map(Date::year_bounds)
        .map(|(start, end)| (start.max(first), end))
        .collect()
}

impl Reading {
    /// Reads the years one after the other.
    async fn run(&self, client: &HarvestClient, user_id: i64) -> Result<Vec<StaleBooking>, String> {
        let mut found = Vec::new();
        for (from, to) in &self.years {
            let entries = client
                .list_all_time_entries(user_id, &from.iso(), &to.iso())
                .await
                .map_err(|e| super::report(&e))?;
            found.extend(stale_bookings(
                &entries,
                &self.scope,
                |entry| known_part(&self.parts, entry),
                &self.before,
                &self.after,
            ));
        }
        Ok(found)
    }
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
            State::Correcting(correction) => {
                listed.add_bookings(&correction.listed, &self.after);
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
            // The card of a member has only those of this year.
            let today = self.now.date();
            let first_editable = match who {
                Person::Own => i32::MIN,
                Person::Member(_) => today.year(),
            };
            let year = first.year();
            let typed = carryover.iter().filter(|(_, entry)| entry.is_user_defined);
            let typed: Vec<_> = typed
                .map(|(&into, entry)| {
                    let carried = Carried {
                        vacation_days: self.vacation_days_into(who, into, entry, after),
                        overtime_hours: entry.overtime_hours,
                    };
                    (into, carried)
                })
                .collect();
            let daily_hours = after.daily_hours(today);
            listed.by_hand = by_hand_lines(year, first_editable, adjustments, &typed, daily_hours);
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
        self.set_follow_up_state(who, State::Outdated);
        let earlier = self.pensum.follow_ups.remove(&who);
        let mut hours = earlier.map_or_default(|earlier| {
            let mut hours = earlier.before;
            if earlier.after != before {
                // Another computer changed them since.
                hours.insert(0, earlier.after);
            }
            hours
        });
        hours.insert(0, before);
        if self.first_changed_day(who, &hours, &after).is_none() {
            return Task::none();
        }
        let Some(scope) = self.vacation_scope(who) else {
            return Task::none();
        };
        let follow_up = FollowUp {
            number: 0,
            before: hours,
            after,
            scope,
            state: State::Reading,
            stopped: None,
            requests: None,
        };
        self.pensum.follow_ups.insert(who, follow_up);
        self.read_bookings(who)
    }

    /// Drops the list of `who` when it belongs to other hours than theirs now, and stops a
    /// correction with those.
    ///
    /// The earlier hours of an unfinished list stay, but not after other weekly hours: all hours a
    /// booking is compared with belong to the same full-time week.
    pub(super) fn drop_outdated_follow_up(&mut self, who: Person) {
        if self.follow_up(who).is_some() {
            return;
        }
        let weekly = self.work_hours(who).weekly;
        let Some(follow_up) = self.pensum.follow_ups.get(&who) else {
            return;
        };
        let is_over = follow_up.is_finished() || !is_same(follow_up.after.weekly, weekly);
        self.set_follow_up_state(who, State::Outdated);
        if is_over {
            self.pensum.follow_ups.remove(&who);
        } else {
            self.stop_requests(who);
        }
    }

    /// Stops the requests for the follow-up of `who` and waits for none of their answers any more:
    /// one may have arrived already.
    fn stop_requests(&mut self, who: Person) {
        if let Some(follow_up) = self.pensum.follow_ups.get_mut(&who) {
            self.follow_up_gen += 1;
            follow_up.number = self.follow_up_gen;
            follow_up.requests = None;
        }
    }

    /// Whether the user's bookings are being corrected.
    pub(super) fn is_correcting_bookings(&self) -> bool {
        let own = self.pensum.follow_ups.get(&Person::Own);
        own.is_some_and(FollowUp::is_correcting)
    }

    /// What counts as vacation of `who` by the settings now, for the list and for each change.
    fn vacation_scope(&self, who: Person) -> Option<VacationScope> {
        Some(VacationScope {
            task_ids: self.vacation_tasks(who)?.to_vec(),
            first_work_day: self.first_work_day(who),
        })
    }

    fn reading(&self, who: Person) -> Option<Reading> {
        let follow_up = self.follow_up(who)?;
        let (before, after) = (&follow_up.before, &follow_up.after);
        let first = self.first_changed_day(who, before, after)?;
        let user_id = match who {
            Person::Own => self.harvest_user_id,
            Person::Member(id) => Some(id),
        };
        Some(Reading {
            user_id,
            years: years_since(first, self.now.date()),
            scope: follow_up.scope.clone(),
            before: before.clone(),
            after: after.clone(),
            parts: self.pensum.booked_parts.clone(),
        })
    }

    /// Runs `future` for the follow-up of `who`; the answer arrives as the message made with the
    /// number of this request.
    fn request<T: Send + 'static>(
        &mut self,
        who: Person,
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
        follow_up.requests = Some(requests.abort_on_drop());
        task
    }

    /// Puts `state` in the place of the one the list of `who` has. Returns the correction that ends
    /// with it: every one ends here, whatever ends it, and what it has sent may be in a past year.
    fn set_follow_up_state(&mut self, who: Person, state: State) -> Option<Correction> {
        let follow_up = self.pensum.follow_ups.get_mut(&who)?;
        let State::Correcting(correction) = std::mem::replace(&mut follow_up.state, state) else {
            return None;
        };
        self.read_past_years_again(who);
        Some(correction)
    }

    /// Before the history is read again: the lists go with the old one.
    pub(super) fn end_correction(&mut self) {
        self.set_follow_up_state(Person::Own, State::Outdated);
    }

    /// Reads the bookings of `who` since the first changed day, also at the end of a correction.
    fn read_bookings(&mut self, who: Person) -> Task<Message> {
        if !(who == Person::Own && self.is_correcting_bookings()) {
            self.set_follow_up_state(who, State::Reading);
        }
        let reading = self.reading(who);
        let reading = reading.filter(|r| !r.scope.task_ids.is_empty() && !r.years.is_empty());
        let Some(reading) = reading else {
            return self.show_bookings(who, Ok(Vec::new()));
        };
        match self.own_requests(reading.user_id) {
            Ok((client, user_id)) => self.request(
                who,
                async move { reading.run(&client, user_id).await },
                move |number, found| PensumMsg::BookingsRead(who, number, found),
            ),
            Err(profile_first) => {
                let shown = self.show_bookings(who, Err(NOT_CONNECTED.to_owned()));
                Task::batch([profile_first, shown])
            }
        }
    }

    /// Reads the lists again for which other tasks or another first work day count now, whoever
    /// changed that. A correction ends first: it goes by the old list.
    pub(super) fn follow_vacation_scopes(&mut self) -> Task<Message> {
        let lists = self.pensum.follow_ups.keys().copied();
        let changed: Vec<_> = lists
            .filter_map(|who| {
                let (read, now) = (&self.follow_up(who)?.scope, self.vacation_scope(who)?);
                (*read != now).then_some((who, now))
            })
            .collect();
        let tasks = changed.into_iter().map(|(who, scope)| {
            self.stop_requests(who);
            let Some(follow_up) = self.pensum.follow_ups.get_mut(&who) else {
                return Task::none();
            };
            follow_up.scope = scope;
            follow_up.stopped = None;
            let ended = match self.set_follow_up_state(who, State::Reading) {
                Some(_) => self.follow_correction(),
                None => Task::none(),
            };
            Task::batch([ended, self.read_bookings(who)])
        });
        Task::batch(tasks.collect::<Vec<_>>())
    }

    /// Reads the bookings of `who` again after an error.
    pub(super) fn read_bookings_again(&mut self, who: Person) -> Task<Message> {
        match self.follow_up(who).map(|follow_up| &follow_up.state) {
            Some(State::Unread(_)) => self.read_bookings(who),
            _ => Task::none(),
        }
    }

    /// Whether the follow-up of `who` waits for the answer `number`.
    fn is_awaited(&self, who: Person, number: u64) -> bool {
        let follow_up = self.pensum.follow_ups.get(&who);
        follow_up.is_some_and(|follow_up| follow_up.number == number)
    }

    pub(super) fn on_bookings_read(
        &mut self,
        who: Person,
        number: u64,
        found: Result<Vec<StaleBooking>, String>,
    ) -> Task<Message> {
        if !self.is_awaited(who, number) {
            return Task::none();
        }
        self.show_bookings(who, found)
    }

    /// Shows `found` for `who`. When the hours were changed in another way since, it was compared
    /// with the wrong ones and is not shown. After a correction it is what that left.
    fn show_bookings(
        &mut self,
        who: Person,
        found: Result<Vec<StaleBooking>, String>,
    ) -> Task<Message> {
        let state = if self.follow_up(who).is_none() {
            State::Outdated
        } else {
            found.map_or_else(State::Unread, State::Listed)
        };
        let Some(correction) = self.set_follow_up_state(who, state) else {
            return Task::none();
        };
        if let Some(follow_up) = self.pensum.follow_ups.get_mut(&who)
            && let State::Listed(left) = &follow_up.state
            && !correction.is_left_in(left)
        {
            follow_up.stopped = None;
        }
        self.follow_correction()
    }

    /// Calculates and loads again what a correction changed. No carryover job ran meanwhile.
    fn follow_correction(&mut self) -> Task<Message> {
        let job = self.start_carryover_job(Person::Own);
        Task::batch([job, self.reload_booked_page()])
    }

    /// Closes the list of `who`. A running correction goes on, and its list stays to show the
    /// result.
    pub(super) fn close_follow_up(&mut self, who: Person) {
        let follow_ups = &mut self.pensum.follow_ups;
        if follow_ups.get(&who).is_some_and(|f| !f.is_correcting()) {
            follow_ups.remove(&who);
        }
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
