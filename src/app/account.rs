//! Leaving one Harvest account, so that nothing of it reaches the next one.

use super::{
    BillablePageState, EasyHarvest, Message, Page, ProjectTrackingPageState, Task, TeamPageState,
    TemplateFormState, VacationPageState, append_problem_banner, startup,
};
use easy_harvest_store::{cache, token};

#[cfg(test)]
mod tests;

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
}

impl EasyHarvest {
    /// `task`, stopped when the user logs out: its answer would be taken for the next account's.
    /// It replaces an earlier request of its kind.
    pub(super) fn for_account(
        &mut self,
        kind: AccountRequest,
        task: Task<Message>,
    ) -> Task<Message> {
        let (task, handle) = task.abortable();
        if let Some(earlier) = self.account_requests.insert(kind, handle) {
            earlier.abort();
        }
        task
    }

    /// Asks Harvest who the token belongs to; every such request goes through here.
    pub(super) fn load_profile(&mut self) -> Task<Message> {
        let task = self.load_current_user_task();
        self.for_account(AccountRequest::User, task)
    }

    /// Clears the token and all per-account state, then returns to the setup wizard.
    ///
    /// The request numbers only go up: an answer for the old account that is still on its way
    /// must not match the first request of the next one.
    pub(super) fn on_settings_disconnect(&mut self) -> Task<Message> {
        for (_, request) in self.account_requests.drain() {
            request.abort();
        }
        // Clear token from the credential store and any legacy file.
        let clear_result = token::clear(&*self.credentials, &self.settings.data_dir);
        self.settings.account_id = String::new();
        self.reset_unsubmitted();
        self.error_banner = None;
        self.save_settings_or_warn();
        if let Err(e) = cache::clear(&self.settings.data_dir) {
            super::append_banner(
                &mut self.error_banner,
                format!("The saved project list could not be removed: {e}"),
            );
        }
        easy_harvest_store::leftovers::remove_company_users(&self.settings.data_dir);
        self.client = None;
        self.harvest_user_id = None;
        self.harvest_user_is_admin = false;
        self.impersonating = None;
        self.recompute_expected_hours();
        self.running_since = None;
        self.assignments = Vec::new();
        self.entries = Vec::new();
        let cur_today = self.now.date();
        let cur_year = cur_today.year();
        self.vacation = VacationPageState::new(cur_year);
        self.billable = BillablePageState::new(cur_year);
        let (project_tracking, problems) =
            ProjectTrackingPageState::new(&self.settings.data_dir, cur_year, cur_today);
        self.project_tracking = project_tracking;
        self.template_form = TemplateFormState::default();
        self.year_balance = None;
        self.holiday_stats = None;
        self.month_summaries = None;
        self.overtime_adj_form = None;
        self.entry_form = None;
        self.pending_delete = None;
        self.pensum.close_lists();
        self.pensum.follow_ups.clear();
        self.pensum.booked_parts.clear();
        self.cached_project_options = Vec::new();
        // A failed removal stays in the token notice; the banner keeps a save error.
        append_problem_banner(&mut self.error_banner, problems);
        self.token_notice = clear_result.err().map(|e| super::report(&e));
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
        // Determine wizard step: skip data-folder step if bootstrap exists.
        self.wizard_step = startup::first_wizard_step();
        self.page = Page::Settings;
        Task::none()
    }
}
