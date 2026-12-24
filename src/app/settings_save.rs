//! The one way the app saves `settings.json`: only what this session changed, and
//! never while the file could not be read at startup.

use super::startup::append_banner_once;
use super::{EasyHarvest, append_banner, append_problem_banner};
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
    /// Save the settings to `settings.json`, unless the file could not be
    /// read at startup: then nothing is written and [`SETTINGS_UNREADABLE`]
    /// is added to the error banner (once). Before the setup is finished nothing is written either.
    pub(super) fn save_settings(&mut self) -> Result<(), SettingsSaveError> {
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return Err(SettingsSaveError::Blocked);
        }
        if self.is_setup_open() {
            // Kept in memory: the last button of the setup saves it.
            return Ok(());
        }
        let profile = profile_of(&self.settings);
        let corrupt = easy_harvest_store::settings::save_changes(
            &mut self.settings,
            &mut self.settings_seen,
        )?;
        append_problem_banner(&mut self.error_banner, corrupt.map(LoadProblem::Corrupt));
        self.reread_history_if_changed_outside();
        self.follow_other_profile(profile);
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
        let profile = profile_of(&self.settings);
        let read =
            easy_harvest_store::settings::take_over(&mut self.settings, &mut self.settings_seen);
        if let Err(e) = &read {
            tracing::warn!(error = %e, "could not read the settings again");
        }
        self.follow_other_profile(profile);
        read.is_ok()
    }

    /// Shows and uses the profile in the settings when another computer changed it from `before`.
    fn follow_other_profile(&mut self, before: Profile) {
        if profile_of(&self.settings) != before {
            self.fill_profile_form();
            self.recompute_expected_hours();
            self.recompute_vacation_summary();
        }
    }

    /// Add [`SETTINGS_UNREADABLE`] to the error banner unless it shows already.
    pub(super) fn warn_settings_blocked(&mut self) {
        append_banner_once(&mut self.error_banner, SETTINGS_UNREADABLE);
    }

    /// [`Self::save_settings`]; a write error is added to the error banner.
    /// Returns whether the settings were saved.
    pub(super) fn save_settings_or_warn(&mut self) -> bool {
        let result = self.save_settings();
        if let Err(SettingsSaveError::Store(e)) = &result {
            append_banner(
                &mut self.error_banner,
                format!("Failed to save settings: {e}"),
            );
        }
        result.is_ok()
    }
}
