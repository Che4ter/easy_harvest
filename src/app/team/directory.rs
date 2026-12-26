//! The list of the company's users, for the search that fills the form for a new team member.
//!
//! Only administrators get it from Harvest. It holds names and addresses of a whole company, so it
//! is loaded only in team lead mode and once the settings are open, and never written to a file.

use super::{TeamMsg, TeamPageState};
use crate::app::account::{AccountRequest, Wait};
use crate::app::{EasyHarvest, Message, Page, Task, report};
use easy_harvest_core::models::User;
use easy_harvest_core::search::{Search, SearchText};

#[cfg(test)]
mod tests;

/// An active user of the company, with what the search finds and shows.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct DirectoryUser {
    pub id: i64,
    pub name: String,
    pub email: String,
}

/// Leaves out the name and the e-mail address.
impl std::fmt::Debug for DirectoryUser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DirectoryUser")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl DirectoryUser {
    /// `None` for a user who has left.
    fn new(user: User) -> Option<Self> {
        user.is_active.then(|| Self {
            id: user.id,
            name: format!("{} {}", user.first_name, user.last_name),
            email: user.email,
        })
    }
}

impl TeamPageState {
    /// The people the search field finds, by name, address or number; nobody while it is empty.
    pub(crate) fn found_in_directory(&self) -> impl Iterator<Item = &DirectoryUser> {
        let id = self.directory_query.trim().parse::<i64>().ok();
        let search = Search::new(&self.directory_query);
        let users = self.directory.iter().flatten();
        users.filter(move |user| match id {
            Some(id) => user.id == id,
            None if search.is_empty() => false,
            None => search.matches(&SearchText::new([user.name.as_str(), &user.email])),
        })
    }
}

impl EasyHarvest {
    fn may_use_directory(&self) -> bool {
        self.harvest_user_is_admin && self.settings.team_lead_mode
    }

    /// Loads the list when the settings are open and it was not asked for yet, and forgets it when
    /// it is not needed any more. Runs after every message: the page, the mode and the account
    /// change in many places, the mode also on another computer.
    pub(in crate::app) fn follow_directory(&mut self) -> Task<Message> {
        if !self.may_use_directory() {
            self.forget_directory();
            return Task::none();
        }
        // The pages after a log out cover the settings.
        let is_shown = self.page == Page::Settings && self.setup_step().is_none();
        let was_asked = self.team.directory.is_some()
            || self.is_running(AccountRequest::Directory)
            || self.team.directory_error.is_some();
        if is_shown && !was_asked {
            self.load_directory()
        } else {
            Task::none()
        }
    }

    fn forget_directory(&mut self) {
        self.account_requests.reads.stop(AccountRequest::Directory);
        self.team.directory = None;
        self.team.directory_error = None;
        self.team.directory_query.clear();
    }

    /// Asks Harvest for the list, also when there is one.
    pub(super) fn load_directory(&mut self) -> Task<Message> {
        let Some(client) = self.client.clone().filter(|_| self.may_use_directory()) else {
            return Task::none();
        };
        self.team.directory_error = None;
        self.for_account(
            AccountRequest::Directory,
            Wait::Quiet,
            async move {
                let users = client.list_all_users().await.map_err(|e| report(&e))?;
                Ok(users.into_iter().filter_map(DirectoryUser::new).collect())
            },
            |result| Message::Team(TeamMsg::DirectoryLoaded(result)),
        )
    }

    pub(super) fn on_directory_loaded(&mut self, result: Result<Vec<DirectoryUser>, String>) {
        match result {
            Ok(users) => self.team.directory = Some(users),
            Err(e) => self.team.directory_error = Some(e),
        }
    }

    /// Fills the form for a new member with the picked user.
    pub(super) fn on_directory_pick(&mut self, id: i64) {
        let mut users = self.team.directory.iter().flatten();
        if let Some(user) = users.find(|u| u.id == id) {
            self.team.add_form.name_input.clone_from(&user.name);
            self.team.add_form.id_input = user.id.to_string();
            self.team.add_form.error = None;
        }
        self.team.directory_query.clear();
    }
}
