//! The release check: when it runs, on which channel, and what its result does to the offer.

use super::tasks::{APP_VERSION, REPOSITORY, download_update, on_blocking_pool};
use super::{EasyHarvest, Message, Task, UpdateAssets, full_text};
use easy_harvest_core::state::settings::{Settings, UpdateChannel};
use easy_harvest_core::time::Timestamp;
use easy_harvest_update::installation::Installation;
use easy_harvest_update::installer::{UpdateError, remove_replaced_version};
use easy_harvest_update::release::{
    Channel, is_stable_version, newer_release, release_page, release_url,
};

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub(crate) enum UpdateState {
    /// No known-newer version (either not checked yet, or check found none).
    Idle,
    /// A newer version is available. `assets` is `None` on platforms without
    /// a self-update binary (macOS) — banner shows the manual link only.
    Available {
        tag: String,
        assets: Option<UpdateAssets>,
    },
    /// A newer version is available, but this copy cannot replace itself: its folder takes no
    /// files, or the program may not be replaced. The banner says so and has the link only.
    AvailableByHand {
        tag: String,
    },
    /// The file `updates-off` lies beside the program: nothing is checked and nothing offered.
    SwitchedOff,
    Downloading {
        tag: String,
        assets: UpdateAssets,
    },
    Installing {
        tag: String,
        assets: UpdateAssets,
    },
    /// Download, verification, or install failed before the binary was
    /// replaced. The "Update now" button stays live to retry.
    Failed {
        reason: String,
        tag: String,
        assets: UpdateAssets,
    },
    /// The binary was replaced successfully, but relaunching the new
    /// process failed. No retry — the download is already done and the
    /// binary is already updated; the user just needs to start it by hand.
    InstalledNeedsManualRestart {
        tag: String,
        reason: String,
    },
}

impl UpdateState {
    /// The page of the version the banner is about. The list of all releases can have a test
    /// version on top, which is not for everybody.
    pub(super) fn release_page(&self) -> String {
        let tag = match self {
            Self::Idle | Self::SwitchedOff => None,
            Self::Available { tag, .. }
            | Self::AvailableByHand { tag }
            | Self::Downloading { tag, .. }
            | Self::Installing { tag, .. }
            | Self::Failed { tag, .. }
            | Self::InstalledNeedsManualRestart { tag, .. } => Some(tag.as_str()),
        };
        release_page(REPOSITORY, tag.unwrap_or_default())
    }

    /// Whether the user can start or fetch a test version now.
    fn offers_test_version(&self) -> bool {
        let (Self::Available { tag, .. }
        | Self::AvailableByHand { tag }
        | Self::Failed { tag, .. }) = self
        else {
            return false;
        };
        !is_stable_version(tag)
    }
}

/// How a release check ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UpdateCheck {
    /// GitHub has no newer version.
    NoNewer,
    /// A newer version; `assets` as in [`UpdateState::Available`].
    Newer {
        tag: String,
        assets: Option<UpdateAssets>,
    },
    /// A newer version that this copy cannot put in place.
    NewerByHand { tag: String },
    /// Updates are switched off for this copy; GitHub was not asked.
    SwitchedOff,
    /// Nothing is known. The reason is in the log.
    Failed,
}

/// While the app runs it looks for a new version once a day after a check that worked. One that is
/// too old for its folder looks more often, see [`UpdateSchedule::may_page_ask`].
const CHECK_INTERVAL_SECS: i64 = 24 * 60 * 60;

/// After a check that failed: often the network was not up yet when the computer started, and the
/// next day it would be the same.
const RETRY_INTERVAL_SECS: i64 = 60 * 60;

/// The most that is added to an interval. GitHub counts requests per address, and a company has
/// one for all computers, which are often started at the same time.
const MAX_SPREAD_SECS: u64 = 60 * 60;

/// What a release check looks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Wanted {
    channel: Channel,
    /// Whether the app is too old for its folder. The page that says so needs a button.
    is_for_page: bool,
}

/// When the last release check started and what for.
#[derive(Debug)]
pub(crate) struct UpdateSchedule {
    /// `None` if the system does not name the program file. Then nothing is checked: nobody could
    /// say whether updates are switched off or an update can be installed.
    installation: Option<Installation>,
    /// What the last check was for.
    wanted: Wanted,
    checked_at: Timestamp,
    /// When the page of an app that is too old asked last.
    asked_by_page: Option<Timestamp>,
    /// Whether the last check that ended gave no result.
    has_failed: bool,
    /// Added to the interval; differs between computers.
    spread_secs: i64,
    /// Whether no window was drawn yet. Until then the version an update replaced stays.
    is_window_awaited: bool,
}

impl UpdateSchedule {
    /// For the running copy of the app.
    pub(super) fn new(settings: &Settings, now: Timestamp) -> Self {
        Self::of(this_installation(), settings, now)
    }

    /// For the copy that is `installation`.
    pub(super) fn of(
        installation: Option<Installation>,
        settings: &Settings,
        now: Timestamp,
    ) -> Self {
        Self {
            installation,
            wanted: Wanted {
                channel: channel_of(settings),
                is_for_page: false,
            },
            checked_at: now,
            asked_by_page: None,
            has_failed: false,
            spread_secs: random_spread(),
            is_window_awaited: true,
        }
    }

    pub(super) const fn is_window_awaited(&self) -> bool {
        self.is_window_awaited
    }

    fn is_due(&self, now: Timestamp) -> bool {
        if self.wanted.is_for_page {
            return self.may_page_ask(now);
        }
        let interval = if self.has_failed {
            RETRY_INTERVAL_SECS
        } else {
            CHECK_INTERVAL_SECS
        };
        now.is_due(self.checked_at, interval + self.spread_secs)
    }

    /// Whether the page of an app that is too old may ask, which can come and go with the number.
    /// Once an hour, whatever the last answer was: without a new version the app does nothing.
    fn may_page_ask(&self, now: Timestamp) -> bool {
        self.asked_by_page
            .is_none_or(|last| now.is_due(last, RETRY_INTERVAL_SECS))
    }
}

fn random_spread() -> i64 {
    let random = easy_harvest_update::random_number();
    i64::try_from(random % (MAX_SPREAD_SECS + 1)).unwrap_or(0)
}

/// The running app's program file.
fn this_installation() -> Option<Installation> {
    Installation::current()
        .inspect_err(|e| tracing::warn!(error = %e, "the program file could not be found, so nothing looks for updates"))
        .ok()
}

fn channel_of(settings: &Settings) -> Channel {
    Channel::from_setting(settings.update_channel == UpdateChannel::Test)
}

/// Asks `installation` off the runtime.
async fn ask(installation: &Installation, question: fn(&Installation) -> bool) -> bool {
    let installation = installation.clone();
    on_blocking_pool(move || question(&installation))
        .await
        .unwrap_or_else(|e| {
            tracing::warn!(error = %e, "could not look at the program folder");
            false
        })
}

/// Whether updates are switched off for this copy.
pub(super) async fn is_switched_off(installation: &Installation) -> bool {
    ask(installation, Installation::updates_are_off).await
}

/// Looks for a release newer than this app at `url`, unless updates are switched off for this
/// copy. A failure is logged here, once per check.
pub(super) async fn check(
    installation: &Installation,
    url: Result<String, UpdateError>,
    channel: Channel,
) -> UpdateCheck {
    if is_switched_off(installation).await {
        return UpdateCheck::SwitchedOff;
    }
    let result = async { newer_release(&url?, APP_VERSION, channel).await }.await;
    match result {
        Ok(Some((tag, assets))) => {
            if ask(installation, Installation::can_replace_itself).await {
                UpdateCheck::Newer { tag, assets }
            } else {
                UpdateCheck::NewerByHand { tag }
            }
        }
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
                | UpdateState::InstalledNeedsManualRestart { .. }
        )
    }

    /// The window is there, so this version works: the one it replaced is not needed any more.
    pub(super) fn on_window_drawn(&mut self) -> Task<Message> {
        let is_first = std::mem::take(&mut self.update_schedule.is_window_awaited);
        let Some(installation) = self
            .update_schedule
            .installation
            .clone()
            .filter(|_| is_first)
        else {
            return Task::none();
        };
        Task::future(async move {
            let removed = on_blocking_pool(move || remove_replaced_version(&installation)).await;
            if let Err(e) = removed {
                tracing::warn!(error = %e, "could not remove the previous version");
            }
        })
        .discard()
    }

    /// The channel of the settings. An app that is too old for its folder may need a test version,
    /// so it looks for them too, whatever the settings say.
    pub(super) fn channel(&self) -> Channel {
        if self.is_too_old() {
            Channel::Test
        } else {
            channel_of(&self.settings)
        }
    }

    fn wanted_version(&self) -> Wanted {
        Wanted {
            channel: self.channel(),
            is_for_page: self.is_too_old(),
        }
    }

    /// Starts a release check on [`Self::channel`], if the program file is known.
    pub(super) fn check_for_update(&mut self) -> Task<Message> {
        let wanted = self.wanted_version();
        let channel = wanted.channel;
        self.update_schedule.wanted = wanted;
        self.update_schedule.checked_at = self.now_stamp;
        if wanted.is_for_page {
            self.update_schedule.asked_by_page = Some(self.now_stamp);
        }
        let Some(installation) = self.update_schedule.installation.clone() else {
            return Task::none();
        };
        Task::perform(
            async move {
                let url = release_url(REPOSITORY, channel);
                check(&installation, url, channel).await
            },
            move |result| Message::UpdateCheckResult(channel, result),
        )
    }

    /// The next check, on the clock tick.
    pub(super) fn check_for_update_when_due(&mut self) -> Task<Message> {
        if self.update_schedule.is_due(self.now_stamp) && !self.is_updating() {
            self.check_for_update()
        } else {
            Task::none()
        }
    }

    pub(super) fn on_test_versions_toggled(&mut self, on: bool) -> Task<Message> {
        let channel = if on {
            UpdateChannel::Test
        } else {
            UpdateChannel::Stable
        };
        self.change_settings_or_warn(|settings| settings.update_channel = channel);
        Task::none()
    }

    /// Follows [`Self::channel`], whether the toggle, another computer or another data folder
    /// changed it: an offered test version goes at once, then a check runs. One also runs when the
    /// page of an app that is too old comes. While an update is under way all wait for its end.
    pub(super) fn follow_update_channel(&mut self) -> Task<Message> {
        let wanted = self.wanted_version();
        let before = self.update_schedule.wanted;
        if wanted == before || self.is_updating() {
            return Task::none();
        }
        if wanted.channel == before.channel {
            self.update_schedule.wanted = wanted;
            let may_ask = wanted.is_for_page && self.update_schedule.may_page_ask(self.now_stamp);
            return if may_ask {
                self.check_for_update()
            } else {
                Task::none()
            };
        }
        if wanted.channel == Channel::Stable && self.update_state.offers_test_version() {
            self.update_state = UpdateState::Idle;
        }
        self.check_for_update()
    }

    /// Starts downloading the update, unless updates were switched off since the check.
    pub(super) fn on_start_update(&mut self) -> Task<Message> {
        let Some(installation) = self.update_schedule.installation.clone() else {
            return Task::none();
        };
        let (UpdateState::Available {
            tag,
            assets: Some(assets),
        }
        | UpdateState::Failed { tag, assets, .. }) = &self.update_state
        else {
            return Task::none();
        };
        let assets = assets.clone();
        self.update_state = UpdateState::Downloading {
            tag: tag.clone(),
            assets: assets.clone(),
        };
        self.leaving.is_update_left_to_user = false;
        let channel = self.channel();
        Task::future(async move {
            if is_switched_off(&installation).await {
                return Message::UpdateCheckResult(channel, UpdateCheck::SwitchedOff);
            }
            let bytes = download_update(&assets.binary_url, assets.size).await;
            Message::UpdateDownloaded(bytes.map_err(|e| super::report(&e)))
        })
    }

    /// Applies a check result, unless it ran under a channel the settings have left since or an
    /// update is under way. After a failed check an offer stays. Updates that are switched off end
    /// a download too, but not an install: that one is about to replace the program.
    pub(super) fn on_update_check_result(&mut self, channel: Channel, result: UpdateCheck) {
        if channel == self.update_schedule.wanted.channel {
            self.update_schedule.has_failed = result == UpdateCheck::Failed;
        }
        let is_ignored = if result == UpdateCheck::SwitchedOff {
            self.is_updating() && !matches!(self.update_state, UpdateState::Downloading { .. })
        } else {
            self.is_updating() || channel != self.channel()
        };
        if is_ignored {
            return;
        }
        self.update_state = match result {
            UpdateCheck::Newer { tag, assets } => UpdateState::Available { tag, assets },
            UpdateCheck::NewerByHand { tag } => UpdateState::AvailableByHand { tag },
            UpdateCheck::NoNewer => UpdateState::Idle,
            UpdateCheck::SwitchedOff => UpdateState::SwitchedOff,
            // GitHub was asked, so updates are switched on again.
            UpdateCheck::Failed if matches!(self.update_state, UpdateState::SwitchedOff) => {
                UpdateState::Idle
            }
            UpdateCheck::Failed => return,
        };
    }
}
