//! Leaving one Harvest account.

use super::{
    BillablePageState, EasyHarvest, Message, Page, ProjectTrackingPageState, Task,
    TemplateFormState, VacationPageState, append_problem_banner, startup,
};
use easy_harvest_core::state::templates::Templates;
use easy_harvest_store::{Tracked, token};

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
    pub(super) fn for_account(
        &mut self,
        kind: AccountRequest,
        task: Task<Message>,
    ) -> Task<Message> {
        let (task, handle) = task.abortable();
        self.account_requests.insert(kind, handle);
        task
    }

    /// Clears the token and all per-account state, then returns to the setup wizard.
    pub(super) fn on_settings_disconnect(&mut self) -> Task<Message> {
        // Clear token from the credential store and any legacy file.
        let clear_result = token::clear(&*self.credentials, &self.settings.data_dir);
        self.settings.account_id = String::new();
        self.reset_unsubmitted();
        self.error_banner = None;
        self.save_settings_or_warn();
        self.client = None;
        self.harvest_user_id = None;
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
        self.overtime_adj_form = None;
        self.entry_form = None;
        self.pending_delete = None;
        self.set_templates(Tracked::<Templates>::default());
        self.cached_project_options = Vec::new();
        self.team.stats.clear();
        // A failed removal stays in the token notice; the banner keeps a save error.
        append_problem_banner(&mut self.error_banner, problems);
        self.token_notice = clear_result.err().map(|e| super::report(&e));
        self.loading = false;
        self.entries_gen = 0;
        self.vacation_gen = 0;
        self.billable_gen = 0;
        self.stats_gen = 0;
        self.project_tracking_gen = 0;
        self.team.r#gen = 0;
        // Determine wizard step: skip data-folder step if bootstrap exists.
        self.wizard_step = startup::first_wizard_step();
        self.page = Page::Settings;
        Task::none()
    }
}
