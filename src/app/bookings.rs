//! The Bookings page: what is booked on the chosen projects, by everybody whose bookings Harvest
//! gives the user. It only reads. The bookings and the names in them stay in memory.

use super::project_choice::project_name;
use super::{AssignmentsLoad, EasyHarvest, HarvestClient, Message, Page, Task};
use easy_harvest_core::bookings::{self, Booking, Filter, Listing};
use easy_harvest_core::search::Search;
use easy_harvest_core::time::Date;
use easy_harvest_harvest::client::HarvestError;
use iced::futures::{StreamExt, stream};
use iced::task::Handle;

#[cfg(test)]
mod tests;

/// The bookings shown at first, and how many more with each "Show more": a long list makes every
/// key slow.
const SHOWN_AT_ONCE: usize = 200;

/// The projects asked for at the same time: Harvest takes 100 requests in 15 seconds.
const AT_THE_SAME_TIME: usize = 3;

/// A smaller year is one that is still being typed, like the 202 of 2026.
const FIRST_YEAR: i32 = 1000;

/// A person Harvest gives no name of.
const UNNAMED: &str = "Unnamed person";

/// The days the bookings are from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Period {
    #[default]
    ThisMonth,
    LastMonth,
    ThisYear,
    /// The two typed dates.
    FromTo,
}

/// Why there is no first and last day. `Display` is the text the page shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum PeriodError {
    #[error("Enter both dates as DD.MM.YYYY.")]
    Date,
    #[error("The first date is after the last one.")]
    Order,
}

/// "Everyone" or one of the people found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersonChoice {
    pub user_id: Option<i64>,
    pub label: String,
}

impl std::fmt::Display for PersonChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Projects that could not be loaded for the same reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    pub projects: Vec<String>,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Load {
    /// Nothing was asked for, or the user is not known yet.
    #[default]
    NotLoaded,
    Loading,
    /// Every project has answered; some may have failed.
    Loaded,
}

/// The answer for each project.
type Answers = Vec<(i64, Result<Vec<Booking>, String>)>;

#[derive(Debug, Clone, Default)]
pub struct BookingsPageState {
    /// The chosen projects: `(id, project, client)`.
    pub projects: Vec<(i64, String, String)>,
    pub project_query: String,
    pub period: Period,
    pub from_input: String,
    pub to_input: String,
    /// `None` for everyone.
    pub user_id: Option<i64>,
    pub search: String,
    pub only_without_note: bool,
    pub load: Load,
    /// Something was booked since the bookings were loaded, or a new day began.
    pub stale: bool,
    pub bookings: Vec<Booking>,
    /// What the filters leave of `bookings`.
    pub listing: Listing,
    /// How many bookings of the listing are shown.
    pub shown: usize,
    /// Everyone and the people in `bookings`.
    pub people: Vec<PersonChoice>,
    pub failed: Vec<Failed>,
    /// Counts the loads: an answer to an older one is dropped.
    number: u64,
    /// Ends with the state: a load that is not wanted any more asks no further.
    request: Option<Handle>,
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
    /// - [`PeriodError::Order`] if the first date is after the last one.
    pub fn days(&self, today: Date) -> Result<(Date, Date), PeriodError> {
        let month = |start: Date| Some((start, Date::month_end(start.year(), start.month())?));
        let days = match self.period {
            Period::ThisMonth => today.shift_month(0).and_then(month),
            Period::LastMonth => today.shift_month(-1).and_then(month),
            Period::ThisYear => Date::year_bounds(today.year()),
            Period::FromTo => typed_date(&self.from_input).zip(typed_date(&self.to_input)),
        };
        let (first, last) = days.ok_or(PeriodError::Date)?;
        if first > last {
            return Err(PeriodError::Order);
        }
        Ok((first, last))
    }

    /// The name of the person with this id.
    pub fn person(&self, user_id: i64) -> &str {
        let known = self.people.iter().find(|p| p.user_id == Some(user_id));
        known.map_or(UNNAMED, |person| &person.label)
    }

    /// The name of the chosen project `id`.
    fn chosen_name(&self, id: i64) -> &str {
        let chosen = self.projects.iter().find(|(chosen, ..)| *chosen == id);
        project_name(chosen.map_or("", |(_, project, _)| project))
    }

    /// Lists what the filters leave, from the beginning.
    fn filter(&mut self) {
        let filter = Filter {
            user_id: self.user_id,
            search: Search::new(&self.search),
            only_without_note: self.only_without_note,
        };
        self.listing = bookings::list(&self.bookings, &filter);
        self.shown = SHOWN_AT_ONCE;
    }

    /// Forgets the bookings and stops their load; what the user chose stays.
    fn forget_bookings(&mut self) {
        self.number += 1;
        self.load = Load::NotLoaded;
        self.stale = false;
        self.request = None;
        self.bookings = Vec::new();
        self.people = Vec::new();
        self.failed = Vec::new();
        self.filter();
    }
}

fn typed_date(input: &str) -> Option<Date> {
    Date::parse_swiss(input.trim()).filter(|date| date.year() >= FIRST_YEAR)
}

#[derive(Debug, Clone)]
pub enum BookingsMsg {
    ProjectQueryChanged(String),
    ProjectChosen(i64),
    ProjectRemoved(i64),
    PeriodChosen(Period),
    FromChanged(String),
    ToChanged(String),
    Refresh,
    /// The answers to the load with this number.
    Loaded(u64, Answers),
    PersonChosen(Option<i64>),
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
        let page = &mut self.bookings;
        match msg {
            BookingsMsg::ProjectQueryChanged(text) => page.project_query = text,
            BookingsMsg::ProjectChosen(id) => {
                page.project_query.clear();
                let chosen = std::mem::take(&mut page.projects);
                self.bookings.projects = self.with_project(chosen, id);
                return self.load_bookings();
            }
            BookingsMsg::ProjectRemoved(id) => {
                page.projects.retain(|(chosen, ..)| *chosen != id);
                return self.load_bookings();
            }
            BookingsMsg::PeriodChosen(period) => return self.choose_period(period),
            BookingsMsg::FromChanged(text) => {
                return self.change_period(|page| page.from_input = text);
            }
            BookingsMsg::ToChanged(text) => {
                return self.change_period(|page| page.to_input = text);
            }
            BookingsMsg::Refresh => return self.load_bookings(),
            BookingsMsg::Loaded(number, answers) => self.on_bookings_loaded(number, answers),
            BookingsMsg::PersonChosen(user_id) => {
                page.user_id = user_id;
                page.filter();
            }
            BookingsMsg::SearchChanged(text) => {
                page.search = text;
                page.filter();
            }
            BookingsMsg::OnlyWithoutNote(is_on) => {
                page.only_without_note = is_on;
                page.filter();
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
            self.load_bookings()
        }
    }

    /// When the page is opened: the bookings are loaded unless they are there and still right.
    pub(super) fn open_bookings(&mut self) -> Task<Message> {
        let page = &self.bookings;
        let is_right = page.load != Load::NotLoaded && !page.stale && page.failed.is_empty();
        let bookings = if is_right {
            Task::none()
        } else {
            self.load_bookings()
        };
        // Without them there is little to choose from.
        let assignments = if matches!(self.assignments_load, AssignmentsLoad::Failed(_)) {
            self.assignments_gen += 1;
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
            self.load_bookings()
        } else {
            Task::none()
        }
    }

    /// Asks Harvest for the bookings of the chosen projects and days. What was there before, or is
    /// still on its way, is for another choice and goes.
    fn load_bookings(&mut self) -> Task<Message> {
        self.bookings.forget_bookings();
        let Ok((first, last)) = self.bookings.days(self.now.date()) else {
            return Task::none();
        };
        if self.bookings.projects.is_empty() {
            return Task::none();
        }
        // The requests name no user, but which bookings are the user's own must be known.
        let client = match self.own_requests(self.harvest_user_id) {
            Ok((client, _)) => client,
            Err(profile_first) => {
                // Its answer ends the wait and loads the open page.
                self.loading = self.client.is_some();
                return profile_first;
            }
        };
        let projects: Vec<i64> = self.bookings.projects.iter().map(|(id, ..)| *id).collect();
        let (from, to) = (first.iso(), last.iso());
        let number = self.bookings.number;
        let answers = async move {
            let mut requests = stream::iter(projects)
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
        self.bookings.request = Some(handle.abort_on_drop());
        self.bookings.load = Load::Loading;
        task
    }

    fn on_bookings_loaded(&mut self, number: u64, answers: Answers) {
        if number != self.bookings.number {
            return;
        }
        let mut found = Vec::new();
        let mut failed: Vec<Failed> = Vec::new();
        for (id, answer) in answers {
            match answer {
                Ok(bookings) => found.extend(bookings),
                Err(reason) => {
                    let project = self.bookings.chosen_name(id).to_owned();
                    match failed.iter_mut().find(|f| f.reason == reason) {
                        Some(same) => same.projects.push(project),
                        None => failed.push(Failed {
                            projects: vec![project],
                            reason,
                        }),
                    }
                }
            }
        }
        let people = self.people_in(&found);
        let order: Vec<i64> = people.iter().filter_map(|p| p.user_id).collect();
        let page = &mut self.bookings;
        page.load = Load::Loaded;
        page.request = None;
        page.failed = failed;
        page.bookings = bookings::sorted(found, &order);
        // Somebody who is not there cannot be chosen, so nothing would say why the list is empty.
        if !people.iter().any(|p| p.user_id == page.user_id) {
            page.user_id = None;
        }
        page.people = people;
        page.filter();
    }

    /// Everyone, the user, and the others by name. People with the same name get a number.
    fn people_in(&self, found: &[Booking]) -> Vec<PersonChoice> {
        let label = |(id, name): (i64, Option<&str>)| {
            let member = self.team_settings.member(id);
            let member = member.map(|m| &*m.display_name);
            let name = name.or(member.filter(|name| !name.trim().is_empty()));
            let is_own = self.harvest_user_id == Some(id);
            let label = if is_own {
                "You"
            } else {
                name.unwrap_or(UNNAMED)
            };
            (!is_own, label.to_lowercase(), id, label.to_owned())
        };
        let mut people: Vec<_> = bookings::people(found).into_iter().map(label).collect();
        people.sort_unstable();
        let mut choices = vec![PersonChoice {
            user_id: None,
            label: "Everyone".to_owned(),
        }];
        let mut previous = String::new();
        let mut same = 1;
        for (_, lower, id, mut label) in people {
            same = if lower == previous { same + 1 } else { 1 };
            previous = lower;
            if same > 1 {
                label = format!("{label} ({same})");
            }
            choices.push(PersonChoice {
                user_id: Some(id),
                label,
            });
        }
        choices
    }

    /// Whether the user's own bookings are all that Harvest gives them of a project, as far as it
    /// can be told: they do not manage it, and nobody else's came.
    fn sees_only_own(&self, project_id: i64) -> bool {
        let assignment = self.assignments.iter().find(|a| a.project.id == project_id);
        let mut others = self.bookings.bookings.iter();
        !self.harvest_user_is_admin
            && assignment.is_some_and(|a| !a.is_project_manager)
            && !others
                .any(|b| b.project_id == project_id && Some(b.user_id) != self.harvest_user_id)
    }

    /// Says of which chosen projects the user sees only their own bookings; `None` without any,
    /// and before the bookings are there.
    pub(crate) fn own_bookings_only_text(&self) -> Option<String> {
        let page = &self.bookings;
        if page.load != Load::Loaded {
            return None;
        }
        let own = page
            .projects
            .iter()
            .filter(|(id, ..)| self.sees_only_own(*id));
        let own: Vec<&str> = own.map(|(_, project, _)| project_name(project)).collect();
        if own.is_empty() {
            None
        } else if page.projects.len() == 1 {
            Some("You see only your own bookings of this project.".to_owned())
        } else {
            Some(format!(
                "You see only your own bookings of {}.",
                own.join(", ")
            ))
        }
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
