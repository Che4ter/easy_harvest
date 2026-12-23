//! The client of the Harvest account in use, and leaving that account, by a log out or for another one, so that nothing of it reaches the next one.

use super::entry_save::failed_save;
use super::{
    BillablePageState, EasyHarvest, Message, Page, ProjectTrackingPageState, Task, TeamPageState,
    TemplateFormState, VacationMsg, VacationPageState, append_banner, append_problem_banner,
    startup,
};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_harvest::client::HarvestClient;
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::{cache, token};
use iced::task::Handle;
use std::collections::HashMap;

#[cfg(test)]
mod tests;

/// The requests for the account in use.
#[derive(Debug, Default)]
pub(super) struct AccountRequests {
    pub(super) running: HashMap<AccountRequest, Handle>,
    /// The number of the account; every other one gets a higher one.
    account: u64,
    /// The first number after the last change of the data folder that led to another account.
    since_folder_change: u64,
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
    /// The storage problems of `loaded` replace the earlier ones; the advice about an old
    /// plaintext token stays until it is closed.
    pub(super) fn keep_token_notices(&mut self, loaded: &token::TokenLoad) {
        self.token_notice = loaded.notice();
        if let Some(notice) = loaded.old_file_notice() {
            self.old_token_notice = Some(notice);
        }
    }

    /// Builds the client for the account of the settings with the stored token, if there is one.
    /// The notice says why it cannot be done; it never holds the token.
    pub(super) fn set_up_client(&mut self, token: Option<ApiToken>) {
        let client = token.map(|token| HarvestClient::new(&token, &self.settings.account_id));
        self.client = client.and_then(|client| {
            client
                .map_err(|e| {
                    let reason = super::report(&e);
                    append_banner(
                        &mut self.token_notice,
                        format!("The connection to Harvest could not be set up: {reason}"),
                    );
                })
                .ok()
        });
    }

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

    /// Takes an answer for `account`, which is no longer in use. A change that failed there is told
    /// all the same, because it can have left something in Harvest; the rest is of no interest.
    pub(super) fn on_answer_of_left_account(&mut self, account: u64, answer: &Message) {
        let failure = match answer {
            Message::Vacation(VacationMsg::EntriesCreated(Err(e))) => Some(e.banner_text()),
            Message::Entry(answer) => failed_save(answer),
            _ => None,
        };
        let Some(failure) = failure else {
            return;
        };
        tracing::warn!(error = %failure, "a change for an account that was left has failed");
        let text = if self.client.is_none() {
            failure
        } else if account < self.account_requests.since_folder_change {
            // The user did not choose another account; the settings in the folder name it.
            format!("This is from before you changed the data folder. {failure}")
        } else {
            format!("This is about the account you used before. {failure}")
        };
        append_banner(&mut self.error_banner, text.clone());
        self.leaving.note_failure(text);
    }

    /// Whether `account` is the number of the account in use.
    pub(super) fn is_account_in_use(&self, account: u64) -> bool {
        self.account_requests.account == account
    }

    /// Asks Harvest who the token belongs to; every such request goes through here.
    pub(super) fn load_profile(&mut self) -> Task<Message> {
        let task = self.load_current_user_task();
        self.for_account(AccountRequest::User, task)
    }

    /// Clears the token and all per-account state, then returns to the setup wizard.
    pub(super) fn on_settings_disconnect(&mut self) -> Task<Message> {
        // Clear token from the credential store and any legacy file.
        let clear_result = token::clear(&*self.credentials, &self.settings.data_dir);
        self.settings.account_id = String::new();
        self.connect = self.connect.after_logout();
        self.forget_web_address();
        self.error_banner = None;
        self.save_settings_or_warn();
        self.client = None;
        self.forget_account();
        // A failed removal stays in the token notice; the banner keeps a save error.
        self.token_notice = clear_result.err().map(|e| super::report(&e));
        // Determine wizard step: skip data-folder step if bootstrap exists.
        self.wizard_step = startup::first_wizard_step();
        self.page = Page::Settings;
        Task::none()
    }

    /// Forgets what the account or its user could see, in memory and in `cache/`, before somebody
    /// else uses the app. What the user entered stays: the work days, the pensum, the team, the
    /// budgets, the templates and the favorites.
    pub(super) fn forget_account(&mut self) {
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

    /// [`Self::forget_loaded`] when the settings of another data folder name another account.
    pub(super) fn forget_loaded_with_folder(&mut self) {
        // Every store of the new folder is read after this, with its problems.
        self.forget_loaded();
        self.account_requests.since_folder_change = self.account_requests.account;
    }

    /// The part of [`Self::forget_account`] in memory; returns the problems of the budgets,
    /// which are read again.
    ///
    /// The request numbers only go up: an answer for the old account that is still on its way
    /// must not match the first request of the next one.
    fn forget_loaded(&mut self) -> Vec<LoadProblem> {
        for (_, request) in self.account_requests.running.drain() {
            request.abort();
        }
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
        let (project_tracking, problems) =
            ProjectTrackingPageState::new(&self.settings.data_dir, cur_year, cur_today);
        self.project_tracking = project_tracking;
        *self.bookings = self.bookings.for_next_account();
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
