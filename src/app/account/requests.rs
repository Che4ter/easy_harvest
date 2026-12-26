//! The requests that only read from Harvest. One of each kind runs at a time; its answer is taken,
//! and the request ended, at one place: [`EasyHarvest::on_answer`].

use crate::app::{EasyHarvest, Message, Page, Person, Task};
use easy_harvest_harvest::client::HarvestClient;
use iced::task::Handle;
use std::collections::HashMap;

/// What is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum AccountRequest {
    /// Who the token belongs to.
    User,
    /// The company and its web address.
    Company,
    /// The company's users.
    Directory,
    /// Weeks that are not submitted.
    Unsubmitted,
    /// The projects and tasks; the request also writes them to `cache/`.
    Assignments,
    /// The entries of the shown day.
    Day,
    /// A timer that runs since an earlier day, looked for after the entries of today.
    RunningTimer,
    /// The entries of the Billable page.
    Billable,
    /// The entries for the manual budgets of the Projects page.
    Projects,
    /// The hour budgets of the projects the user manages or has a share of.
    Budgets,
    /// Who booked how much of the budget of the project with this ID.
    Split(i64),
    /// The year of the Overtime page.
    Overtime,
    /// The entries of the Vacation page.
    Vacation,
    /// The current year of the team member with this ID, for their card.
    Member(i64),
    /// The first entry of the team member with this ID, who was just added.
    FirstWorkDay(i64),
    /// All past years of a person.
    PastYears(Person),
}

/// What the page says while a request runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum Wait {
    /// It goes on showing what is there.
    Quiet,
    /// "Loading…"
    Shown,
}

#[derive(Debug)]
struct Running {
    number: u64,
    wait: Wait,
    handle: Handle,
}

/// The requests whose answer is still to come.
#[derive(Debug, Default)]
pub(in crate::app) struct ReadRequests {
    running: HashMap<AccountRequest, Running>,
    /// Only goes up: no two requests have the same number.
    last_number: u64,
}

impl ReadRequests {
    fn start(&mut self, kind: AccountRequest, request: Running) {
        self.stop(kind);
        self.running.insert(kind, request);
    }

    /// `wait`, unless the page waits for the request of `kind` that runs: whoever replaces that
    /// one, it goes on waiting.
    fn wait_after(&self, kind: AccountRequest, wait: Wait) -> Wait {
        if self.is_shown(kind) {
            Wait::Shown
        } else {
            wait
        }
    }

    fn is_shown(&self, kind: AccountRequest) -> bool {
        let request = self.running.get(&kind);
        request.is_some_and(|request| request.wait == Wait::Shown)
    }

    /// Whether `number` is the request of `kind` that runs; it is over then.
    fn end(&mut self, kind: AccountRequest, number: u64) -> bool {
        let is_running = |request: &Running| request.number == number;
        let is_newest = self.running.get(&kind).is_some_and(is_running);
        if is_newest {
            self.running.remove(&kind);
        }
        is_newest
    }

    /// Stops the request of `kind`, if one runs. An answer that has arrived already counts for
    /// nothing.
    pub(in crate::app) fn stop(&mut self, kind: AccountRequest) {
        if let Some(request) = self.running.remove(&kind) {
            request.handle.abort();
        }
    }

    pub(in crate::app) fn stop_all(&mut self) {
        self.stop_where(|_| true);
    }

    pub(in crate::app) fn stop_where(&mut self, is_over: impl Fn(AccountRequest) -> bool) {
        for (_, request) in self.running.extract_if(|kind, _| is_over(*kind)) {
            request.handle.abort();
        }
    }

    pub(in crate::app) fn is_running(&self, kind: AccountRequest) -> bool {
        self.running.contains_key(&kind)
    }

    /// Whether a request of a kind that `is_meant` runs.
    pub(in crate::app) fn is_any_running(&self, is_meant: impl Fn(AccountRequest) -> bool) -> bool {
        self.running.keys().any(|&kind| is_meant(kind))
    }

    #[cfg(test)]
    pub(in crate::app) fn number_of(&self, kind: AccountRequest) -> Option<u64> {
        self.running.get(&kind).map(|request| request.number)
    }

    #[cfg(test)]
    pub(in crate::app) fn is_idle(&self) -> bool {
        self.running.is_empty()
    }

    /// How many requests were sent so far.
    #[cfg(test)]
    pub(in crate::app) fn sent(&self) -> u64 {
        self.last_number
    }

    #[cfg(test)]
    pub(in crate::app) fn handle_of(&self, kind: AccountRequest) -> Option<Handle> {
        let request = self.running.get(&kind);
        request.map(|request| request.handle.clone())
    }
}

impl EasyHarvest {
    /// Runs `request` until its answer is there, in the place of an earlier one of its kind. It is
    /// stopped when the user logs out or changes the account: its answer would be taken for the
    /// next account's. A future, not a task: that has exactly one answer, so no kind runs for ever.
    pub(in crate::app) fn for_account<T: Send + 'static>(
        &mut self,
        kind: AccountRequest,
        wait: Wait,
        request: impl Future<Output = T> + Send + 'static,
        to_message: impl FnOnce(T) -> Message + Send + 'static,
    ) -> Task<Message> {
        let requests = &mut self.account_requests.reads;
        requests.last_number += 1;
        let number = requests.last_number;
        let (task, handle) = Task::perform(request, move |answer| {
            Message::Answer(kind, number, Box::new(to_message(answer)))
        })
        .abortable();
        let wait = requests.wait_after(kind, wait);
        let request = Running {
            number,
            wait,
            handle,
        };
        requests.start(kind, request);
        task
    }

    /// [`Self::for_account`] for the entries of a user. While the app does not know who that is, the
    /// profile is asked for in their place, which loads the open page when it arrives: Harvest
    /// answers a request without a user id with everybody's entries.
    pub(in crate::app) fn for_user<T: Send + 'static, F: Future<Output = T> + Send + 'static>(
        &mut self,
        kind: AccountRequest,
        wait: Wait,
        request: impl FnOnce(HarvestClient, i64) -> F,
        to_message: impl FnOnce(T) -> Message + Send + 'static,
    ) -> Task<Message> {
        let wait = self.account_requests.reads.wait_after(kind, wait);
        // What was asked for before counts for nothing, also when nothing can be asked for now.
        self.account_requests.reads.stop(kind);
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        match self.user_of(kind) {
            Some(user_id) => self.for_account(kind, wait, request(client, user_id), to_message),
            None => self.load_profile(wait),
        }
    }

    /// Whose entries a request of `kind` is about; `None` while that is not known.
    fn user_of(&self, kind: AccountRequest) -> Option<i64> {
        match kind {
            AccountRequest::Day
            | AccountRequest::RunningTimer
            | AccountRequest::Overtime
            | AccountRequest::Vacation => self.effective_user_id(),
            AccountRequest::Member(id)
            | AccountRequest::FirstWorkDay(id)
            | AccountRequest::PastYears(Person::Member(id)) => Some(id),
            AccountRequest::User
            | AccountRequest::Company
            | AccountRequest::Directory
            | AccountRequest::Unsubmitted
            | AccountRequest::Assignments
            | AccountRequest::Billable
            | AccountRequest::Projects
            | AccountRequest::Budgets
            | AccountRequest::Split(_)
            | AccountRequest::PastYears(Person::Own) => self.harvest_user_id,
        }
    }

    /// Ends the request of `kind` with `number` and takes its answer. One that was replaced or
    /// stopped has none any more.
    pub(in crate::app) fn on_answer(
        &mut self,
        kind: AccountRequest,
        number: u64,
        answer: Message,
    ) -> Task<Message> {
        let is_newest = self.account_requests.reads.end(kind, number);
        // The pages are not there during the setup.
        let is_wanted = !self.is_setup_open() || answer.is_for_setup();
        if is_newest && is_wanted {
            self.handle(answer)
        } else {
            Task::none()
        }
    }

    /// Whether `page` says "Loading…": it waits for its own answer, or for the user first.
    pub(crate) fn is_loading(&self, page: &Page) -> bool {
        let own = match page {
            Page::Day => Some(AccountRequest::Day),
            Page::Billable => Some(AccountRequest::Billable),
            Page::ProjectTracking => Some(AccountRequest::Projects),
            Page::Stats => Some(AccountRequest::Overtime),
            Page::Vacation => Some(AccountRequest::Vacation),
            // Each member card, and each load of bookings, says so itself.
            Page::Team | Page::Bookings | Page::Settings => None,
        };
        let mut kinds = [Some(AccountRequest::User), own].into_iter().flatten();
        kinds.any(|kind| self.account_requests.reads.is_shown(kind))
    }

    /// Whether the answer to a request of `kind` is still to come.
    pub(crate) fn is_running(&self, kind: AccountRequest) -> bool {
        self.account_requests.reads.is_running(kind)
    }
}
