//! The one way the app changes and saves `settings.json`: only what this session changed, and never
//! while the file could not be read at startup.

use super::pensum::Changer;
use super::{EasyHarvest, Topic};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::time::Date;
use easy_harvest_store::StoreError;
use easy_harvest_store::io::LoadProblem;
use easy_harvest_store::settings::SettingsFile;

#[cfg(test)]
mod tests;

/// The banner a settings save shows while `settings.json` could not be read
/// at startup.
pub(super) const SETTINGS_UNREADABLE: &str = "Settings file could not be read: changes are not saved. Restart the app once the file is available.";

/// Whether a settings save may write `settings.json` this session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsWrites {
    /// The file was read, missing (first run) or corrupt (backed up).
    Allowed,
    /// The file could not be read at startup: the app runs on defaults and
    /// never writes the file for the rest of the session.
    Blocked,
}

impl SettingsWrites {
    /// The write permission that follows from how startup found the file.
    pub(super) fn after(file: &SettingsFile) -> Self {
        match file {
            SettingsFile::Unreadable(_) => Self::Blocked,
            SettingsFile::Found | SettingsFile::Missing | SettingsFile::Corrupt(_) => Self::Allowed,
        }
    }
}

/// Why a settings save wrote nothing.
#[derive(Debug, thiserror::Error)]
pub(super) enum SettingsSaveError {
    /// `settings.json` could not be read at startup; the banner says so.
    #[error("{SETTINGS_UNREADABLE}")]
    Blocked,
    /// The write failed.
    #[error(transparent)]
    Store(#[from] StoreError),
}

/// The values the profile form shows and the balances are computed from.
type Profile = (u64, u64, u32, Option<Date>);

fn profile_of(settings: &Settings) -> Profile {
    (
        settings.total_weekly_hours.to_bits(),
        settings.work_percentage.to_bits(),
        settings.total_holiday_days_per_year,
        settings.first_work_day,
    )
}

impl EasyHarvest {
    /// [`Self::change_store`] for the settings: the `change`, whose it is, is made on a copy, which is saved and only
    /// then takes the place of the ones in memory.
    ///
    /// # Errors
    ///
    /// The settings stay as they were, in memory too:
    ///
    /// - [`SettingsSaveError::Blocked`] while the file could not be read at startup: nothing is
    ///   written, and [`SETTINGS_UNREADABLE`] is added to the error banner (once).
    /// - [`SettingsSaveError::Store`] when the save failed.
    pub(super) fn change_settings(
        &mut self,
        whose: Changer,
        change: impl FnOnce(&mut Settings),
    ) -> Result<(), SettingsSaveError> {
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return Err(SettingsSaveError::Blocked);
        }
        let mut next = self.settings.clone();
        change(&mut next);
        if self.is_setup_open() {
            // Kept in memory: the last button of the setup saves it.
            self.settings = next;
            return Ok(());
        }
        let (profile, was_lead) = (profile_of(&next), next.team_lead_mode);
        let address = next.harvest_web_address.clone();
        let mut seen = self.settings_seen.clone();
        let was_typed = self.typed_fields();
        let corrupt = easy_harvest_store::settings::save_changes(&mut next, &mut seen)
            .inspect_err(|e| self.notices.note_refusal(e, whose))?;
        self.settings = next;
        self.settings_seen = seen;
        self.notices.remove(Topic::SettingsSave);
        self.notices.add_problems(corrupt.map(LoadProblem::Corrupt));
        self.reread_history_if_changed_outside();
        self.follow_web_address(address.as_deref());
        self.follow_other_settings(profile, was_lead, was_typed);
        Ok(())
    }

    /// Takes over what other computers wrote into `settings.json`, without writing it. A file that
    /// is missing or cannot be used changes nothing: the next save reports it. Returns whether it
    /// could be read.
    pub(super) fn take_over_settings(&mut self) -> bool {
        // The setup looks into the folder itself, and arrived settings end it another way.
        if self.settings_writes == SettingsWrites::Blocked || self.is_setup_open() {
            return false;
        }
        let (profile, was_lead) = (profile_of(&self.settings), self.settings.team_lead_mode);
        let address = self.settings.harvest_web_address.clone();
        let was_typed = self.typed_fields();
        let read =
            easy_harvest_store::settings::take_over(&mut self.settings, &mut self.settings_seen);
        if let Err(e) = &read {
            tracing::warn!(error = %e, "could not read the settings again");
        }
        self.follow_web_address(address.as_deref());
        self.follow_other_settings(profile, was_lead, was_typed);
        read.is_ok()
    }

    /// Shows and uses what another computer changed in the settings: the profile, which was
    /// `before`, and team lead mode, which counts other people on the Projects page. A field of the
    /// profile that `was_typed` stays.
    fn follow_other_settings(&mut self, before: Profile, was_lead: bool, was_typed: [bool; 3]) {
        if self.settings.team_lead_mode != was_lead {
            self.drop_entries_of_old_team();
        }
        if profile_of(&self.settings) != before {
            self.follow_profile(was_typed);
            self.recompute_expected_hours();
            self.drop_outdated_follow_ups();
        }
    }

    /// Add [`SETTINGS_UNREADABLE`] to the error banner unless it shows already.
    pub(super) fn warn_settings_blocked(&mut self) {
        self.notices
            .add(Topic::SettingsUnreadable, SETTINGS_UNREADABLE);
    }

    /// Saves what the app changed in the settings in memory; that stays there also after an error.
    ///
    /// # Errors
    ///
    /// As [`Self::change_settings`].
    pub(super) fn save_settings(&mut self) -> Result<(), SettingsSaveError> {
        self.change_settings(Changer::App, |_| {})
    }

    /// Saves what the user changed in the settings in memory, as [`Self::change_settings_or_warn`].
    pub(super) fn save_settings_or_warn(&mut self) -> bool {
        self.change_settings_or_warn(|_| {})
    }

    /// [`Self::change_settings`] by the user; a write error is added to the error banner. Returns whether the
    /// settings were saved.
    pub(super) fn change_settings_or_warn(&mut self, change: impl FnOnce(&mut Settings)) -> bool {
        let result = self.change_settings(Changer::User, change);
        if let Err(e) = &result {
            self.warn_settings_not_saved(e);
        }
        result.is_ok()
    }

    /// Adds a write error to the error banner, which says already that the file is `Blocked`.
    pub(super) fn warn_settings_not_saved(&mut self, error: &SettingsSaveError) {
        if let SettingsSaveError::Store(e) = error {
            let text = format!("Failed to save settings: {e}");
            self.notices.tell(Topic::SettingsSave, text);
        }
    }
}
