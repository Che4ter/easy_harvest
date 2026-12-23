//! Leaving one Harvest account, by a log out or for another one, so that nothing of it reaches the next one.

use super::{
    BillablePageState, EasyHarvest, HarvestClient, Message, Page, ProjectTrackingPageState, Task,
    TeamPageState, TemplateFormState, VacationMsg, VacationPageState, append_problem_banner,
    entry_save, setup,
};
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::{cache, token};
use iced::task::Handle;
use std::collections::HashMap;

#[cfg(test)]
mod tests;

/// What `answer` says about a change in Harvest that failed; `None` for every other answer.
fn failed_change(answer: &Message) -> Option<String> {
    match answer {
        Message::Entry(answer) => entry_save::failed_entry(answer),
        Message::Vacation(VacationMsg::EntriesCreated(Err(e))) => Some(e.text_for_left_account()),
        Message::Vacation(VacationMsg::EntryDeleted(_, Err(e))) => {
            Some(format!("A booking was not deleted: {e}"))
        }
        _ => None,
    }
}

/// The requests for the account in use.
#[derive(Debug, Default)]
pub(super) struct AccountRequests {
    pub(super) running: HashMap<AccountRequest, Handle>,
    /// The projects were asked for by hand and have not arrived: until then the cache does not count.
    pub(super) is_refresh_awaited: bool,
    /// The number of the account; every other one gets a higher one.
    account: u64,
}

/// Requests whose answer carries no request number; one of each kind runs at a time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum AccountRequest {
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

impl EasyHarvest {
    /// `task`, stopped when the user logs out or changes the account: its answer would be taken for the next account's.
    /// It replaces an earlier request of its kind.
    pub(super) fn for_account(
        &mut self,
        kind: AccountRequest,
        task: Task<Message>,
    ) -> Task<Message> {
        let (task, handle) = task.abortable();
        if let Some(earlier) = self.account_requests.running.insert(kind, handle) {
            earlier.abort();
        }
        task
    }

    /// Stops the request of this kind, if one runs.
    pub(super) fn stop_for_account(&mut self, kind: AccountRequest) {
        if let Some(request) = self.account_requests.running.remove(&kind) {
            request.abort();
        }
    }

    /// `task`, whose answer counts only as long as the account is in use. For what changes
    /// something in Harvest: it is not stopped halfway.
    pub(super) fn answer_for_account(&self, task: Task<Message>) -> Task<Message> {
        let account = self.account_requests.account;
        task.map(move |answer| Message::OfAccount(account, Box::new(answer)))
    }

    /// The ID of the account the requests go to. The one in the settings can be another: they are
    /// common to all computers with this data folder, the token is not.
    pub(crate) fn account_id_in_use(&self) -> &str {
        let client = self.client.as_ref();
        client.map_or(&self.settings.account_id, HarvestClient::account_id)
    }

    /// Whether another computer has changed the account and this one still uses the one before.
    /// After a log out there no other account is known.
    pub(crate) fn is_account_changed_elsewhere(&self) -> bool {
        let common = &self.settings.account_id;
        !common.is_empty() && self.account_id_in_use() != common
    }

    /// Whether `account` is the number of the account in use.
    pub(super) fn is_account_in_use(&self, account: u64) -> bool {
        self.account_requests.account == account
    }

    /// Reports a change that failed after its account was left: the user takes it for done.
    /// Everything else in `answer` is about data the app no longer shows.
    pub(super) fn on_answer_for_left_account(&mut self, answer: &Message) {
        if let Some(text) = failed_change(answer) {
            super::append_banner(
                &mut self.error_banner,
                format!("From an earlier login: {text}"),
            );
        }
    }

    /// Asks Harvest who the token belongs to; every such request goes through here.
    pub(super) fn load_profile(&mut self) -> Task<Message> {
        let task = self.load_current_user_task();
        self.for_account(AccountRequest::User, task)
    }

    /// Clears the token and all per-account state, then asks for the token again. The account in
    /// the common settings stays when it is one that only another computer uses.
    pub(super) fn on_settings_disconnect(&mut self) -> Task<Message> {
        // Clear token from the credential store and any legacy file.
        let clear_result = token::clear(&*self.credentials, &self.settings.data_dir);
        self.take_over_settings();
        if !self.is_account_changed_elsewhere() {
            self.settings.account_id = String::new();
            self.forget_web_address();
        }
        self.connect = self.connect.after_logout();
        self.error_banner = None;
        self.save_settings_or_warn();
        self.client = None;
        self.forget_account();
        // A failed removal stays in the token notice; the banner keeps a save error.
        self.token_notice = clear_result.err().map(|e| super::report(&e));
        self.setup.step = setup::first_step(false, false);
        self.page = Page::Settings;
        Task::none()
    }

    /// Forgets what the account or its user could see, in memory and in `cache/`, before somebody
    /// else uses the app. What the user entered stays: the work days, the pensum, the team, the
    /// budgets, the templates and the favorites.
    pub(super) fn forget_account(&mut self) {
        if self.is_setup_open() {
            // Nothing of it is in the data folder, which may be that of another computer.
            self.forget_loaded();
            return;
        }
        if let Err(e) = cache::clear(&self.settings.data_dir) {
            super::append_banner(
                &mut self.error_banner,
                format!("The saved project list could not be removed: {e}"),
            );
        }
        easy_harvest_store::leftovers::remove_company_users(&self.settings.data_dir);
        let problems = self.forget_loaded();
        append_problem_banner(&mut self.error_banner, problems);
    }

    /// [`Self::forget_account`], but what is known about vacation booked with old hours stays: the
    /// user it belongs to connects again.
    pub(super) fn forget_account_but_corrections(&mut self) {
        let follow_ups = std::mem::take(&mut self.pensum.follow_ups);
        let booked_parts = std::mem::take(&mut self.pensum.booked_parts);
        self.forget_account();
        self.pensum.follow_ups = follow_ups;
        self.pensum.booked_parts = booked_parts;
    }

    /// The part of [`Self::forget_account`] in memory; returns the problems of the budgets,
    /// which are read again.
    ///
    /// The request numbers only go up: an answer for the old account that is still on its way
    /// must not match the first request of the next one.
    pub(super) fn forget_loaded(&mut self) -> Vec<LoadProblem> {
        for (_, request) in self.account_requests.running.drain() {
            request.abort();
        }
        self.account_requests.is_refresh_awaited = false;
        self.account_requests.account += 1;
        self.forget_unsubmitted_weeks();
        self.harvest_user_id = None;
        self.harvest_user_is_admin = false;
        self.impersonating = None;
        self.recompute_expected_hours();
        self.running_since = None;
        self.forget_assignments();
        self.entries = Vec::new();
        let cur_today = self.now.date();
        let cur_year = cur_today.year();
        self.vacation = VacationPageState::new(cur_year);
        self.billable = BillablePageState::new(cur_year);
        let (project_tracking, problems) = if self.is_setup_open() {
            let empty = ProjectTrackingPageState {
                year: cur_year,
                ..Default::default()
            };
            (empty, Vec::new())
        } else {
            ProjectTrackingPageState::new(&self.settings.data_dir, cur_year, cur_today)
        };
        self.project_tracking = project_tracking;
        self.template_form = TemplateFormState::default();
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.overtime_adj_form = None;
        self.entry_form = None;
        self.pending_delete = None;
        self.booking.forget_deletions();
        self.pensum.close_lists();
        self.pensum.follow_ups.clear();
        self.pensum.booked_parts.clear();
        self.loading = false;
        self.entries_gen += 1;
        self.assignments_gen += 1;
        self.vacation_gen += 1;
        self.billable_gen += 1;
        self.stats_gen += 1;
        self.project_tracking_gen += 1;
        self.managed_budgets_gen += 1;
        self.carryover_jobs.stop_all();
        self.team = TeamPageState {
            last_card_request: self.team.last_card_request,
            ..TeamPageState::new()
        };
        problems
    }
}
