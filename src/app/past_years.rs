//! The bookings of past years, kept in memory: what a year starts with is calculated from them.
//! What the pages load for their own year is kept here too. Which years are missing is asked at one
//! place, see [`EasyHarvest::load_missing_years`].

use std::collections::{BTreeMap, HashMap};
use std::ops::RangeInclusive;
use std::time::Duration;

use super::{Message, Person};
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::time::Timestamp;

mod loading;
#[cfg(test)]
mod tests;

/// Until the first new try after an error: the network of a computer that wakes up needs a moment.
const FIRST_WAIT: Duration = Duration::from_mins(5);

/// Between the tries after that one: an outage of a day costs a few requests per person.
const NEXT_WAIT: Duration = Duration::from_hours(1);

/// What is kept of somebody of whom nothing was asked for.
static NO_YEARS: BTreeMap<i32, BookedHours> = BTreeMap::new();

/// What can be said about the start of a year.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum YearsState {
    Known,
    /// The bookings of an earlier year are on their way, or their request waits for its turn.
    Loading,
    /// They did not come, or nobody can ask for them.
    Failed,
}

#[derive(Debug, Clone)]
pub(crate) enum PastYearsMsg {
    /// The answer to a request for past years.
    Loaded(Asked, Result<BTreeMap<i32, BookedHours>, String>),
    /// What a page has loaded for its own year, and the answer for the page itself.
    OfPage(Asked, BTreeMap<i32, BookedHours>, Box<Message>),
}

/// A request for bookings, as it was when it was sent.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    who: Person,
    years: RangeInclusive<i32>,
    number: u64,
    /// The year in which it was sent: only the years before it were over.
    in_year: i32,
}

/// Which answer the bookings of a year are from.
#[derive(Debug, Clone, Copy)]
struct Source {
    number: u64,
    /// The year was over when it was asked for.
    is_whole: bool,
}

/// A failed request for past years.
#[derive(Debug)]
struct Failure {
    /// Of the request: the last failure has the highest.
    number: u64,
    years: RangeInclusive<i32>,
    cause: String,
    at: Timestamp,
    /// Until the next try.
    wait: Duration,
}

#[derive(Debug, Default)]
struct PersonYears {
    booked: BTreeMap<i32, BookedHours>,
    /// One for each year of `booked`.
    sources: BTreeMap<i32, Source>,
    /// What was asked for up to this number is due to be read again.
    due_up_to: u64,
    /// What the last request for past years was for. It may still run.
    last_asked: Option<RangeInclusive<i32>>,
    /// Of the last request for past years.
    failure: Option<Failure>,
}

impl PersonYears {
    /// Whether all `years` are loaded and none is due to be read again.
    fn is_up_to_date(&self, mut years: RangeInclusive<i32>) -> bool {
        years.all(|year| {
            let source = self.sources.get(&year);
            source.is_some_and(|source| source.number > self.due_up_to)
        })
    }

    fn drop_unfinished_before(&mut self, this_year: i32) {
        self.sources
            .retain(|&year, source| source.is_whole || year >= this_year);
        self.booked
            .retain(|year, _| self.sources.contains_key(year));
    }
}

/// The bookings by person and year. A year that is not there is not loaded; one without bookings is
/// there.
#[derive(Debug, Default)]
pub(crate) struct PastYears {
    /// Everybody of whom something was asked for.
    people: HashMap<Person, PersonYears>,
    /// Only goes up, so of two requests the one with the higher number was sent later.
    last_number: u64,
}

impl PastYears {
    /// Notes a request that is sent now.
    pub(super) fn ask(&mut self, who: Person, years: RangeInclusive<i32>, this_year: i32) -> Asked {
        self.people.entry(who).or_default();
        self.last_number += 1;
        Asked {
            who,
            years,
            number: self.last_number,
            in_year: this_year,
        }
    }

    /// [`Self::ask`] for all past years of `who`.
    fn ask_for_all(&mut self, who: Person, years: RangeInclusive<i32>, this_year: i32) -> Asked {
        let asked = self.ask(who, years, this_year);
        if let Some(person) = self.people.get_mut(&who) {
            person.last_asked = Some(asked.years.clone());
        }
        asked
    }

    /// Whether the last request for the past years of `who` was for all of `years`.
    fn covers(&self, who: Person, years: &RangeInclusive<i32>) -> bool {
        let person = self.people.get(&who);
        let last = person.and_then(|person| person.last_asked.as_ref());
        last.is_some_and(|last| last.contains(years.start()) && last.contains(years.end()))
    }

    /// Keeps what Harvest answered, except for a year of which a later request has answered already
    /// and for one that has ended since: its last days may be missing. Nothing for somebody who was
    /// forgotten meanwhile.
    fn keep(&mut self, asked: &Asked, booked: BTreeMap<i32, BookedHours>, this_year: i32) {
        let Some(person) = self.people.get_mut(&asked.who) else {
            return;
        };
        for (year, hours) in booked {
            let known = person.sources.get(&year);
            if known.is_none_or(|known| known.number < asked.number) {
                let source = Source {
                    number: asked.number,
                    is_whole: year < asked.in_year,
                };
                person.sources.insert(year, source);
                person.booked.insert(year, hours);
            }
        }
        person.drop_unfinished_before(this_year);
    }

    fn note_failure(&mut self, asked: Asked, cause: String, now: Timestamp) {
        let Some(person) = self.people.get_mut(&asked.who) else {
            return;
        };
        let before = person.failure.as_ref();
        let is_again = before.is_some_and(|before| before.years == asked.years);
        person.failure = Some(Failure {
            number: asked.number,
            years: asked.years,
            cause,
            at: now,
            wait: if is_again { NEXT_WAIT } else { FIRST_WAIT },
        });
    }

    /// The failure of the last request for `years`. That of other years says nothing about them:
    /// after a start day that was typed wrong the right one does not wait.
    fn failure_of(&self, who: Person, years: &RangeInclusive<i32>) -> Option<&Failure> {
        let failure = self.people.get(&who)?.failure.as_ref();
        failure.filter(|failure| failure.years == *years)
    }

    fn has_failed(&self, who: Person, years: &RangeInclusive<i32>) -> bool {
        self.failure_of(who, years).is_some()
    }

    /// Whether `years` have failed and the next try is not due.
    fn waits(&self, who: Person, years: &RangeInclusive<i32>, now: Timestamp) -> bool {
        self.failure_of(who, years).is_some_and(|failure| {
            let wait = i64::try_from(failure.wait.as_secs()).unwrap_or(i64::MAX);
            !now.is_due(failure.at, wait)
        })
    }

    /// Forgets the failures of everybody who `is_meant`: nothing of them waits any more.
    fn forget_failures(&mut self, is_meant: impl Fn(Person) -> bool) {
        for (&who, person) in &mut self.people {
            if is_meant(who) {
                person.failure = None;
            }
        }
    }

    /// What was asked for of `who` until now is due to be read again, without a wait.
    fn mark_due(&mut self, who: Person) {
        if let Some(person) = self.people.get_mut(&who) {
            person.due_up_to = self.last_number;
            person.failure = None;
        }
    }

    /// Everything is due to be read again. After the turn of the year the one before is not loaded:
    /// what a page had asked for was not the whole year.
    fn begin_day(&mut self, this_year: i32) {
        for person in self.people.values_mut() {
            person.due_up_to = self.last_number;
            person.failure = None;
            person.drop_unfinished_before(this_year);
        }
    }

    fn booked(&self, who: Person) -> &BTreeMap<i32, BookedHours> {
        self.people
            .get(&who)
            .map_or(&NO_YEARS, |person| &person.booked)
    }

    fn is_up_to_date(&self, who: Person, years: &RangeInclusive<i32>) -> bool {
        let person = self.people.get(&who);
        person.is_some_and(|person| person.is_up_to_date(years.clone()))
    }

    fn forget(&mut self, who: Person) {
        self.people.remove(&who);
    }

    /// Forgets everybody. The numbers go on: no answer from before is taken for a later one.
    fn forget_all(&mut self) {
        self.people.clear();
    }
}
