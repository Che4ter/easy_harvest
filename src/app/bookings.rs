//! The Bookings page: what is booked on the chosen projects, by everybody whose bookings Harvest
//! gives the user. It only reads. The bookings and the names in them stay in memory.

use super::account::Wait;
use super::profile::is_plausible_year;
use super::project_choice::project_name;
use super::{AssignmentsLoad, EasyHarvest, HarvestClient, Load, Message, Page, Task};
use easy_harvest_core::bookings::{self, Booking, Filter, Listing};
use easy_harvest_core::search::Search;
use easy_harvest_core::state::employment::PLAUSIBLE_YEARS;
use easy_harvest_core::time::Date;
use easy_harvest_core::typed;
use easy_harvest_harvest::client::HarvestError;
use iced::futures::{StreamExt, stream};
use iced::task::Handle;
use std::collections::BTreeMap;

mod access;
mod people;
#[cfg(test)]
mod tests;

pub(crate) use people::{PersonChoice, Whose};

/// The bookings shown at first, and how many more with each "Show more": a long list makes every
/// key slow.
const SHOWN_AT_ONCE: usize = 200;

/// The projects asked for at the same time: Harvest takes 100 requests in 15 seconds.
const AT_THE_SAME_TIME: usize = 3;

/// The days the bookings are from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Period {
    #[default]
    ThisMonth,
    LastMonth,
    ThisYear,
    /// The two typed dates.
    FromTo,
}

/// Why there is no first and last day. `Display` is the text the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum PeriodError {
    #[error("Enter both dates as DD.MM.YYYY.")]
    Date,
    #[error("The first date is after the last one.")]
    Order,
    #[error("Enter a year from {} to {}.", PLAUSIBLE_YEARS.start(), PLAUSIBLE_YEARS.end())]
    Year,
}

/// Projects that could not be loaded for the same reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failed {
    pub projects: Vec<String>,
    pub reason: String,
}

/// The answer for each project.
type Answers = Vec<(i64, Result<Vec<Booking>, String>)>;

/// A load that is on its way.
#[derive(Debug, Clone)]
struct Request {
    number: u64,
    /// The projects it still counts for.
    projects: Vec<i64>,
    /// Ends with it: a load that is not wanted any more asks no further.
    _handle: Handle,
}

#[derive(Clone, Default)]
pub(crate) struct BookingsPageState {
    /// The chosen projects: `(id, project, client)`.
    pub projects: Vec<(i64, String, String)>,
    pub project_query: String,
    pub period: Period,
    pub from_input: String,
    pub to_input: String,
    pub whose: Whose,
    pub search: String,
    pub only_without_note: bool,
    /// Something was booked since the bookings were loaded, or a new day began.
    pub stale: bool,
    pub bookings: Vec<Booking>,
    /// What the filters leave of `bookings`.
    pub listing: Listing,
    /// How many bookings of the listing are shown.
    pub shown: usize,
    /// Everyone, the user, and the others in `bookings`.
    pub people: Vec<PersonChoice>,
    /// The user's name in Harvest.
    pub(super) own_name: Option<String>,
    /// The chosen projects that have answered; with the reason when they could not be loaded.
    answered: BTreeMap<i64, Option<String>>,
    requests: Vec<Request>,
    /// Counts the loads: an answer to one that is not in `requests` is dropped.
    number: u64,
}

/// Leaves out the user's name and what they typed.
impl std::fmt::Debug for BookingsPageState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BookingsPageState")
            .field("load", &self.load())
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

impl BookingsPageState {
    /// The page for the next account: nothing chosen, nothing loaded.
    pub(super) fn for_next_account(&self) -> Self {
        Self {
            number: self.number + 1,
            ..Self::default()
        }
    }

    /// The first and the last day of the period.
    ///
    /// # Errors
    ///
    /// - [`PeriodError::Date`] if a typed date is missing or cannot be read.
    /// - [`PeriodError::Year`] if the year of one is not plausible.
    /// - [`PeriodError::Order`] if the first date is after the last one.
    pub(crate) fn days(&self, today: Date) -> Result<(Date, Date), PeriodError> {
        let month = |start: Date| Some((start, Date::month_end(start.year(), start.month())?));
        let days = match self.period {
            Period::ThisMonth => today.shift_month(0).and_then(month),
            Period::LastMonth => today.shift_month(-1).and_then(month),
            Period::ThisYear => Date::year_bounds(today.year()),
            Period::FromTo => typed_date(&self.from_input).zip(typed_date(&self.to_input)),
        };
        let (first, last) = days.ok_or(PeriodError::Date)?;
        if !is_plausible_year(first) || !is_plausible_year(last) {
            return Err(PeriodError::Year);
        }
        if first > last {
            return Err(PeriodError::Order);
        }
        Ok((first, last))
    }

    /// Loaded once every project has answered; some may have failed. Not loaded when nothing is
    /// chosen, or the user is not known yet.
    pub(crate) fn load(&self) -> Load<()> {
        let mut projects = self.projects.iter();
        let has_answers =
            !self.projects.is_empty() && projects.all(|(id, ..)| self.answered.contains_key(id));
        Load::of(has_answers.then_some(()), !self.requests.is_empty())
    }

    /// Whether the bookings of project `id` are there.
    fn has_loaded(&self, id: i64) -> bool {
        self.answered.get(&id).is_some_and(Option::is_none)
    }

    /// Whether the bookings of any project are there.
    pub(crate) fn has_any_loaded(&self) -> bool {
        self.answered.values().any(Option::is_none)
    }

    /// The names of the projects that have not answered yet.
    pub(crate) fn loading_names(&self) -> Vec<&str> {
        let projects = self.projects.iter();
        let waiting = projects.filter(|(id, ..)| !self.answered.contains_key(id));
        waiting
            .map(|(_, project, _)| project_name(project))
            .collect()
    }

    /// The projects that could not be loaded, each reason once.
    pub(crate) fn failed(&self) -> Vec<Failed> {
        let mut failed: Vec<Failed> = Vec::new();
        for (id, project, _) in &self.projects {
            let Some(Some(reason)) = self.answered.get(id) else {
                continue;
            };
            let project = project_name(project).to_owned();
            match failed.iter_mut().find(|f| f.reason == *reason) {
                Some(same) => same.projects.push(project),
                None => failed.push(Failed {
                    projects: vec![project],
                    reason: reason.clone(),
                }),
            }
        }
        failed
    }

    /// The chosen projects that nobody has asked for yet.
    fn missing(&self) -> Vec<i64> {
        let is_known = |id: &i64| {
            let mut requests = self.requests.iter();
            self.answered.contains_key(id) || requests.any(|r| r.projects.contains(id))
        };
        let ids = self.projects.iter().map(|(id, ..)| *id);
        ids.filter(|id| !is_known(id)).collect()
    }

    /// Forgets project `id` and what came of it; the rest stays.
    fn remove(&mut self, id: i64) {
        self.projects.retain(|(chosen, ..)| *chosen != id);
        self.bookings.retain(|booking| booking.project_id != id);
        self.answered.remove(&id);
        for request in &mut self.requests {
            request.projects.retain(|project| *project != id);
        }
        self.requests.retain(|request| !request.projects.is_empty());
    }

    /// Lists what the filters leave, from the beginning. `own` is the user of the app.
    fn filter(&mut self, own: Option<i64>) {
        let filter = Filter {
            user_id: self.whose.user_id(own),
            search: Search::new(&self.search),
            only_without_note: self.only_without_note,
        };
        self.listing = if self.whose == Whose::You && own.is_none() {
            // Without a user the filter would leave everybody's.
            Listing::default()
        } else {
            bookings::list(&self.bookings, &filter)
        };
        self.shown = SHOWN_AT_ONCE;
    }

    /// Forgets the bookings and stops their loads; what the user chose stays.
    fn forget_bookings(&mut self) {
        self.stale = false;
        self.requests.clear();
        self.answered.clear();
        self.bookings.clear();
    }
}

fn typed_date(input: &str) -> Option<Date> {
    typed::day(input).ok()
}

#[derive(Debug, Clone)]
pub(crate) enum BookingsMsg {
    ProjectQueryChanged(String),
    ProjectChosen(i64),
    ProjectRemoved(i64),
    PeriodChosen(Period),
    FromChanged(String),
    ToChanged(String),
    Refresh,
    /// The answers to the load with this number.
    Loaded(u64, Answers),
    PersonChosen(Whose),
    SearchChanged(String),
    OnlyWithoutNote(bool),
    ShowMore,
    /// A click on an own booking of this day.
    DayOpened(Date),
}

/// Why the bookings of a project are missing.
#[derive(Debug, thiserror::Error)]
enum LoadError {
    #[error(transparent)]
    Harvest(#[from] HarvestError),
    /// Left out, the booking would be missing in the sums.
    #[error("Harvest sent a booking without a date.")]
    NoDate,
}

/// The bookings on one project.
async fn load_project(
    client: &HarvestClient,
    project_id: i64,
    from: &str,
    to: &str,
) -> Result<Vec<Booking>, LoadError> {
    let entries = client
        .list_all_project_time_entries(project_id, Some(from), Some(to))
        .await?;
    let bookings: Option<_> = entries.into_iter().map(Booking::new).collect();
    bookings.ok_or(LoadError::NoDate)
}

impl EasyHarvest {
    pub(super) fn update_bookings(&mut self, msg: BookingsMsg) -> Task<Message> {
        let own = self.harvest_user_id;
        let page = &mut self.bookings;
        match msg {
            BookingsMsg::ProjectQueryChanged(text) => page.project_query = text,
            BookingsMsg::ProjectChosen(id) => {
                page.project_query.clear();
                let chosen = std::mem::take(&mut page.projects);
                self.bookings.projects = self.with_project(chosen, id);
                return self.load_missing();
            }
            BookingsMsg::ProjectRemoved(id) => {
                page.remove(id);
                self.list_bookings();
            }
            BookingsMsg::PeriodChosen(period) => return self.choose_period(period),
            BookingsMsg::FromChanged(text) => {
                return self.change_period(|page| page.from_input = text);
            }
            BookingsMsg::ToChanged(text) => {
                return self.change_period(|page| page.to_input = text);
            }
            BookingsMsg::Refresh => return self.load_all(),
            BookingsMsg::Loaded(number, answers) => self.on_bookings_loaded(number, answers),
            BookingsMsg::PersonChosen(whose) => {
                page.whose = whose;
                page.filter(own);
            }
            BookingsMsg::SearchChanged(text) => {
                page.search = text;
                page.filter(own);
            }
            BookingsMsg::OnlyWithoutNote(is_on) => {
                page.only_without_note = is_on;
                page.filter(own);
            }
            BookingsMsg::ShowMore => page.shown += SHOWN_AT_ONCE,
            BookingsMsg::DayOpened(date) => return self.open_day(date),
        }
        Task::none()
    }

    fn choose_period(&mut self, period: Period) -> Task<Message> {
        let today = self.now.date();
        self.change_period(|page| {
            // The two dates begin with the days that are shown.
            if period == Period::FromTo
                && page.from_input.is_empty()
                && page.to_input.is_empty()
                && let Ok((first, last)) = page.days(today)
            {
                (page.from_input, page.to_input) = (first.swiss(), last.swiss());
            }
            page.period = period;
        })
    }

    /// Loads again only when `change` leads to other days.
    fn change_period(&mut self, change: impl FnOnce(&mut BookingsPageState)) -> Task<Message> {
        let today = self.now.date();
        let before = self.bookings.days(today);
        change(&mut self.bookings);
        if self.bookings.days(today) == before {
            Task::none()
        } else {
            self.load_all()
        }
    }

    /// When the page is opened: the bookings are loaded unless they are there and still right.
    pub(super) fn open_bookings(&mut self) -> Task<Message> {
        let page = &self.bookings;
        // The hours of an own timer go on, here as on the day page.
        let has_timer = |b: &Booking| b.is_running && Some(b.user_id) == self.harvest_user_id;
        let is_old = page.stale
            || page.answered.values().any(Option::is_some)
            || page.bookings.iter().any(has_timer);
        let bookings = if is_old {
            self.load_all()
        } else {
            self.load_missing()
        };
        // Without them there is little to choose from.
        let assignments = if matches!(self.assignments_load, AssignmentsLoad::Failed(_)) {
            self.load_assignments_task()
        } else {
            Task::none()
        };
        Task::batch([bookings, assignments])
    }

    /// The open page follows a new day, and a booking that Harvest confirmed after the page was
    /// opened. Called after every message.
    pub(super) fn follow_stale_bookings(&mut self) -> Task<Message> {
        if self.page == Page::Bookings && self.bookings.stale {
            self.load_all()
        } else {
            Task::none()
        }
    }

    /// Loads the bookings of all chosen projects anew. What was there before, or is still on its
    /// way, is for other days or old, and goes.
    fn load_all(&mut self) -> Task<Message> {
        self.bookings.forget_bookings();
        self.load_missing()
    }

    /// Asks Harvest for the bookings of the chosen projects that nobody asked for yet.
    fn load_missing(&mut self) -> Task<Message> {
        self.list_bookings();
        let page = &mut self.bookings;
        // What is not there yet cannot be old.
        page.stale &= !(page.answered.is_empty() && page.requests.is_empty());
        let projects = page.missing();
        let Ok((first, last)) = self.bookings.days(self.now.date()) else {
            return Task::none();
        };
        if projects.is_empty() {
            return Task::none();
        }
        // The requests name no user, but which bookings are the user's own must be known.
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        if self.harvest_user_id.is_none() {
            // Its answer loads the open page.
            return self.load_profile(Wait::Shown);
        }
        let (from, to) = (first.iso(), last.iso());
        self.bookings.number += 1;
        let number = self.bookings.number;
        let asked = projects.clone();
        let answers = async move {
            let mut requests = stream::iter(asked)
                .map(|id| {
                    let (client, from, to) = (&client, &from, &to);
                    async move {
                        let answer = load_project(client, id, from, to).await;
                        (id, answer.map_err(|e| super::report(&e)))
                    }
                })
                .buffered(AT_THE_SAME_TIME);
            let mut answers = Answers::new();
            while let Some(answer) = requests.next().await {
                answers.push(answer);
            }
            answers
        };
        let task = Task::perform(answers, move |answers| {
            Message::Bookings(BookingsMsg::Loaded(number, answers))
        });
        let (task, handle) = task.abortable();
        self.bookings.requests.push(Request {
            number,
            projects,
            _handle: handle.abort_on_drop(),
        });
        task
    }

    fn on_bookings_loaded(&mut self, number: u64, answers: Answers) {
        let page = &mut self.bookings;
        let Some(place) = page.requests.iter().position(|r| r.number == number) else {
            return;
        };
        let request = page.requests.remove(place);
        let mut found = Vec::new();
        for (id, answer) in answers {
            // One may have been removed meanwhile.
            if !request.projects.contains(&id) {
                continue;
            }
            let failure = match answer {
                Ok(bookings) => {
                    found.extend(bookings);
                    None
                }
                Err(reason) => Some(reason),
            };
            page.answered.insert(id, failure);
        }
        // The new ones first: of a booking that was moved between two answers the later one counts.
        found.append(&mut page.bookings);
        page.bookings = found;
        self.list_bookings();
    }

    /// Puts the bookings in order and lists what the filters leave.
    fn list_bookings(&mut self) {
        let own = self.harvest_user_id;
        let people = self.people_in(&self.bookings.bookings);
        let order: Vec<i64> = people.iter().filter_map(|p| p.whose.user_id(own)).collect();
        let page = &mut self.bookings;
        page.bookings = bookings::sorted(std::mem::take(&mut page.bookings), &order);
        page.people = people;
        page.filter(own);
    }

    /// Shows the day page with `date`.
    fn open_day(&mut self, date: Date) -> Task<Message> {
        self.current_date = date;
        self.entries.clear();
        let task = self.on_page_changed(Page::Day);
        // After the page change, which clears the banner: the month file may be unreadable.
        self.maybe_reload_work_day_store();
        self.recompute_expected_hours();
        task
    }
}
