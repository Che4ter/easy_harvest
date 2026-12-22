//! The release check: which channel it ran under, and what a toggle of the setting does to it.

use super::tasks::{APP_VERSION, REPOSITORY};
use super::{EasyHarvest, Message, Task, UpdateAssets, UpdateState};
use easy_harvest_core::state::settings::UpdateChannel;
use easy_harvest_update::release::{Channel, newer_release, release_url};

/// The release check against `url` on `channel`, as this app's version.
pub(super) async fn newer_release_at(
    url: &str,
    channel: Channel,
) -> Option<(String, Option<UpdateAssets>)> {
    newer_release(url, APP_VERSION, channel).await
}

impl EasyHarvest {
    /// Check GitHub releases for a newer version on `channel`. Resolves to
    /// `Some((tag, assets))` when one is available, or `None` otherwise.
    /// Silently swallows all network/parse errors.
    pub(super) fn check_for_update_task(channel: Channel) -> Task<Message> {
        Task::perform(
            async move {
                let url = release_url(REPOSITORY, channel)?;
                newer_release_at(&url, channel).await
            },
            move |result| Message::UpdateCheckResult(channel, result),
        )
    }

    /// Store and save the setting, then re-check unless an update is being downloaded or installed.
    pub(super) fn on_test_versions_toggled(&mut self, on: bool) -> Task<Message> {
        self.settings.update_channel = if on {
            UpdateChannel::Test
        } else {
            UpdateChannel::Stable
        };
        self.save_settings_or_warn();
        if !on
            && matches!(
                self.update_state,
                UpdateState::Available { .. } | UpdateState::Failed { .. }
            )
        {
            // An offer made under the test channel must not stay installable while the
            // stable re-check runs.
            self.update_state = UpdateState::Idle;
        }
        match self.update_state {
            UpdateState::Idle | UpdateState::Available { .. } | UpdateState::Failed { .. } => {
                Self::check_for_update_task(Channel::from_setting(on))
            }
            _ => Task::none(),
        }
    }

    /// Apply a check result unless it ran under a channel the setting has since left, or an
    /// update is being downloaded or installed, or waits for a restart.
    pub(super) fn on_update_check_result(
        &mut self,
        channel: Channel,
        result: Option<(String, Option<UpdateAssets>)>,
    ) -> Task<Message> {
        if channel != Channel::from_setting(self.settings.update_channel == UpdateChannel::Test) {
            return Task::none();
        }
        if matches!(
            self.update_state,
            UpdateState::Downloading { .. }
                | UpdateState::Installing { .. }
                | UpdateState::InstalledNeedsManualRestart(_)
        ) {
            return Task::none();
        }
        self.update_state = match result {
            Some((tag, assets)) => UpdateState::Available { tag, assets },
            None => UpdateState::Idle,
        };
        Task::none()
    }
}
