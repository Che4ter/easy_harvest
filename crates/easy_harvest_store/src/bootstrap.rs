use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::io::LoadProblem;

/// The folder of the data inside one that is used otherwise.
pub const FOLDER_NAME: &str = "EasyHarvest";

/// The OneDrive folder of the company; `None` when nobody is logged in there with a work account,
/// when the folder is gone, and on every system but Windows.
#[must_use]
pub fn company_folder() -> Option<PathBuf> {
    // Set by the OneDrive program itself.
    existing_folder(std::env::var_os("OneDriveCommercial").map(PathBuf::from))
}

/// The variable stays when somebody has removed OneDrive or its folder.
fn existing_folder(company: Option<PathBuf>) -> Option<PathBuf> {
    company.filter(|company| company.is_dir())
}

/// The data folder to suggest to somebody who has not chosen one: in the OneDrive of the company,
/// unless the default one holds data.
#[must_use]
pub fn suggested_data_dir() -> PathBuf {
    let default = default_data_dir();
    // One that cannot be read may hold some.
    let holds_data = super::migrate::holds_data(&default).unwrap_or(true);
    suggestion(company_folder().as_deref(), default, holds_data)
}

fn suggestion(company: Option<&Path>, default: PathBuf, default_holds_data: bool) -> PathBuf {
    match company {
        Some(company) if !default_holds_data => company.join(FOLDER_NAME),
        _ => default,
    }
}

/// Returns the default data directory.
///
/// On Windows we try the OneDrive folder first so that files are
/// automatically synced without any extra setup.  On every other
/// platform we fall back to the OS data directory.
pub fn default_data_dir() -> PathBuf {
    if cfg!(target_os = "windows")
        && let Some(home) = dirs::home_dir()
    {
        let onedrive = home.join("OneDrive").join(FOLDER_NAME);
        if onedrive.parent().is_some_and(std::path::Path::exists) {
            return onedrive;
        }
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("easy_harvest")
}

/// Tiny config stored in the OS *config* dir (not the data dir) so that
/// the data dir itself can be changed without losing the pointer to it.
///
/// Location:
///  - Linux   `~/.config/easy_harvest/bootstrap.json`
///  - Windows `%APPDATA%\easy_harvest\bootstrap.json`
///  - macOS   `~/Library/Application Support/easy_harvest/bootstrap.json`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapConfig {
    pub data_dir: PathBuf,
}

impl BootstrapConfig {
    pub fn config_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("easy_harvest")
            .join("bootstrap.json")
    }

    /// Load from disk.  Falls back to `default_data_dir()` if the file
    /// does not exist or cannot be parsed.
    ///
    /// The second value says why an existing file could not be used.
    pub fn load() -> (Self, Option<LoadProblem>) {
        let path = Self::config_path();
        // A folder of its own, which has no number.
        let folder = path.parent().unwrap_or(&path);
        let (loaded, problem) = match super::io::load_json_checked::<Self>(folder, &path) {
            Ok(loaded) => {
                let (loaded, corrupt) = loaded.into_parts();
                (loaded, corrupt.map(LoadProblem::Corrupt))
            }
            Err(e) => (None, Some(LoadProblem::Unreadable(e))),
        };
        let config = loaded.unwrap_or_else(|| Self {
            data_dir: default_data_dir(),
        });
        (config, problem)
    }

    /// Persist the bootstrap configuration to the file `path` ([`Self::config_path`]).
    ///
    /// # Errors
    ///
    /// - Returns [`super::StoreError::Write`] from creating the directory or the atomic write of the file, or [`super::StoreError::Serialize`] when the value cannot be turned into JSON.
    pub fn save(&self, path: &Path) -> Result<(), super::StoreError> {
        if let Some(parent) = path.parent() {
            super::io::create_dir(parent)?;
        }
        let json = super::io::to_json(path, self)?;
        super::io::atomic_write(path, &json)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The variable stays when OneDrive or its folder is removed.
    #[test]
    fn a_onedrive_that_is_gone_is_none() {
        let root = tempfile::tempdir().unwrap();
        let company = root.path().join("OneDrive - Aperture Science");
        assert_eq!(existing_folder(Some(company.clone())), None);
        std::fs::create_dir(&company).unwrap();
        assert_eq!(existing_folder(Some(company.clone())), Some(company));
        assert_eq!(existing_folder(None), None);
    }

    #[test]
    fn the_onedrive_of_the_company_is_suggested_unless_there_is_data_already() {
        let root = tempfile::tempdir().unwrap();
        let company = root.path().join("OneDrive - Aperture Science");
        let default = root.path().join("default");
        let suggest = |company: Option<&Path>, holds_data| {
            let company = existing_folder(company.map(Path::to_path_buf));
            let found = suggestion(company.as_deref(), default.clone(), holds_data);
            found.strip_prefix(root.path()).unwrap().to_path_buf()
        };
        assert_eq!(suggest(None, false), Path::new("default"));
        assert_eq!(suggest(Some(&company), false), Path::new("default"));
        std::fs::create_dir(&company).unwrap();
        assert_eq!(
            suggest(Some(&company), false),
            Path::new("OneDrive - Aperture Science/EasyHarvest")
        );
        assert_eq!(suggest(Some(&company), true), Path::new("default"));
    }
}
