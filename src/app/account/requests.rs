//! The requests that only read from Harvest. One of each kind runs at a time; its answer is taken,
//! and the request ended, at one place: [`EasyHarvest::on_answer`].

use crate::app::setup::is_for_setup;
use crate::app::{EasyHarvest, Message, Task};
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
}

#[derive(Debug)]
struct Running {
    number: u64,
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
    fn start(&mut self, kind: AccountRequest, number: u64, handle: Handle) {
        self.stop(kind);
        self.running.insert(kind, Running { number, handle });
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
        for (_, request) in self.running.drain() {
            request.handle.abort();
        }
    }

    pub(in crate::app) fn is_running(&self, kind: AccountRequest) -> bool {
        self.running.contains_key(&kind)
    }

    #[cfg(test)]
    pub(in crate::app) fn number_of(&self, kind: AccountRequest) -> Option<u64> {
        self.running.get(&kind).map(|request| request.number)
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
        requests.start(kind, number, handle);
        task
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
        let is_wanted = !self.is_setup_open() || is_for_setup(&answer);
        if is_newest && is_wanted {
            self.handle(answer)
        } else {
            Task::none()
        }
    }

    /// Whether the answer to a request of `kind` is still to come.
    pub(crate) fn is_running(&self, kind: AccountRequest) -> bool {
        self.account_requests.reads.is_running(kind)
    }
}
