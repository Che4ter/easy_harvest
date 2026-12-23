//! The release check: when it runs, on which channel, and what its result does to the offer.

use std::hash::BuildHasher as _;

use super::tasks::{APP_VERSION, REPOSITORY};
use super::{EasyHarvest, Message, Task, UpdateAssets, full_text};
use easy_harvest_core::state::settings::{Settings, UpdateChannel};
use easy_harvest_core::time::Timestamp;
use easy_harvest_update::installer::UpdateError;
use easy_harvest_update::release::{Channel, newer_release, release_url};

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub enum UpdateState {
    /// No known-newer version (either not checked yet, or check found none).
    Idle,
    /// A newer version is available. `assets` is `None` on platforms without
    /// a self-update binary (macOS) — banner shows the manual link only.
    Available {
        tag: String,
        assets: Option<UpdateAssets>,
    },
    Downloading {
        assets: UpdateAssets,
    },
    Installing {
        assets: UpdateAssets,
    },
    /// Download, verification, or install failed before the binary was
    /// replaced. The "Update now" button stays live to retry.
    Failed {
        reason: String,
        assets: UpdateAssets,
    },
    /// The binary was replaced successfully, but relaunching the new
    /// process failed. No retry — the download is already done and the
    /// binary is already updated; the user just needs to start it by hand.
    InstalledNeedsManualRestart(String),
}

/// How a release check ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheck {
    /// GitHub has no newer version.
    NoNewer,
    /// A newer version; `assets` as in [`UpdateState::Available`].
    Newer {
        tag: String,
        assets: Option<UpdateAssets>,
    },
    /// Nothing is known. The reason is in the log.
    Failed,
}

/// While the app runs it looks for a new version once a day.
const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

/// The most that is added to a day. GitHub counts requests per address, and a company has one for
/// all computers, which are often started at the same time.
const MAX_SPREAD_SECS: u64 = 60 * 60;

/// When the last release check started and on which channel.
#[derive(Debug)]
pub struct UpdateSchedule {
    channel: Channel,
    checked_at: Timestamp,
    /// Added to the interval; differs between computers.
    spread_secs: i64,
}

impl UpdateSchedule {
    pub(super) fn new(settings: &Settings, now: Timestamp) -> Self {
        Self {
            channel: channel_of(settings),
            checked_at: now,
            spread_secs: random_spread(),
        }
    }

    /// Also when the clock was set back behind the last check, which would stop them for as long.
    fn is_due(&self, now: Timestamp) -> bool {
        let passed = now.seconds_since(self.checked_at);
        passed < 0 || passed >= CHECK_INTERVAL_SECS + self.spread_secs
    }
}

/// The standard library's random hash keys, so no other source of random numbers is needed.
fn random_spread() -> i64 {
    let random = std::hash::RandomState::new().hash_one(());
    i64::try_from(random % (MAX_SPREAD_SECS + 1)).unwrap_or(0)
}

fn channel_of(settings: &Settings) -> Channel {
    Channel::from_setting(settings.update_channel == UpdateChannel::Test)
}

/// Looks for a release newer than this app at `url`. A failure is logged here, once per check.
pub(super) async fn check(url: Result<String, UpdateError>, channel: Channel) -> UpdateCheck {
    let result = async { newer_release(&url?, APP_VERSION, channel).await }.await;
    match result {
        Ok(Some((tag, assets))) => UpdateCheck::Newer { tag, assets },
        Ok(None) => UpdateCheck::NoNewer,
        Err(e) => {
            tracing::warn!(error = %full_text(&e), "the update check failed");
            UpdateCheck::Failed
        }
    }
}

impl EasyHarvest {
    /// Whether an update is being downloaded or installed, or waits for a restart: no check may
    /// change that.
    fn is_updating(&self) -> bool {
        matches!(
            self.update_state,
            UpdateState::Downloading { .. }
                | UpdateState::Installing { .. }
                | UpdateState::InstalledNeedsManualRestart(_)
        )
    }

    /// Starts a release check on the channel of the settings.
    pub(super) fn check_for_update(&mut self) -> Task<Message> {
        let channel = channel_of(&self.settings);
        self.update_schedule.channel = channel;
        self.update_schedule.checked_at = self.now_stamp;
        Task::perform(
            check(release_url(REPOSITORY, channel), channel),
            move |result| Message::UpdateCheckResult(channel, result),
        )
    }

    /// The daily check, on the clock tick.
    pub(super) fn check_for_update_when_due(&mut self) -> Task<Message> {
        if self.update_schedule.is_due(self.now_stamp) && !self.is_updating() {
            self.check_for_update()
        } else {
            Task::none()
        }
    }

    pub(super) fn on_test_versions_toggled(&mut self, on: bool) -> Task<Message> {
        self.settings.update_channel = if on {
            UpdateChannel::Test
        } else {
            UpdateChannel::Stable
        };
        self.save_settings_or_warn();
        Task::none()
    }

    /// Follows the channel in the settings, whether the toggle, another computer or another data
    /// folder changed it: an offer of the test channel goes at once, then a check runs. While an
    /// update is under way both wait for its end.
    pub(super) fn follow_update_channel(&mut self) -> Task<Message> {
        let channel = channel_of(&self.settings);
        if channel == self.update_schedule.channel || self.is_updating() {
            return Task::none();
        }
        if channel == Channel::Stable {
            self.update_state = UpdateState::Idle;
        }
        self.check_for_update()
    }

    /// Applies a check result, unless it ran under a channel the settings have left since or an
    /// update is under way. After a failed check an offer stays.
    pub(super) fn on_update_check_result(&mut self, channel: Channel, result: UpdateCheck) {
        if channel != channel_of(&self.settings) || self.is_updating() {
            return;
        }
        self.update_state = match result {
            UpdateCheck::Newer { tag, assets } => UpdateState::Available { tag, assets },
            UpdateCheck::NoNewer => UpdateState::Idle,
            UpdateCheck::Failed => return,
        };
    }
}
