//! The client of the Harvest account in use, and leaving that account, by a log out or for another one, so that nothing of it reaches the next one.

use super::entry_save::{QuickChange, failed_entry};
use super::past_years::PastYears;
use super::pensum::Changer;
use super::{
    BillablePageState, EasyHarvest, EntryMsg, Message, Page, ProjectTrackingPageState, Task,
    TeamPageState, TemplateFormState, Topic, VacationMsg, VacationPageState, off_thread, setup,
};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::time::Timestamp;
use easy_harvest_harvest::client::HarvestClient;
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::{cache, token};
use requests::ReadRequests;
use std::sync::Arc;

mod requests;
#[cfg(test)]
mod tests;

pub(crate) use requests::AccountRequest;
pub(super) use requests::Wait;

/// What `answer` says about a change in Harvest that failed; `None` for every other answer.
fn failed_change(answer: &Message) -> Option<String> {
    match answer {
        Message::Entry(answer) => failed_entry(answer),
        Message::Vacation(VacationMsg::EntriesCreated(Err(e))) => Some(e.text_for_left_account()),
        Message::Vacation(VacationMsg::EntryDeleted(_, Err(e))) => {
            Some(QuickChange::Deletion.failed(e))
        }
        _ => None,
    }
}

/// What kind of change `answer` is about, for the log: the text for the user names days.
fn kind_of_change(answer: &Message) -> &'static str {
    match answer {
        Message::Entry(answer) => match **answer {
            EntryMsg::Created(..) => "new entry",
            EntryMsg::Updated(..) => "changed entry",
            EntryMsg::Deleted(..) => "deleted entry",
            _ => "timer",
        },
        Message::Vacation(VacationMsg::EntryDeleted(..)) => "deleted vacation",
        _ => "vacation booking",
    }
}

/// Whether quitting waits for the change that `answer` is about.
fn is_waited_for(answer: &Message) -> bool {
    match answer {
        Message::Entry(answer) => {
            matches!(**answer, EntryMsg::Created(..) | EntryMsg::Updated(..))
        }
        Message::Vacation(answer) => matches!(answer, VacationMsg::EntriesCreated(_)),
        _ => false,
    }
}

/// The requests for the account in use.
#[derive(Debug, Default)]
pub(super) struct AccountRequests {
    pub(super) reads: ReadRequests,
    /// The bookings that such requests have brought, of the past years above all.
    pub(super) past_years: PastYears,
    /// The projects were asked for by hand and have not arrived: until then the cache does not count.
    pub(super) is_refresh_awaited: bool,
    /// The number of the account; every other one gets a higher one.
    account: u64,
    /// When Harvest was last asked who the user is.
    user_asked_at: Option<Timestamp>,
    /// When the shown day was asked for, until it is there: a failure is tried again.
    pub(super) day_asked_at: Option<Timestamp>,
    /// The first number after the last change of the data folder that led to another account.
    since_folder_change: u64,
}

/// Seconds between two tries of the clock, for the user and for the shown day: the Wi-Fi is there
/// soon after the start, and an outage of hours costs Harvest one small request a minute.
pub(super) const RETRY_SECS: i64 = 60;

/// When a failed request may be sent again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Retry {
    /// The user came back to the app.
    Now,
    /// The clock asks, so only after a while.
    WhenDue,
}

impl EasyHarvest {
    /// Keeps the token that `loaded` found. Its storage problems replace the earlier ones; the
    /// advice about an old plaintext token stays until it is closed.
    pub(super) fn keep_token_load(&mut self, loaded: &token::TokenLoad) {
        // A store that cannot be read says nothing about what is in it.
        if let Some(token) = &loaded.token {
            self.connect.saved_token = token.clone();
        }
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
                    let line = format!("The connection to Harvest could not be set up: {reason}");
                    self.token_notice = Some(match self.token_notice.take() {
                        Some(earlier) => format!("{earlier}\n{line}"),
                        None => line,
                    });
                })
                .ok()
        });
    }

    /// Apply the token loaded at startup: build the client, pick the first
    /// page and keep any storage problem as the token notice.
    pub(super) fn apply_token_load(&mut self, loaded: token::TokenLoad) {
        self.keep_token_load(&loaded);
        self.set_up_client(loaded.token);
        self.page = if self.client.is_some() && !self.settings.account_id.is_empty() {
            Page::Day
        } else {
            Page::Settings
        };
    }

    /// `task`, whose answer counts only as long as the account is in use. For what changes
    /// something in Harvest: it is not stopped halfway.
    pub(super) fn answer_for_account(&self, task: Task<Message>) -> Task<Message> {
        let account = self.account_requests.account;
        task.map(move |answer| Message::OfAccount(account, Box::new(answer)))
    }

    /// Takes the answer to a change in Harvest. A list that is being read is asked for again: what
    /// is on its way can be from before the change. Whoever waits for the list goes on waiting.
    pub(super) fn on_answer_to_change(&mut self, answer: Message) -> Task<Message> {
        // The running timer is looked for after the entries of the day.
        let is_day_read =
            self.is_running(AccountRequest::Day) || self.is_running(AccountRequest::RunningTimer);
        let is_vacation_read = self.is_running(AccountRequest::Vacation);
        let task = self.handle(answer);
        let day = is_day_read.then(|| self.load_day(Wait::Quiet));
        let vacation = is_vacation_read.then(|| self.load_vacation(Wait::Quiet));
        Task::batch([Some(task), day, vacation].into_iter().flatten())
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

    /// Takes an answer for `account`, which is no longer in use. A change that failed there is told
    /// all the same, because it can have left something in Harvest; the rest is of no interest.
    pub(super) fn on_answer_of_left_account(&mut self, account: u64, answer: &Message) {
        let Some(failure) = failed_change(answer) else {
            return;
        };
        tracing::warn!(
            change = kind_of_change(answer),
            "a change for an account that was left has failed"
        );
        let text = if self.client.is_none() {
            failure
        } else if account < self.account_requests.since_folder_change {
            // The user did not choose another account; the settings in the folder name it.
            format!("This is from before you changed the data folder. {failure}")
        } else {
            format!("This is about the account you used before. {failure}")
        };
        let topic = Topic::LeftAccount(self.notices.next_number());
        self.notices.add(topic, text.clone());
        self.leaving.is_update_left_to_user = true;
        if is_waited_for(answer) {
            self.leaving.note_failure(topic, text);
        }
    }

    /// Whether `account` is the number of the account in use.
    pub(super) fn is_account_in_use(&self, account: u64) -> bool {
        self.account_requests.account == account
    }

    /// Asks Harvest who the token belongs to; every such request goes through here.
    pub(super) fn load_profile(&mut self, wait: Wait) -> Task<Message> {
        self.say_closed_lines_again();
        self.account_requests.user_asked_at = Some(self.now_stamp);
        self.load_current_user(wait)
    }

    /// Asks again who the user is after a failure, which a start without a network ends in; the
    /// answer loads the rest. With the clock at most every [`RETRY_SECS`].
    pub(super) fn retry_profile(&mut self, retry: Retry) -> Task<Message> {
        let requests = &self.account_requests;
        let is_missing = self.client.is_some() && self.harvest_user_id.is_none();
        let is_running = self.is_running(AccountRequest::User);
        let is_due = retry == Retry::Now
            || requests
                .user_asked_at
                .is_none_or(|asked| self.now_stamp.is_due(asked, RETRY_SECS));
        if is_missing && !is_running && is_due && !self.is_setup_open() {
            self.load_profile(Wait::Quiet)
        } else {
            Task::none()
        }
    }

    /// Clears the token and all per-account state, then asks for the token again. The account in
    /// the common settings stays when it is one that only another computer uses.
    pub(super) fn on_settings_disconnect(&mut self) -> Task<Message> {
        // Clear token from the credential store and any legacy file.
        let credentials = Arc::clone(&self.off_thread.credentials);
        let dir = self.settings.data_dir.clone();
        self.off_thread(
            off_thread::Kind::CredentialStore,
            move || token::clear(&*credentials, &dir),
            |app, cleared| {
                let has_failed = cleared.is_err();
                app.log_out(cleared);
                if has_failed {
                    app.tell_before_leaving()
                } else {
                    Task::none()
                }
            },
        );
        Task::none()
    }

    /// Forgets the account, whose token is `cleared`.
    fn log_out(&mut self, cleared: Result<(), token::TokenStoreError>) {
        self.take_over_settings();
        if !self.is_account_changed_elsewhere() {
            self.settings.account_id = String::new();
            self.forget_web_address();
        }
        self.connect = self.connect.after_logout();
        self.clear_banner();
        self.save_settings_or_warn();
        self.client = None;
        self.forget_account();
        // A failed removal stays in the token notice; the banner keeps a save error.
        self.token_notice = cleared.err().map(|e| super::report(&e));
        self.setup.step = setup::first_step(false, false);
        self.page = Page::Settings;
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
            self.notices.note_refusal(&e, Changer::App);
            self.notices.add(
                Topic::ProjectCache,
                format!("The saved project list could not be removed: {e}"),
            );
        }
        easy_harvest_store::leftovers::remove_company_users(&self.settings.data_dir);
        let problems = self.forget_loaded();
        self.notices.add_problems(problems);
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

    /// [`Self::forget_loaded`] when the settings of another data folder name another account.
    pub(super) fn forget_loaded_with_folder(&mut self) {
        // Every store of the new folder is read after this, with its problems.
        self.forget_loaded();
        self.account_requests.since_folder_change = self.account_requests.account;
    }

    /// The part of [`Self::forget_account`] in memory; returns the problems of the budgets,
    /// which are read again.
    ///
    /// The numbers of the requests only go up: an answer for the old account that is still on its
    /// way must not match the first request of the next one.
    pub(super) fn forget_loaded(&mut self) -> Vec<LoadProblem> {
        self.account_requests.reads.stop_all();
        self.forget_past_years();
        self.account_requests.is_refresh_awaited = false;
        self.account_requests.day_asked_at = None;
        self.account_requests.account += 1;
        self.forget_unsubmitted_weeks();
        self.harvest_user_id = None;
        self.day_loaded = None;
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
            let known = std::mem::take(&mut self.project_tracking);
            known.read_again(&self.settings.data_dir, cur_year)
        };
        self.project_tracking = project_tracking;
        *self.bookings = self.bookings.for_next_account();
        self.template_form = TemplateFormState::default();
        self.empty_overtime();
        self.adjustment_forms.clear();
        self.entry_form = None;
        self.booking.forget_changes();
        self.pensum.close_lists();
        self.pensum.follow_ups.clear();
        self.pensum.booked_parts.clear();
        self.team = TeamPageState::new();
        self.forget_preview();
        problems
    }
}
