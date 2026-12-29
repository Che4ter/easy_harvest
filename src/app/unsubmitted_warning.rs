use std::time::{Duration, Instant};

use super::account::{AccountRequest, Wait};
use super::settings_save::SettingsSaveError;
use super::{EasyHarvest, Message, Task};
use easy_harvest_core::unsubmitted::{
    UnsubmittedWeek, harvest_site, normalize_web_address, submission_cutoff, unsubmitted_weeks,
    week_url,
};

/// Minimum gap between non-forced checks (window re-opened from the tray).
/// Widget id of the Settings web-address field, focused by the banner button.
pub(crate) const WEB_ADDRESS_INPUT_ID: &str = "web_address_input";

pub(super) const CHECK_INTERVAL: Duration = Duration::from_mins(5);

#[derive(Debug, Clone)]
pub(crate) enum UnsubmittedMsg {
    /// Run the check unless throttled; `force` bypasses the throttle.
    Check {
        force: bool,
    },
    Loaded(Result<Vec<UnsubmittedWeek>, String>),
    /// `base_uri` from `GET /v2/company`.
    CompanyLoaded(Result<String, String>),
    OpenInHarvest,
    /// Hide the banner until the app restarts.
    Dismiss,
}

impl EasyHarvest {
    /// Forgets the weeks of the signed-in user.
    pub(super) fn forget_unsubmitted_weeks(&mut self) {
        self.unsubmitted_weeks.clear();
        self.unsubmitted_checked_at = None;
        self.unsubmitted_dismissed = false;
    }

    /// Forgets the web address, so a different company gets its own link. Caller persists settings.
    pub(super) fn forget_web_address(&mut self) {
        self.settings.harvest_web_address = None;
        self.settings_form.web_address_input.clear();
        self.settings_form.web_address_error = None;
    }

    pub(crate) fn show_unsubmitted_banner(&self) -> bool {
        !self.unsubmitted_dismissed && !self.unsubmitted_weeks.is_empty()
    }

    pub(super) fn should_check_unsubmitted(&self, force: bool, now: Instant) -> bool {
        force
            || self
                .unsubmitted_checked_at
                .is_none_or(|at| now.duration_since(at) >= CHECK_INTERVAL)
    }

    pub(super) fn update_unsubmitted(&mut self, msg: UnsubmittedMsg) -> Task<Message> {
        match msg {
            UnsubmittedMsg::Check { force } => {
                let now = Instant::now();
                if !self.should_check_unsubmitted(force, now) {
                    return Task::none();
                }
                // Always the signed-in user — impersonation does not apply.
                let (Some(client), Some(user_id)) = (self.client.clone(), self.harvest_user_id)
                else {
                    return Task::none();
                };
                self.unsubmitted_checked_at = Some(now);
                let today = self.now.date();
                let to = submission_cutoff(today).iso();
                self.for_account(
                    AccountRequest::Unsubmitted,
                    Wait::Quiet,
                    async move {
                        client
                            .list_unsubmitted_time_entries(user_id, &to)
                            .await
                            .map(|entries| unsubmitted_weeks(&entries, today))
                            .map_err(|e| super::report(&e))
                    },
                    |r| Message::Unsubmitted(UnsubmittedMsg::Loaded(r)),
                )
            }
            UnsubmittedMsg::Loaded(Ok(weeks)) => {
                self.unsubmitted_weeks = weeks;
                Task::none()
            }
            UnsubmittedMsg::Loaded(Err(e)) => {
                tracing::warn!(error = %e, "unsubmitted-weeks check failed");
                Task::none()
            }
            UnsubmittedMsg::CompanyLoaded(Ok(base_uri)) => {
                if self.settings.harvest_web_address.is_none()
                    && let Some(addr) = normalize_web_address(&base_uri)
                {
                    self.settings.harvest_web_address = Some(addr);
                    // The user may be typing one.
                    self.follow_web_address(None);
                    if let Err(SettingsSaveError::Store(e)) = self.save_settings() {
                        tracing::warn!(error = %e, "could not save the Harvest web address");
                    }
                }
                Task::none()
            }
            UnsubmittedMsg::CompanyLoaded(Err(e)) => {
                tracing::warn!(error = %e, "company lookup failed");
                Task::none()
            }
            UnsubmittedMsg::OpenInHarvest => {
                let (Some(base), Some(oldest)) = (
                    self.settings
                        .harvest_web_address
                        .as_deref()
                        .and_then(harvest_site),
                    self.unsubmitted_weeks.first(),
                ) else {
                    // No usable address (non-admins can't look it up): ask for it.
                    return self.open_settings_at(WEB_ADDRESS_INPUT_ID);
                };
                if let Err(e) = open::that_detached(week_url(&base, oldest.monday)) {
                    tracing::warn!(error = %e, "could not open Harvest in the browser");
                }
                Task::none()
            }
            UnsubmittedMsg::Dismiss => {
                self.unsubmitted_dismissed = true;
                Task::none()
            }
        }
    }

    /// Admins without a configured web address: look it up once.
    pub(super) fn load_company(&mut self) -> Task<Message> {
        if !self.harvest_user_is_admin || self.settings.harvest_web_address.is_some() {
            return Task::none();
        }
        let Some(client) = self.client.clone() else {
            return Task::none();
        };
        self.for_account(
            AccountRequest::Company,
            Wait::Quiet,
            async move {
                client
                    .get_company()
                    .await
                    .map(|c| c.base_uri)
                    .map_err(|e| super::report(&e))
            },
            |r| Message::Unsubmitted(UnsubmittedMsg::CompanyLoaded(r)),
        )
    }
}
