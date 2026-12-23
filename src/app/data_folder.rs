//! Changing the data folder, in the setup wizard and in the settings. A folder that already
//! holds data is taken over as it is; an empty one gets a copy. Nothing is overwritten in either,
//! the old folder keeps its files, and the pointer in `bootstrap.json` is written last.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::settings_save::SettingsWrites;
use super::{EasyHarvest, HarvestClient, Message, SettingsMsg, Task};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::bootstrap::{BootstrapConfig, default_data_dir};
use easy_harvest_store::io::{check_writable, create_dir};
use easy_harvest_store::settings::SettingsFile;
use easy_harvest_store::{StoreError, migrate, settings as settings_file, token};

#[cfg(test)]
mod tests;

/// What a folder change did.
enum Change {
    /// It is the folder already in use.
    Same,
    /// The folder held no data and got a copy.
    Copied,
    /// The folder held data, which is used now; its settings file, if it had one.
    Adopted(Option<Box<Settings>>),
}

/// Why the folder cannot be used; nothing was changed. `Display` is what the banner shows.
#[derive(Debug, thiserror::Error)]
enum FolderError {
    #[error("Choose a data folder first.")]
    Empty,
    #[error("Enter the full path of the data folder, for example {}", default_data_dir().display())]
    Relative,
    #[error(
        "The folder could not be checked for existing data: {0}. The data folder was not changed."
    )]
    Unchecked(StoreError),
    #[error(
        "The folder already holds Easy Harvest data, but its settings file could not be read: {0}. The data folder was not changed."
    )]
    Unreadable(StoreError),
    #[error(
        "The folder already holds Easy Harvest data, but its settings file is damaged. Repair or remove {} and try again. The data folder was not changed.", .0.display()
    )]
    Damaged(PathBuf),
    #[error("You may not write to this folder. Choose another one.")]
    NotWritable,
    #[error("Your data could not be copied, so the data folder was not changed \u{2014} {0}")]
    NotCopied(String),
    #[error("The choice could not be saved, so the data folder was not changed: {0}")]
    NotSaved(StoreError),
}

/// Makes `text` the data folder in place of the one of `current`; the pointer goes to the file
/// `pointer`.
fn change_folder(text: &str, current: &Settings, pointer: &Path) -> Result<Change, FolderError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(FolderError::Empty);
    }
    let new = PathBuf::from(text);
    if !new.is_absolute() {
        return Err(FolderError::Relative);
    }
    let save_pointer = || {
        let bootstrap = BootstrapConfig {
            data_dir: new.clone(),
        };
        bootstrap.save(pointer).map_err(FolderError::NotSaved)
    };
    if migrate::is_same_folder(&new, &current.data_dir) {
        create_dir(&new).map_err(FolderError::NotSaved)?;
        save_pointer()?;
        return Ok(Change::Same);
    }
    if migrate::holds_data(&new).map_err(FolderError::Unchecked)? {
        let (settings, file) = settings_file::load_checked(&new);
        let settings = match file {
            SettingsFile::Found => Some(Box::new(settings)),
            SettingsFile::Missing => None,
            SettingsFile::Corrupt(corrupt) => return Err(FolderError::Damaged(corrupt.file)),
            SettingsFile::Unreadable(e) => return Err(FolderError::Unreadable(e)),
        };
        save_pointer()?;
        return Ok(Change::Adopted(settings));
    }
    let copied = migrate::copy_data_files(&current.data_dir, &new)
        .map_err(|errors| copy_problem(&new, &errors))?;
    // At the first start there is nothing to copy, so no copy fails.
    let writable = check_writable(&new).map_err(|e| copy_problem(&new, &[e]));
    if let Err(e) = writable.and_then(|()| save_pointer()) {
        copied.undo();
        return Err(e);
    }
    Ok(Change::Copied)
}

/// Why nothing was copied into `new_dir`.
fn copy_problem(new_dir: &Path, errors: &[StoreError]) -> FolderError {
    let is_denied = |e: &StoreError| {
        matches!(e, StoreError::Write { path, source }
            if path.starts_with(new_dir) && source.kind() == ErrorKind::PermissionDenied)
    };
    if errors.iter().any(is_denied) {
        return FolderError::NotWritable;
    }
    let lines: Vec<String> = errors.iter().map(|e| copy_error_text(new_dir, e)).collect();
    FolderError::NotCopied(lines.join("; "))
}

/// One copy error as banner text: the cause's text after the name of the file (its path below
/// `new_dir`, joined with `/`) or of the failed folder step.
fn copy_error_text(new_dir: &Path, e: &StoreError) -> String {
    let text = super::report(e);
    match e {
        StoreError::Write { path, .. } if path == new_dir => {
            format!("create destination directory: {text}")
        }
        StoreError::Write { path, .. } if *path == new_dir.join("work_days") => {
            format!("work_days/ (mkdir): {text}")
        }
        StoreError::Copy { to: path, .. }
        | StoreError::Write { path, .. }
        | StoreError::NotCopied { path } => {
            let rel = path.strip_prefix(new_dir).unwrap_or(path);
            let name: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            format!("{}: {text}", name.join("/"))
        }
        // The old folder could not be listed.
        _ => text,
    }
}

/// The folder of the data inside one that holds other files.
const FOLDER_NAME: &str = "EasyHarvest";

/// The folder to use when the user chose `picked` in the dialog: a folder of its own inside one
/// that holds other files.
fn picked_folder(picked: &Path) -> PathBuf {
    let has_files = std::fs::read_dir(picked).is_ok_and(|mut files| files.next().is_some());
    // A folder that cannot be read stays: using it says why.
    if has_files && matches!(migrate::holds_data(picked), Ok(false)) {
        picked.join(FOLDER_NAME)
    } else {
        picked.to_path_buf()
    }
}

/// [`picked_folder`], but the folder in use stays as it is.
async fn suggested_folder(picked: PathBuf, current: PathBuf) -> PathBuf {
    let chosen = picked.clone();
    let suggested = tokio::task::spawn_blocking(move || {
        if migrate::is_same_folder(&chosen, &current) {
            chosen
        } else {
            picked_folder(&chosen)
        }
    });
    suggested.await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "the chosen folder was not looked at");
        picked
    })
}

impl EasyHarvest {
    /// Lets the user choose a folder; the answer goes into the field.
    pub(super) fn pick_data_folder(&self) -> Task<Message> {
        let current = self.settings.data_dir.clone();
        let picked = async move {
            let dialog = rfd::AsyncFileDialog::new().set_title("Choose data folder");
            let picked = dialog.pick_folder().await?.path().to_path_buf();
            Some(suggested_folder(picked, current).await)
        };
        Task::perform(picked, |folder| {
            Message::Settings(SettingsMsg::DataDirPicked(folder))
        })
    }

    pub(super) fn on_settings_data_dir_picked(&mut self, picked: Option<PathBuf>) -> Task<Message> {
        if let Some(path) = picked {
            self.settings_form.data_dir_input = path.display().to_string();
            self.settings_form.saved.data_dir = false;
            self.settings_form.data_dir_note = None;
        }
        Task::none()
    }

    /// Uses the typed data folder and advances to the credentials step; on a failure the
    /// wizard stays on this step and the banner says why.
    pub(super) fn on_settings_wizard_next(&mut self) -> Task<Message> {
        let Some(task) = self.change_data_folder(&BootstrapConfig::config_path()) else {
            return Task::none();
        };
        self.wizard_step = 1;
        task
    }

    /// Uses the typed data folder; "Applied!" shows only when all of it worked.
    pub(super) fn on_settings_save_data_dir(&mut self) -> Task<Message> {
        self.change_data_folder(&BootstrapConfig::config_path())
            .unwrap_or_else(Task::none)
    }

    /// Changes to the typed folder and writes its path to the file `pointer`; `None` when nothing
    /// was changed, and the banner says why.
    ///
    /// While `settings.json` could not be read nothing is written: the app runs on defaults,
    /// and the unread file would be left behind.
    pub(super) fn change_data_folder(&mut self, pointer: &Path) -> Option<Task<Message>> {
        self.settings_form.saved.data_dir = false;
        self.settings_form.data_dir_note = None;
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return None;
        }
        let input = self.settings_form.data_dir_input.clone();
        let change = match change_folder(&input, &self.settings, pointer) {
            Ok(change) => change,
            Err(e) => {
                tracing::warn!(error = %e, "the data folder was not changed");
                self.error_banner = Some(e.to_string());
                return None;
            }
        };
        // An earlier failure is over; what follows adds its own lines.
        self.error_banner = None;
        let new = PathBuf::from(input.trim());
        let old = std::mem::replace(&mut self.settings.data_dir, new.clone());
        // The token lives in the OS credential store, which does not depend on the folder.
        let is_kept = matches!(change, Change::Adopted(None));
        let is_copy = matches!(change, Change::Copied);
        let needs_save = match change {
            Change::Same => {
                self.settings_form.saved.data_dir = true;
                return Some(Task::none());
            }
            // Also writes a change to the old folder that could not be saved before.
            Change::Copied => true,
            Change::Adopted(found) => {
                self.settings_form.data_dir_note = Some(format!(
                    "This folder already held Easy Harvest data, which is used now. The files in {} were not changed.",
                    old.display()
                ));
                if let Some(settings) = found {
                    self.use_settings(*settings)
                } else {
                    self.settings_seen = settings_file::seen(&Settings::new(new.clone()));
                    true
                }
            }
        };
        self.impersonating = None;
        // Everything is read before anything is saved: a save writes what the app holds, and until
        // here that is the data of the old folder.
        self.reload_stores_from(&new);
        easy_harvest_store::leftovers::remove_company_users(&new);
        if is_kept {
            self.reload_history_for_kept_settings();
        } else if is_copy {
            // The settings in memory may be older than the copied file, which the save below reads.
            self.load_history_uncompared();
        } else {
            self.reload_history();
        }
        self.settings_form.saved.data_dir = !needs_save || self.save_settings_or_warn();
        self.recompute_expected_hours();
        self.recompute_vacation_summary();
        Some(self.reload_after_folder_change())
    }

    /// Uses the settings found in the new folder. Returns whether they have to be saved, because
    /// the account goes along.
    fn use_settings(&mut self, mut found: Settings) -> bool {
        self.settings_seen = settings_file::seen(&found);
        self.pensum.set_settings_known(true);
        found.autostart = self.settings.autostart;
        let account = std::mem::replace(&mut self.settings, found).account_id;
        self.settings_form.web_address_input = self
            .settings
            .harvest_web_address
            .clone()
            .unwrap_or_default();
        self.settings_form.web_address_error = None;
        self.settings_form
            .account_input
            .clone_from(&self.settings.account_id);
        if self.settings.account_id.is_empty() {
            self.settings.account_id = account;
            return !self.settings.account_id.is_empty();
        }
        if self.settings.account_id != account && self.client.is_some() {
            self.reconnect();
        }
        false
    }

    /// Builds the client for the account of the settings with the stored token.
    fn reconnect(&mut self) {
        let loaded = token::load(&*self.credentials, &self.settings.data_dir);
        self.keep_token_notices(&loaded);
        self.harvest_user_id = None;
        self.harvest_user_is_admin = false;
        self.client = loaded
            .token
            .and_then(|t| HarvestClient::new(&t, &self.settings.account_id).ok());
    }

    /// Discards the answers still on their way, loads the entries again and calculates the
    /// carryovers of the new folder.
    fn reload_after_folder_change(&mut self) -> Task<Message> {
        self.entries_gen += 1;
        self.assignments_gen += 1;
        self.vacation_gen += 1;
        self.billable_gen += 1;
        self.stats_gen += 1;
        self.project_tracking_gen += 1;
        self.managed_budgets_gen += 1;
        self.carryover_jobs.stop_all();
        if self.client.is_none() {
            return Task::none();
        }
        self.loading = true;
        if self.harvest_user_id.is_none() {
            return self.load_profile();
        }
        Task::batch([
            self.load_entries_task(),
            self.load_assignments_task(),
            self.start_carryover_jobs(),
        ])
    }
}
