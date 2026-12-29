//! Changing the data folder, in the settings and on the way back from a log out. A folder that already
//! holds data is taken over as it is, but not without settings: they may still be on their way. An
//! empty one gets a copy, but only of a folder that is there with its files. Nothing is overwritten
//! in either, the old folder keeps its files, and the pointer in `bootstrap.json` is written last.

use crate::app::Topic;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::account::Wait;
use super::off_thread::Kind;
use super::settings_save::SettingsWrites;
use super::setup::FiguresOf;
use super::{
    AccountRequest, DAMAGED, EasyHarvest, Message, SettingsMsg, TOO_OLD, Task, TypedNumber,
};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::bootstrap::{BootstrapConfig, FOLDER_NAME, default_data_dir};
use easy_harvest_store::schema::{self, FolderSchema};
use easy_harvest_store::settings::SettingsFile;
use easy_harvest_store::token::{self, TokenLoad};
use easy_harvest_store::{StoreError, migrate, settings as settings_file};

#[cfg(test)]
mod tests;

/// What a folder change did.
enum Change {
    /// It is the folder already in use.
    Same,
    /// The folder held no data and got a copy.
    Copied,
    /// The folder held data with these settings, which are used now.
    Adopted(Box<Settings>),
}

/// The folder in use from now on.
struct NewFolder {
    dir: PathBuf,
    change: Change,
}

/// The folder in use until now.
struct InUse {
    dir: PathBuf,
    /// The files with facts that the app has read there.
    read: Vec<&'static str>,
}

impl InUse {
    /// Refuses a copy that would lack something. A file that is there and cannot be read stops the
    /// copy by itself.
    fn check_whole(&self) -> Result<(), FolderError> {
        if !self.dir.is_dir() {
            return Err(FolderError::OldAway);
        }
        let is_gone = |name: &&&str| matches!(self.dir.join(name).try_exists(), Ok(false));
        match self.read.iter().find(is_gone) {
            Some(name) => Err(FolderError::OldFileMissing(name)),
            None => Ok(()),
        }
    }
}

/// Whether the settings `found` are those of another account than the one in use. Without one
/// that one goes along.
fn is_other_account(found: &str, in_use: &str) -> bool {
    !found.is_empty() && found != in_use
}

/// Why the folder cannot be used; nothing was changed. `Display` is what the banner shows.
#[derive(Debug, thiserror::Error)]
pub(super) enum FolderError {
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
        "The folder already holds Easy Harvest data, but its settings file is damaged. OneDrive may still be loading it: then wait and try again. Otherwise repair {}, or choose an empty folder.", .0.display()
    )]
    Damaged(PathBuf),
    #[error(
        "This folder has files of Easy Harvest but no settings. OneDrive may still be loading it: then wait and try again. If the settings are really gone, choose an empty folder."
    )]
    WithoutSettings,
    #[error("{TOO_OLD} The data folder was not changed.")]
    TooNew,
    #[error("{DAMAGED} The data folder was not changed.")]
    DamagedNumber,
    #[error("The name of this folder has characters the app cannot save. Choose another one.")]
    NoText,
    #[error("You may not write to this folder. Choose another one.")]
    NotWritable(StoreError),
    #[error(
        "The folder in use cannot be reached now, so nothing can be copied out of it. Connect it and try again."
    )]
    OldAway,
    /// The copy would lack what the app still knows.
    #[error(
        "The file {0} is missing in the folder in use, it may still be syncing. The data folder was not changed. Try again when the file is there."
    )]
    OldFileMissing(&'static str),
    #[error("Your data could not be copied, so the data folder was not changed \u{2014} {0}")]
    NotCopied(String),
    #[error("The choice could not be saved, so the data folder was not changed: {0}")]
    NotSaved(StoreError),
    /// Some of them may be the first of another computer by now, or cannot be removed.
    #[error("{0} Some copied files are still in the new folder.")]
    LeftFiles(Box<Self>),
}

impl FolderError {
    /// The error after the copies that were made before it are removed again.
    fn after_undo(self, copied: migrate::Copied) -> Self {
        if copied.undo() {
            self
        } else {
            Self::LeftFiles(Box::new(self))
        }
    }
}

/// The folder `text` names.
///
/// # Errors
///
/// - [`FolderError::Empty`] and [`FolderError::Relative`] when it is no full path.
pub(super) fn typed_folder(text: &str) -> Result<PathBuf, FolderError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(FolderError::Empty);
    }
    let folder = PathBuf::from(text);
    if !folder.is_absolute() {
        return Err(FolderError::Relative);
    }
    Ok(folder)
}

/// Writes the path of the data folder `dir` to the file `pointer`. One that `is_new` is created
/// first and has to take files.
///
/// # Errors
///
/// - [`FolderError::NotWritable`] when the new folder refuses files.
/// - [`FolderError::NotSaved`] when it cannot be created, or the pointer cannot be written.
pub(super) fn point_to(dir: &Path, is_new: bool, pointer: &Path) -> Result<(), FolderError> {
    let created = is_new
        .then(|| prepare(dir, FolderError::NotSaved))
        .transpose()?;
    let bootstrap = BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    bootstrap.save(pointer).map_err(|e| {
        let error = FolderError::NotSaved(e);
        match created {
            Some(created) => error.after_undo(created),
            None => error,
        }
    })
}

/// Makes `text` the data folder in place of the one `in_use`; the pointer goes to the file
/// `pointer`. With `uses_anyway` a damaged number in the folder is replaced after that.
fn change_folder(
    text: &str,
    in_use: &InUse,
    pointer: &Path,
    uses_anyway: bool,
) -> Result<Change, FolderError> {
    let new = typed_folder(text)?;
    match schema::read(&new) {
        Ok(FolderSchema::Newer(_)) => return Err(FolderError::TooNew),
        Ok(FolderSchema::Current | FolderSchema::Older(_) | FolderSchema::Missing) => {}
        Err(StoreError::NotUnderstood { .. }) if uses_anyway => {}
        Err(StoreError::NotUnderstood { .. }) => return Err(FolderError::DamagedNumber),
        Err(e) => return Err(FolderError::Unchecked(e)),
    }
    let save_pointer = || point_to(&new, false, pointer);
    let has_data = migrate::holds_data(&new).map_err(FolderError::Unchecked)?;
    if migrate::is_same_folder(&new, &in_use.dir) {
        // Data there is only read here, so nobody has to be allowed to write to it.
        if !has_data {
            // The folder in use stays, also when the pointer cannot be saved.
            let _kept = prepare(&new, FolderError::NotSaved)?;
        }
        save_pointer()?;
        if !has_data {
            begin(&new, uses_anyway);
        }
        return Ok(Change::Same);
    }
    if has_data {
        let (settings, file) = settings_file::load_checked(&new);
        match file {
            SettingsFile::Found => {}
            SettingsFile::Missing => return Err(FolderError::WithoutSettings),
            SettingsFile::Corrupt(corrupt) => return Err(FolderError::Damaged(corrupt.file)),
            SettingsFile::Unreadable(e) => return Err(FolderError::Unreadable(e)),
        }
        save_pointer()?;
        begin(&new, uses_anyway);
        return Ok(Change::Adopted(Box::new(settings)));
    }
    in_use.check_whole()?;
    let not_created = |e| FolderError::NotCopied(copy_error_text(&new, &e));
    let copied = prepare(&new, not_created)?
        .add_data_files(&in_use.dir, &new)
        .map_err(|errors| {
            let lines: Vec<_> = errors.iter().map(|e| copy_error_text(&new, e)).collect();
            FolderError::NotCopied(lines.join("; "))
        })?;
    if let Err(e) = save_pointer() {
        return Err(e.after_undo(copied));
    }
    Ok(Change::Copied)
}

/// Gives the folder `new`, which is in use now, the number of this version in place of a lower one,
/// with `uses_anyway` also of a damaged one. When that fails the folder is used all the same, and the
/// next start tries it again.
fn begin(new: &Path, uses_anyway: bool) {
    let written = if uses_anyway {
        schema::replace_damaged(new)
    } else {
        schema::raise(new)
    };
    if let Err(e) = written {
        super::report(&e);
    }
}

/// Creates the folder `new` and checks that it takes files. A folder that refuses them is told as
/// that, anything else by `other`.
fn prepare(
    new: &Path,
    other: impl FnOnce(StoreError) -> FolderError,
) -> Result<migrate::Copied, FolderError> {
    use ErrorKind::{PermissionDenied, ReadOnlyFilesystem};
    migrate::create_writable(new).map_err(|e| match &e {
        StoreError::Write { source, .. }
            if matches!(source.kind(), PermissionDenied | ReadOnlyFilesystem) =>
        {
            FolderError::NotWritable(e)
        }
        _ => other(e),
    })
}

/// One copy error as banner text: the cause's text after the name of the file (its path below
/// `new_dir`, joined with `/`) or of the failed folder step.
fn copy_error_text(new_dir: &Path, e: &StoreError) -> String {
    let text = super::report(e);
    let name_in = |path: &Path| {
        let rel = path.strip_prefix(new_dir).unwrap_or(path);
        let name: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        name.join("/")
    };
    match e {
        StoreError::Write { path, .. } if path == new_dir => {
            format!("create destination directory: {text}")
        }
        StoreError::Write { path, .. } if *path == new_dir.join("work_days") => {
            format!("work_days/ (mkdir): {text}")
        }
        StoreError::Copy { to, source, .. } if source.kind() == ErrorKind::AlreadyExists => {
            format!(
                "{}: a file with this name is already in the new folder",
                name_in(to)
            )
        }
        StoreError::Copy { to: path, .. }
        | StoreError::Write { path, .. }
        | StoreError::NotCopied { path } => {
            format!("{}: {text}", name_in(path))
        }
        // Mostly the old folder, which could not be listed: without its path the user would look
        // for the fault in the new one.
        StoreError::Read { path, .. } => format!("{}: {text}", path.display()),
        _ => text,
    }
}

/// The folder to use when the user chose `picked` in the dialog: a folder of its own inside one
/// that is used otherwise.
fn picked_folder(picked: &Path) -> PathBuf {
    let is_named = |name: &std::ffi::OsStr| name.eq_ignore_ascii_case(FOLDER_NAME);
    if picked.file_name().is_some_and(is_named) || !migrate::is_used_otherwise(picked) {
        picked.to_path_buf()
    } else {
        picked.join(FOLDER_NAME)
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
            // The field and the pointer hold text; `display` would name another folder.
            let Some(text) = path.to_str() else {
                self.notices
                    .tell(Topic::DataFolder, FolderError::NoText.to_string());
                return Task::none();
            };
            text.clone_into(&mut self.settings_form.data_dir_input);
            self.settings_form.saved.data_dir = false;
            self.settings_form.data_dir_note = None;
            self.forget_typed_folder();
            if self.is_setup_open() {
                return self.look_into_folder();
            }
        }
        Task::none()
    }

    /// Uses the typed data folder; "Applied!" shows only when all of it worked.
    pub(super) fn on_settings_save_data_dir(&mut self) -> Task<Message> {
        let pointer = self.setup.pointer.clone();
        self.change_data_folder(pointer, |_| ());
        Task::none()
    }

    /// Whether the field of the data folder names another one than the one in use.
    pub(super) fn is_data_dir_typed(&self) -> bool {
        let (typed, saved) = (&self.settings_form.data_dir_input, &self.settings.data_dir);
        Path::new(typed.trim()) != saved
    }

    /// Changes to the typed folder and writes its path to the file `pointer`, then goes on with
    /// `then`. When nothing was changed, the banner says why.
    pub(super) fn change_data_folder(
        &mut self,
        pointer: PathBuf,
        then: impl FnOnce(&mut Self) + Send + 'static,
    ) {
        let Some(change) = self.folder_change(pointer) else {
            return;
        };
        let go_on = |app: &mut Self, changed, token| {
            let Some(task) = app.use_new_folder(changed, token) else {
                return Task::none();
            };
            then(app);
            task
        };
        self.off_thread(Kind::FolderCopy, change, |app, changed| {
            // Work of its own: the credential store may never answer, and then the app can be ended.
            let Some(load) = app.token_for_folder(&changed) else {
                return go_on(app, changed, None);
            };
            app.off_thread(Kind::CredentialStore, load, |app, token| {
                go_on(app, changed, Some(token))
            });
            Task::none()
        });
    }

    /// Reads what is stored for the user, when the settings in the folder are of another account.
    fn token_for_folder(
        &self,
        changed: &Result<NewFolder, FolderError>,
    ) -> Option<impl FnOnce() -> TokenLoad + Send + 'static> {
        let Ok(NewFolder { dir, change }) = changed else {
            return None;
        };
        let Change::Adopted(found) = change else {
            return None;
        };
        let is_other = is_other_account(&found.account_id, &self.settings.account_id);
        (is_other && self.client.is_some()).then(|| {
            let (credentials, dir) = (Arc::clone(&self.off_thread.credentials), dir.clone());
            move || token::load(&*credentials, &dir)
        })
    }

    /// [`Self::change_data_folder`] at once; `None` when nothing was changed.
    #[cfg(test)]
    pub(super) fn change_data_folder_now(&mut self, pointer: &Path) -> Option<Task<Message>> {
        let changed = self.folder_change(pointer.to_path_buf())?();
        let token = self.token_for_folder(&changed).map(|load| load());
        self.use_new_folder(changed, token)
    }

    /// The change to the typed folder, which can take long: it copies all files.
    ///
    /// While `settings.json` could not be read nothing is written: the app runs on defaults,
    /// and the unread file would be left behind.
    fn folder_change(
        &mut self,
        pointer: PathBuf,
    ) -> Option<impl FnOnce() -> Result<NewFolder, FolderError> + Send + 'static> {
        self.settings_form.saved.data_dir = false;
        self.settings_form.data_dir_note = None;
        if self.settings_writes == SettingsWrites::Blocked {
            self.warn_settings_blocked();
            return None;
        }
        // Nothing is copied out of a folder of a newer version.
        if self.look_at_schema() {
            return None;
        }
        let text = self.settings_form.data_dir_input.trim().to_owned();
        let in_use = InUse {
            dir: self.settings.data_dir.clone(),
            read: self.read_files_with_facts(),
        };
        let number = std::mem::take(&mut self.setup.number);
        let uses_anyway = number.is_to_replace(Path::new(&text));
        Some(move || {
            let change = change_folder(&text, &in_use, &pointer, uses_anyway)?;
            let dir = PathBuf::from(text);
            Ok(NewFolder { dir, change })
        })
    }

    /// Uses the folder that was `changed` to, with the `token` for its account; `None` when it was
    /// not, and the banner says why.
    fn use_new_folder(
        &mut self,
        changed: Result<NewFolder, FolderError>,
        token: Option<TokenLoad>,
    ) -> Option<Task<Message>> {
        self.settings_form.data_dir_note = None;
        let NewFolder { dir: new, change } = match changed {
            Ok(changed) => changed,
            Err(e) => {
                tracing::warn!(error = %e, "the data folder was not changed");
                if let FolderError::NotWritable(cause) = &e {
                    super::report(cause);
                }
                if matches!(e, FolderError::DamagedNumber) {
                    self.setup.number = TypedNumber::Damaged;
                }
                self.notices.tell(Topic::DataFolder, e.to_string());
                return None;
            }
        };
        // An earlier failure is over; what follows adds its own lines.
        self.clear_banner();
        self.pensum.tell_loss_again();
        let old = std::mem::replace(&mut self.settings.data_dir, new.clone());
        // The token lives in the OS credential store, which does not depend on the folder.
        let is_copy = matches!(change, Change::Copied);
        let needs_save = match change {
            Change::Same => {
                self.settings_form.saved.data_dir = true;
                return Some(Task::none());
            }
            // Also writes a change to the old folder that could not be saved before.
            Change::Copied => {
                self.settings_seen.forget_file();
                true
            }
            Change::Adopted(found) => {
                self.settings_form.data_dir_note = Some(format!(
                    "This folder already held Easy Harvest data, which is used now. The files in {} were not changed.",
                    old.display()
                ));
                self.use_settings(*found, token)
            }
        };
        self.impersonating = None;
        self.connect.start_over();
        // A copy holds the same files.
        if !is_copy {
            self.midnight.forget_files();
        }
        // Everything is read before anything is saved: a save writes what the app holds, and until
        // here that is the data of the old folder.
        self.reload_stores_from(&new);
        easy_harvest_store::leftovers::remove_company_users(&new);
        self.reload_facts();
        self.settings_form.saved.data_dir = !needs_save || self.save_settings_or_warn();
        self.recompute_expected_hours();
        Some(self.reload_after_folder_change())
    }

    /// Uses the settings found in the new folder. Returns whether they have to be saved, because
    /// the account goes along.
    fn use_settings(&mut self, mut found: Settings, token: Option<TokenLoad>) -> bool {
        self.settings_seen = settings_file::seen_in_file(&found);
        self.pensum.know_settings();
        found.autostart = self.settings.autostart;
        let account = std::mem::replace(&mut self.settings, found).account_id;
        // As after a start with that folder.
        self.set_figures_of(FiguresOf::User);
        self.settings_form.web_address_input = self
            .settings
            .harvest_web_address
            .clone()
            .unwrap_or_default();
        self.settings_form.web_address_error = None;
        self.connect.offer_account(&self.settings.account_id);
        if self.settings.account_id.is_empty() {
            self.settings.account_id = account;
            return !self.settings.account_id.is_empty();
        }
        if let Some(loaded) = token {
            self.reconnect(loaded);
        }
        false
    }

    /// Builds the client for the account of the settings with the stored token.
    fn reconnect(&mut self, loaded: TokenLoad) {
        self.keep_token_load(&loaded);
        self.forget_loaded_with_folder();
        self.connect.connected_as = None;
        self.set_up_client(loaded.token);
    }

    /// Discards the answers still on their way and loads the entries again.
    fn reload_after_folder_change(&mut self) -> Task<Message> {
        let is_of_folder = |kind| {
            !matches!(
                kind,
                AccountRequest::User
                    | AccountRequest::Company
                    | AccountRequest::Directory
                    | AccountRequest::Unsubmitted
                    | AccountRequest::FirstWorkDay(_)
            )
        };
        self.account_requests.reads.stop_where(is_of_folder);
        self.try_past_years_again();
        if self.client.is_none() {
            return Task::none();
        }
        if self.harvest_user_id.is_none() {
            return self.load_profile(Wait::Shown);
        }
        Task::batch([self.load_day(Wait::Shown), self.load_assignments_task()])
    }
}
