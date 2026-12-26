//! Which past years are asked for, when, and what comes of it.

use super::{BTreeMap, BookedHours, PastYearsMsg, RangeInclusive, YearsState};
use crate::app::account::{AccountRequest, Wait};
use crate::app::tasks::load_bookings;
use crate::app::{EasyHarvest, Message, Person, Task, Topic, report};
use easy_harvest_core::carryover::{Facts, YearStarts, needed_years, year_starts};

const fn is_for_past_years(kind: AccountRequest) -> bool {
    matches!(kind, AccountRequest::PastYears(_))
}

const fn topic_of(who: Person) -> Topic {
    match who {
        Person::Own => Topic::OwnPastYears,
        Person::Member(_) => Topic::TeamPastYears,
    }
}

/// How each line about years that did not come begins.
const FAILED: &str = "Could not load the earlier years";

impl EasyHarvest {
    /// Asks for the past years that somebody needs and that are not loaded or are due to be read
    /// again, unless a request for them runs or the next try after an error has to wait. It does
    /// not matter why they are missing. The members come after the user and one after the other:
    /// Harvest allows 100 requests in 15 seconds.
    #[cfg_attr(
        not(test),
        expect(
            dead_code,
            reason = "the end of each update calls it with the calculated balance"
        )
    )]
    pub(in crate::app) fn load_missing_years(&mut self) -> Task<Message> {
        let past_years = &self.account_requests.past_years;
        let mut missing = self.needed_years();
        missing.retain(|(who, years)| !past_years.is_up_to_date(*who, years));
        self.settle_past_years(&missing);
        // The answers of the setup are dropped, and without a known user the profile comes first.
        if self.is_setup_open() || self.client.is_none() || self.harvest_user_id.is_none() {
            return Task::none();
        }
        let mut tasks = Vec::new();
        for (who, years) in missing {
            let (reads, past_years) = (
                &self.account_requests.reads,
                &self.account_requests.past_years,
            );
            let is_on_its_way = if reads.is_running(AccountRequest::PastYears(who)) {
                // One that misses a year is replaced.
                past_years.covers(who, &years)
            } else {
                who != Person::Own && reads.is_any_running(is_for_past_years)
            };
            if !is_on_its_way && !past_years.waits(who, &years, self.now_stamp) {
                tasks.push(self.ask_for_past_years(who, years));
            }
        }
        Task::batch(tasks)
    }

    /// The past years that the user and, in team lead mode, the members need. Nobody without one.
    fn needed_years(&self) -> Vec<(Person, RangeInclusive<i32>)> {
        let members = self.team_settings.members.iter();
        let members = members
            .filter(|_| self.settings.team_lead_mode)
            .map(|member| Person::Member(member.harvest_user_id));
        std::iter::once(Person::Own)
            .chain(members)
            .filter_map(|who| Some((who, self.needed_years_of(who)?)))
            .collect()
    }

    /// The first year of `who` to last year; `None` when no year is needed or the facts are not
    /// known.
    fn needed_years_of(&self, who: Person) -> Option<RangeInclusive<i32>> {
        if !self.has_usable_history() {
            return None;
        }
        // Each message asks this for everybody, so it does not make the whole of the facts.
        let years = needed_years(self.first_work_day(who)?, self.now.date().year());
        (!years.is_empty()).then_some(years)
    }

    /// Ends what was said about everybody who is not `missing` anything any more.
    fn settle_past_years(&mut self, missing: &[(Person, RangeInclusive<i32>)]) {
        let is_missing = |who| missing.iter().any(|(person, _)| *person == who);
        let past_years = &mut self.account_requests.past_years;
        past_years.forget_failures(|who| !is_missing(who));
        if !is_missing(Person::Own) {
            self.end_line(Topic::OwnPastYears);
        }
        // Without a failure somebody may still be asked for again: then the answer decides.
        let is_member_missing = missing.iter().any(|(who, _)| *who != Person::Own);
        if !is_member_missing || self.failed_members().is_some() {
            self.follow_failed_members();
        }
    }

    /// Removes the line about `topic`, also from those the user has closed.
    fn end_line(&mut self, topic: Topic) {
        self.notices.remove(topic);
        self.notices.forget_closed(topic);
    }

    /// The line about the members is about those whose years are missing after an error, whoever
    /// they are. It goes with the last one; a closed one stays closed until then.
    fn follow_failed_members(&mut self) {
        match self.failed_members() {
            Some((what, cause)) => self.notices.retell(Topic::TeamPastYears, &what, &cause),
            None => self.end_line(Topic::TeamPastYears),
        }
    }

    fn ask_for_past_years(&mut self, who: Person, years: RangeInclusive<i32>) -> Task<Message> {
        let this_year = self.now.date().year();
        let past_years = &mut self.account_requests.past_years;
        let asked = past_years.ask_for_all(who, years.clone(), this_year);
        self.for_user(
            AccountRequest::PastYears(who),
            Wait::Quiet,
            move |client, user_id| async move {
                load_bookings(&client, user_id, years.clone())
                    .await
                    .map(|entries| BookedHours::by_year(&entries, years))
                    .map_err(|e| report(&e))
            },
            move |result| Message::PastYears(PastYearsMsg::Loaded(asked, result)),
        )
    }

    pub(in crate::app) fn update_past_years(&mut self, msg: PastYearsMsg) -> Task<Message> {
        let this_year = self.now.date().year();
        match msg {
            PastYearsMsg::Loaded(asked, Ok(booked)) => {
                let who = asked.who;
                let past_years = &mut self.account_requests.past_years;
                past_years.keep(&asked, booked, this_year);
                past_years.forget_failures(|person| person == who);
                match who {
                    Person::Own => self.end_line(Topic::OwnPastYears),
                    Person::Member(_) => self.follow_failed_members(),
                }
                Task::none()
            }
            PastYearsMsg::Loaded(asked, Err(cause)) => {
                let who = asked.who;
                let past_years = &mut self.account_requests.past_years;
                past_years.note_failure(asked, cause.clone(), self.now_stamp);
                if who != Person::Own {
                    self.follow_failed_members();
                }
                let line = match who {
                    Person::Own => Some((FAILED.to_owned(), cause)),
                    Person::Member(_) => self.failed_members(),
                };
                if let Some((what, cause)) = line {
                    self.note_repeated(topic_of(who), &what, &Err::<(), _>(cause));
                }
                Task::none()
            }
            PastYearsMsg::OfPage(asked, booked, page) => {
                let past_years = &mut self.account_requests.past_years;
                past_years.keep(&asked, booked, this_year);
                self.handle(*page)
            }
        }
    }

    /// How the line about the members whose years failed begins, and the last cause; `None` without
    /// such a member.
    fn failed_members(&self) -> Option<(String, String)> {
        let past_years = &self.account_requests.past_years;
        let members = self.team_settings.members.iter();
        let failed: Vec<_> = members
            .filter_map(|member| {
                let who = Person::Member(member.harvest_user_id);
                let failure = past_years.people.get(&who)?.failure.as_ref()?;
                Some((failure, &member.display_name))
            })
            .collect();
        let (last, name) = failed.iter().max_by_key(|(failure, _)| failure.number)?;
        let whom = match failed.len() {
            1 => (*name).clone(),
            count => format!("{count} members"),
        };
        Some((format!("{FAILED} of {whom}"), last.cause.clone()))
    }

    /// After something that may have changed bookings of past years, or when the user wants them
    /// anew: they are due to be read again and go on counting until then. The answer to a request
    /// that runs may be older than the change, so it does not count.
    pub(in crate::app) fn read_past_years_again(&mut self, who: Person) {
        self.account_requests.past_years.mark_due(who);
        let request = AccountRequest::PastYears(who);
        self.account_requests.reads.stop(request);
        self.notices.forget_closed(topic_of(who));
    }

    /// [`Self::read_past_years_again`] for all members of the team.
    pub(in crate::app) fn read_past_years_of_team_again(&mut self) {
        let members = self.team_settings.members.iter();
        let ids: Vec<_> = members.map(|m| m.harvest_user_id).collect();
        for id in ids {
            self.read_past_years_again(Person::Member(id));
        }
    }

    /// With another token or in another folder: what failed before is asked for again at once, and
    /// an error that is still on its way says nothing about now.
    pub(in crate::app) fn try_past_years_again(&mut self) {
        self.account_requests.past_years.forget_failures(|_| true);
        self.account_requests.reads.stop_where(is_for_past_years);
    }

    /// For the next account: nobody and no line is left. The requests are stopped by the caller.
    pub(in crate::app) fn forget_past_years(&mut self) {
        self.account_requests.past_years.forget_all();
        self.end_line(Topic::OwnPastYears);
        self.follow_failed_members();
    }

    /// Forgets the years of a member who is removed, and that they failed.
    pub(in crate::app) fn forget_past_years_of(&mut self, who: Person) {
        let request = AccountRequest::PastYears(who);
        self.account_requests.reads.stop(request);
        self.account_requests.past_years.forget(who);
        self.follow_failed_members();
    }

    /// On a new day everything is due to be read again: this finds what was booked elsewhere.
    pub(in crate::app) fn begin_day_of_past_years(&mut self) {
        let this_year = self.now.date().year();
        self.account_requests.past_years.begin_day(this_year);
        self.account_requests.reads.stop_where(is_for_past_years);
    }

    /// What is loaded of `who`, by year.
    pub(crate) fn booked(&self, who: Person) -> &BTreeMap<i32, BookedHours> {
        self.account_requests.past_years.booked(who)
    }

    /// What can be said about the start of `year`: it is known exactly when [`year_starts`] gives
    /// one.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the pages use it with the calculated balance")
    )]
    pub(crate) fn years_state(&self, who: Person, year: i32) -> YearsState {
        let starts = self.year_starts_of(who);
        if starts.is_some_and(|starts| starts.start_of(year).is_some()) {
            return YearsState::Known;
        }
        match self.needed_years_of(who) {
            Some(years) if self.is_coming(who, &years) => YearsState::Loading,
            _ => YearsState::Failed,
        }
    }

    /// How many of the members whose past years are needed have them, and how many there are;
    /// `None` when no more are on their way.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the pages use it with the calculated balance")
    )]
    pub(crate) fn years_progress(&self) -> Option<(usize, usize)> {
        let mut members = self.needed_years();
        members.retain(|(who, _)| *who != Person::Own);
        let wanted = members.len();
        members.retain(|(who, years)| {
            let booked = self.booked(*who);
            !years.clone().all(|year| booked.contains_key(&year))
        });
        let is_any_coming = members
            .iter()
            .any(|(who, years)| self.is_coming(*who, years));
        is_any_coming.then_some((wanted - members.len(), wanted))
    }

    /// Whether `years` are on their way or have their turn soon: not after an error, whatever is
    /// tried later.
    fn is_coming(&self, who: Person, years: &RangeInclusive<i32>) -> bool {
        let is_user_known = self.harvest_user_id.is_some() || self.is_running(AccountRequest::User);
        let can_ask = self.client.is_some() && is_user_known;
        let past_years = &self.account_requests.past_years;
        self.is_running(AccountRequest::PastYears(who))
            || (can_ask && !past_years.has_failed(who, years))
    }

    /// What each year of `who` starts with, up to this one; `None` while the facts are not known.
    fn year_starts_of(&self, who: Person) -> Option<YearStarts> {
        let this_year = self.now.date().year();
        self.with_facts(who, |facts| year_starts(facts, self.booked(who), this_year))
    }

    /// `None` while the facts of `who` are not known.
    fn with_facts<T>(&self, who: Person, read: impl FnOnce(&Facts<'_>) -> T) -> Option<T> {
        let employment = self.employment_of(who)?;
        let adjustments = match who {
            Person::Own => &*self.overtime_adjustments,
            Person::Member(id) => &self.team_settings.member(id)?.overtime_adjustments,
        };
        let years = adjustments.years.keys();
        let adjustments = years.map(|&year| (year, adjustments.adjustments_total(year)));
        Some(read(&Facts {
            employment: &employment,
            weekly_hours: self.settings.total_weekly_hours,
            vacation_tasks: self.vacation_tasks(who)?,
            adjustments: &adjustments.collect(),
        }))
    }
}
