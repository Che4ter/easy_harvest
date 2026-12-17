//! The one way the app saves `settings.json`, and `bootstrap.json` that points
//! at it: never while `settings.json` could not be read at startup.

use std::path::Path;

use super::{EasyHarvest, append_banner};
use easy_harvest_store::StoreError;
use easy_harvest_store::bootstrap::BootstrapConfig;
use easy_harvest_store::settings::SettingsFile;

#[cfg(test)]
mod tests;

/// The banner a settings save shows while `settings.json` could not be read
/// at startup.
pub(super) const SETTINGS_UNREADABLE: &str = "Settings file could not be read: changes are not saved. Restart the app once the file is available.";

/// Whether a settings save may write `settings.json` this session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsWrites {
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

impl EasyHarvest {
    /// Save the settings to `settings.json`, unless the file could not be
    /// read at startup: then nothing is written and [`SETTINGS_UNREADABLE`]
    /// is added to the error banner (once).
    pub(super) fn save_settings(&mut self) -> Result<(), SettingsSaveError> {
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return Err(SettingsSaveError::Blocked);
        }
        Ok(easy_harvest_store::settings::save(&self.settings)?)
    }

    /// Point `bootstrap.json` at `dir`, unless settings writes are blocked
    /// (the app would leave the unread `settings.json` behind): then nothing
    /// is written, [`SETTINGS_UNREADABLE`] is added to the error banner (once)
    /// and `false` is returned. A write error replaces the error banner.
    pub(super) fn save_bootstrap(&mut self, dir: &Path) -> bool {
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return false;
        }
        let bootstrap = BootstrapConfig {
            data_dir: dir.to_path_buf(),
        };
        if let Err(e) = bootstrap.save() {
            self.error_banner = Some(format!("Failed to save bootstrap config: {e}"));
        }
        true
    }

    /// Add [`SETTINGS_UNREADABLE`] to the error banner unless it shows already.
    pub(super) fn warn_settings_blocked(&mut self) {
        if !self
            .error_banner
            .as_deref()
            .is_some_and(|b| b.lines().any(|line| line == SETTINGS_UNREADABLE))
        {
            append_banner(&mut self.error_banner, SETTINGS_UNREADABLE.to_owned());
        }
    }

    /// [`Self::save_settings`]; a write error is added to the error banner.
    pub(super) fn save_settings_or_warn(&mut self) {
        if let Err(SettingsSaveError::Store(e)) = self.save_settings() {
            append_banner(
                &mut self.error_banner,
                format!("Failed to save settings: {e}"),
            );
        }
    }
}
