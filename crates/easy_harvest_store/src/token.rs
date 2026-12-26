//! Storage for the Harvest API token.
//!
//! Access to the OS credential store goes through [`CredentialStore`] so the
//! storage rules can be tested without a real keyring.

use std::path::{Path, PathBuf};

use easy_harvest_core::secret::ApiToken;

const SERVICE: &str = "easy_harvest";
const USER: &str = "harvest_api_token";
pub(crate) const LEGACY_FILE: &str = "harvest_token";

/// The single credential entry holding the Harvest API token.
pub trait CredentialStore: Send + Sync {
    /// Read the stored token.
    ///
    /// # Errors
    ///
    /// - A [`keyring::Error`] if the credential store cannot be read; [`keyring::Error::NoEntry`] if no token is stored.
    fn get(&self) -> keyring::Result<ApiToken>;
    /// Store `token`, replacing any existing one.
    ///
    /// # Errors
    ///
    /// - A [`keyring::Error`] if the credential store refuses the token.
    fn set(&self, token: &ApiToken) -> keyring::Result<()>;
    /// Remove the stored token.
    ///
    /// # Errors
    ///
    /// - A [`keyring::Error`] if the credential store cannot remove the entry; [`keyring::Error::NoEntry`] if none exists.
    fn delete(&self) -> keyring::Result<()>;
}

/// The OS credential store (Windows Credential Manager, macOS Keychain,
/// Secret Service on Linux).
#[derive(Debug)]
pub struct OsKeyring;

impl CredentialStore for OsKeyring {
    fn get(&self) -> keyring::Result<ApiToken> {
        keyring::Entry::new(SERVICE, USER)?
            .get_password()
            .map(ApiToken::new)
    }

    fn set(&self, token: &ApiToken) -> keyring::Result<()> {
        keyring::Entry::new(SERVICE, USER)?.set_password(token.expose())
    }

    fn delete(&self) -> keyring::Result<()> {
        keyring::Entry::new(SERVICE, USER)?.delete_credential()
    }
}

/// Path of the plaintext token file older versions wrote into the data dir.
pub fn legacy_file_path(data_dir: &Path) -> PathBuf {
    data_dir.join(LEGACY_FILE)
}

/// A token storage problem to surface to the user.
///
/// Only `thiserror::Error` is derived: the wrapped `keyring::Error` can carry
/// raw credential bytes, so `Debug` is hand-written below and redacts them,
/// and the keyring cause is not exposed as a `source`.
#[derive(thiserror::Error)]
pub enum TokenStoreError {
    /// The credential store refused the token; it is only held in memory.
    #[error(
        "The API token could not be stored securely ({0}). \
         It is only valid until the app is closed.{hint}",
        hint = KEYRING_HINT
    )]
    NotSaved(keyring::Error),
    /// Reading the credential store failed (other than "no entry").
    #[error(
        "The stored API token could not be read from the system \
         credential store ({0}).{hint}",
        hint = KEYRING_HINT
    )]
    NotLoaded(keyring::Error),
    /// Removing the token from the credential store failed.
    #[error(
        "The API token could not be removed from the system \
         credential store ({0}).{hint}",
        hint = KEYRING_HINT
    )]
    NotDeleted(keyring::Error),
    /// A plaintext token file from an older version could not be deleted.
    #[error(
        "The old plaintext token file {path} could not be deleted ({1}). \
         Please delete it manually.",
        path = .0.display()
    )]
    LegacyFileNotRemoved(PathBuf, #[source] std::io::Error),
    /// A plaintext token file from an older version exists but could not be
    /// read, so its token was not migrated.
    #[error(
        "The old plaintext token file {path} could not be read ({1}). \
         Please enter the API token again.",
        path = .0.display()
    )]
    LegacyFileUnreadable(PathBuf, #[source] std::io::Error),
}

/// Same text as `Display`: the wrapped errors' `Debug` output can carry raw
/// credential bytes (e.g. `keyring::Error::BadEncoding`).
impl std::fmt::Debug for TokenStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

#[cfg(target_os = "linux")]
const KEYRING_HINT: &str = " Is GNOME Keyring or KWallet running?";
#[cfg(not(target_os = "linux"))]
const KEYRING_HINT: &str = "";

/// Result of loading the token at startup.
#[derive(Debug, Default)]
pub struct TokenLoad {
    pub token: Option<ApiToken>,
    pub problems: Vec<TokenStoreError>,
    /// The plaintext file of an older version, if there was one with a token.
    pub old_file: Option<OldFile>,
}

/// What came of the token in the plaintext file of an older version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OldFile {
    /// It is the token in use now.
    TakenOver,
    /// The credential store had one already, or the file could not be read.
    NotUsed,
}

impl TokenLoad {
    /// All problems as one user-facing notice, or `None` when there are none.
    pub fn notice(&self) -> Option<String> {
        if self.problems.is_empty() {
            return None;
        }
        Some(
            self.problems
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(" "),
        )
    }

    /// What the user is told about the plaintext file of an older version. Copies of it may be out
    /// of the app's reach, so only a new token helps.
    pub fn old_file_notice(&self) -> Option<String> {
        let has = |is_it: fn(&TokenStoreError) -> bool| self.problems.iter().any(is_it);
        // What became of the token or the file is left out where it would be false; the problem
        // has a notice of its own.
        let (found, outcome) = match self.old_file? {
            OldFile::TakenOver => (
                "Your Harvest token was stored as plain text in the data folder by an older version.",
                (!has(|p| matches!(p, TokenStoreError::NotSaved(_))))
                    .then_some(" It is now in the system's credential store."),
            ),
            OldFile::NotUsed => (
                "An older version stored a Harvest token as plain text in the data folder.",
                (!has(|p| matches!(p, TokenStoreError::LegacyFileNotRemoved(..))))
                    .then_some(" The file has been deleted."),
            ),
        };
        Some(format!(
            "{found}{} Copies may remain in the sync history of the folder: create a new token in Harvest and delete the old one.",
            outcome.unwrap_or_default()
        ))
    }
}

/// Load the API token from the credential store.
///
/// A plaintext token file left by an older version is migrated: its token is
/// moved into the credential store and the file is deleted. If the store
/// refuses the token it is still returned for this session, the file is
/// deleted anyway and the failure is reported in `problems`.
pub fn load(store: &dyn CredentialStore, data_dir: &Path) -> TokenLoad {
    let mut problems = Vec::new();
    let stored = store.get();
    let legacy = take_legacy_file(data_dir, &mut problems);
    let is_unreadable = problems
        .iter()
        .any(|p| matches!(p, TokenStoreError::LegacyFileUnreadable(..)));
    let old_file = match (&legacy, &stored) {
        (Some(_), Err(_)) => Some(OldFile::TakenOver),
        (Some(_), Ok(_)) => Some(OldFile::NotUsed),
        (None, _) => is_unreadable.then_some(OldFile::NotUsed),
    };
    let token = match stored {
        Ok(token) => Some(token),
        // The keyring read error is dropped when a legacy token exists: the
        // set() below either succeeds (the store works, nothing to report) or
        // fails and reports NotSaved, which covers the same broken store.
        Err(load_err) => {
            if let Some(token) = legacy {
                if let Err(e) = store.set(&token) {
                    problems.push(TokenStoreError::NotSaved(e));
                }
                Some(token)
            } else {
                if !matches!(load_err, keyring::Error::NoEntry) {
                    problems.push(TokenStoreError::NotLoaded(load_err));
                }
                None
            }
        }
    };
    TokenLoad {
        token,
        problems,
        old_file,
    }
}

/// The API token of the credential store alone: the data folder is not looked at, so a plaintext
/// file there stays until [`load`].
pub fn load_stored(store: &dyn CredentialStore) -> TokenLoad {
    let (token, problems) = match store.get() {
        Ok(token) => (Some(token), Vec::new()),
        Err(keyring::Error::NoEntry) => (None, Vec::new()),
        Err(e) => (None, vec![TokenStoreError::NotLoaded(e)]),
    };
    TokenLoad {
        token,
        problems,
        old_file: None,
    }
}

/// Read and delete the legacy plaintext token file, if any.
fn take_legacy_file(data_dir: &Path, problems: &mut Vec<TokenStoreError>) -> Option<ApiToken> {
    let path = legacy_file_path(data_dir);
    let contents = match std::fs::read_to_string(&path) {
        Ok(contents) => Some(contents),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            problems.push(TokenStoreError::LegacyFileUnreadable(path, e));
            None
        }
    };
    if let Err(e) = remove_legacy_file(data_dir) {
        problems.push(e);
    }
    contents
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(ApiToken::new)
}

/// Deletes the plaintext token file, if there is one.
fn remove_legacy_file(data_dir: &Path) -> Result<(), TokenStoreError> {
    let path = legacy_file_path(data_dir);
    // Nobody hears of a newer folder who has no such file.
    let found = path.symlink_metadata().map(drop);
    let removed = found.and_then(|()| {
        super::schema::check(data_dir).map_err(std::io::Error::other)?;
        std::fs::remove_file(&path)
    });
    match removed {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result.map_err(|e| TokenStoreError::LegacyFileNotRemoved(path, e)),
    }
}

/// [`save`], without a look at the data folder.
///
/// # Errors
///
/// - [`TokenStoreError::NotSaved`] if the credential store refuses the token.
pub fn save_stored(store: &dyn CredentialStore, token: &ApiToken) -> Result<(), TokenStoreError> {
    store.set(token).map_err(TokenStoreError::NotSaved)
}

/// Save the API token in the credential store. Nothing is written to disk.
///
/// On success any legacy plaintext token file in `data_dir` is removed.
///
/// # Errors
///
/// - [`TokenStoreError::NotSaved`] if the credential store refuses the token.
/// - [`TokenStoreError::LegacyFileNotRemoved`] if the token was saved but the legacy plaintext file exists and cannot be deleted.
pub fn save(
    store: &dyn CredentialStore,
    token: &ApiToken,
    data_dir: &Path,
) -> Result<(), TokenStoreError> {
    save_stored(store, token)?;
    remove_legacy_file(data_dir)
}

/// Remove the API token from the credential store and delete any legacy
/// plaintext token file in `data_dir`. Both are attempted; the first failure
/// is returned. A missing entry or file is not an error.
///
/// # Errors
///
/// - [`TokenStoreError::NotDeleted`] if the credential store cannot remove the entry (a missing entry is not an error).
/// - [`TokenStoreError::LegacyFileNotRemoved`] if the legacy plaintext file exists and cannot be deleted.
/// - If both fail, the credential store error is returned.
pub fn clear(store: &dyn CredentialStore, data_dir: &Path) -> Result<(), TokenStoreError> {
    let file = remove_legacy_file(data_dir);
    let entry = match store.delete() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(TokenStoreError::NotDeleted(e)),
    };
    entry.and(file)
}

/// In-memory [`CredentialStore`] for tests; feature `test-util` gives it to dependent crates.
#[cfg(any(test, feature = "test-util"))]
pub mod fake {
    use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

    use super::{ApiToken, CredentialStore};

    /// Shared in-memory store; clones see the same entry. When `broken` is
    /// set every operation fails with a platform error.
    #[derive(Clone, Default)]
    pub struct MemoryStore {
        entry: Arc<Mutex<Option<String>>>,
        broken: bool,
    }

    /// Leaves the entry out: it holds a token.
    impl std::fmt::Debug for MemoryStore {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("MemoryStore")
                .field("broken", &self.broken)
                .finish_non_exhaustive()
        }
    }

    impl MemoryStore {
        /// A store holding `token`.
        pub fn with_token(token: &str) -> Self {
            Self {
                entry: Arc::new(Mutex::new(Some(token.to_string()))),
                broken: false,
            }
        }

        /// A store whose every operation fails.
        pub fn broken() -> Self {
            Self {
                broken: true,
                ..Self::default()
            }
        }

        /// The stored token, if any.
        pub fn stored(&self) -> Option<String> {
            self.entry().clone()
        }

        /// The entry; a test that panicked while holding it leaves the value as it was.
        fn entry(&self) -> MutexGuard<'_, Option<String>> {
            self.entry.lock().unwrap_or_else(PoisonError::into_inner)
        }

        fn failure() -> keyring::Error {
            keyring::Error::NoStorageAccess(Box::new(std::io::Error::other("store locked")))
        }
    }

    impl CredentialStore for MemoryStore {
        fn get(&self) -> keyring::Result<ApiToken> {
            if self.broken {
                return Err(Self::failure());
            }
            self.entry()
                .clone()
                .map(ApiToken::new)
                .ok_or(keyring::Error::NoEntry)
        }

        fn set(&self, token: &ApiToken) -> keyring::Result<()> {
            if self.broken {
                return Err(Self::failure());
            }
            *self.entry() = Some(token.expose().to_string());
            Ok(())
        }

        fn delete(&self) -> keyring::Result<()> {
            if self.broken {
                return Err(Self::failure());
            }
            self.entry()
                .take()
                .map(|_| ())
                .ok_or(keyring::Error::NoEntry)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::MemoryStore;
    use super::*;

    fn write_legacy(dir: &Path, token: &str) {
        std::fs::write(legacy_file_path(dir), token).unwrap();
    }

    #[test]
    fn save_failure_returns_error_and_writes_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryStore::broken();

        let result = save(&store, &ApiToken::new("secret"), dir.path());

        assert!(
            matches!(result, Err(TokenStoreError::NotSaved(_))),
            "got {result:?}"
        );
        assert!(!legacy_file_path(dir.path()).exists());
    }

    #[test]
    fn save_failure_notice_says_token_is_session_only() {
        let dir = tempfile::tempdir().unwrap();
        let err = save(&MemoryStore::broken(), &ApiToken::new("secret"), dir.path()).unwrap_err();

        let msg = err.to_string();
        assert!(
            msg.starts_with("The API token could not be stored securely ("),
            "{msg}"
        );
        assert!(msg.contains("store locked"), "{msg}");
        assert!(
            msg.contains("). It is only valid until the app is closed."),
            "{msg}"
        );
        #[cfg(target_os = "linux")]
        assert!(
            msg.ends_with(" Is GNOME Keyring or KWallet running?"),
            "{msg}"
        );
    }

    #[test]
    fn save_success_stores_token_in_credential_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = MemoryStore::default();

        save(&store, &ApiToken::new("secret"), dir.path()).unwrap();

        assert_eq!(store.stored().as_deref(), Some("secret"));
        assert!(!legacy_file_path(dir.path()).exists());
    }

    /// The setup writes nothing into the data folder before its end.
    #[test]
    fn the_credential_store_alone_leaves_a_plaintext_file_where_it_is() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "GLaDOS-0");
        let store = MemoryStore::default();
        let loaded = load_stored(&store);
        assert!(loaded.token.is_none() && loaded.problems.is_empty());
        save_stored(&store, &ApiToken::new("GLaDOS-1")).unwrap();
        let loaded = load_stored(&store);
        assert_eq!(
            loaded.token.as_ref().map(ApiToken::expose),
            Some("GLaDOS-1")
        );
        assert!(legacy_file_path(dir.path()).exists());

        let broken = MemoryStore::broken();
        let problems = load_stored(&broken).problems;
        assert!(matches!(problems[..], [TokenStoreError::NotLoaded(_)]));
        let refused = save_stored(&broken, &ApiToken::new("GLaDOS-1"));
        assert!(matches!(refused, Err(TokenStoreError::NotSaved(_))));
    }

    /// Another name would lose the saved token of every user.
    #[test]
    fn the_name_of_the_keyring_entry_stays() {
        assert_eq!((SERVICE, USER), ("easy_harvest", "harvest_api_token"));
    }

    #[test]
    fn save_removes_a_legacy_plaintext_file() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "old");
        let store = MemoryStore::default();
        save(&store, &ApiToken::new("new"), dir.path()).unwrap();
        assert_eq!(store.stored().as_deref(), Some("new"));
        assert!(!legacy_file_path(dir.path()).exists());
    }

    #[test]
    fn load_migrates_legacy_file_into_working_store() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "legacy-token\n");
        let store = MemoryStore::default();

        let loaded = load(&store, dir.path());

        assert_eq!(
            loaded.token.as_ref().map(ApiToken::expose),
            Some("legacy-token")
        );
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(
            loaded.old_file_notice().as_deref(),
            Some(
                "Your Harvest token was stored as plain text in the data folder by an older version. It is now in the system's credential store. Copies may remain in the sync history of the folder: create a new token in Harvest and delete the old one."
            )
        );
        assert_eq!(load(&store, dir.path()).old_file_notice(), None, "once");
        assert_eq!(store.stored().as_deref(), Some("legacy-token"));
        assert!(
            !legacy_file_path(dir.path()).exists(),
            "legacy file must be deleted"
        );
    }

    #[test]
    fn load_with_legacy_file_and_failing_store_keeps_token_for_session_only() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "legacy-token");
        let store = MemoryStore::broken();

        let loaded = load(&store, dir.path());

        assert_eq!(
            loaded.token.as_ref().map(ApiToken::expose),
            Some("legacy-token")
        );
        assert!(
            !legacy_file_path(dir.path()).exists(),
            "legacy file must be deleted anyway"
        );
        assert!(
            matches!(loaded.problems.as_slice(), [TokenStoreError::NotSaved(_)]),
            "{:?}",
            loaded.problems
        );
        assert!(
            loaded
                .notice()
                .unwrap()
                .contains("only valid until the app is closed")
        );
        let old_file = loaded.old_file_notice().unwrap();
        assert!(old_file.contains("create a new token"), "{old_file}");
        assert!(!old_file.contains("credential store"), "{old_file}");
    }

    #[test]
    fn load_deletes_stale_legacy_file_when_store_has_token() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "old");
        let store = MemoryStore::with_token("current");

        let loaded = load(&store, dir.path());

        assert_eq!(loaded.token.as_ref().map(ApiToken::expose), Some("current"));
        assert!(loaded.problems.is_empty());
        assert_eq!(
            loaded.old_file_notice().as_deref(),
            Some(
                "An older version stored a Harvest token as plain text in the data folder. The file has been deleted. Copies may remain in the sync history of the folder: create a new token in Harvest and delete the old one."
            )
        );
        assert_eq!(load(&store, dir.path()).old_file_notice(), None, "once");
        assert!(!legacy_file_path(dir.path()).exists());
    }

    /// Without the sentence that would be false.
    #[test]
    fn an_old_file_that_stays_is_not_called_deleted() {
        let dir = tempfile::tempdir().unwrap();
        // A folder of that name can neither be read nor deleted like a file.
        std::fs::create_dir(legacy_file_path(dir.path())).unwrap();
        let loaded = load(&MemoryStore::with_token("current"), dir.path());
        let notice = loaded.old_file_notice().unwrap();
        assert!(notice.contains("create a new token"), "{notice}");
        assert!(!notice.contains("deleted."), "{notice}");
        assert!(loaded.notice().unwrap().contains("delete it manually"));
    }

    #[test]
    fn an_empty_old_file_held_no_token() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "\n");
        for store in [MemoryStore::default(), MemoryStore::with_token("current")] {
            assert_eq!(load(&store, dir.path()).old_file_notice(), None);
        }
    }

    #[test]
    fn load_without_entry_reports_no_problem() {
        let dir = tempfile::tempdir().unwrap();

        let loaded = load(&MemoryStore::default(), dir.path());

        assert!(loaded.token.is_none());
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert!(loaded.notice().is_none());
    }

    #[test]
    fn load_with_failing_store_reports_reason() {
        let dir = tempfile::tempdir().unwrap();

        let loaded = load(&MemoryStore::broken(), dir.path());

        assert!(loaded.token.is_none());
        assert!(
            matches!(loaded.problems.as_slice(), [TokenStoreError::NotLoaded(_)]),
            "{:?}",
            loaded.problems
        );
        assert!(loaded.notice().unwrap().contains("store locked"));
    }

    #[test]
    fn load_with_unreadable_legacy_file_reports_problem_and_deletes_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(legacy_file_path(dir.path()), [0xff, 0xfe, 0x00, 0x80]).unwrap();

        let loaded = load(&MemoryStore::default(), dir.path());

        assert!(loaded.token.is_none());
        assert!(
            matches!(
                loaded.problems.as_slice(),
                [TokenStoreError::LegacyFileUnreadable(..)]
            ),
            "{:?}",
            loaded.problems
        );
        assert!(loaded.notice().unwrap().contains("could not be read"));
        let old_file = loaded.old_file_notice().unwrap();
        assert!(
            old_file.contains("The file has been deleted."),
            "{old_file}"
        );
        assert!(
            !legacy_file_path(dir.path()).exists(),
            "legacy file must be deleted anyway"
        );
    }

    #[test]
    fn error_debug_output_matches_display_without_raw_bytes() {
        let err = TokenStoreError::NotLoaded(keyring::Error::BadEncoding(b"secret-token".to_vec()));

        let debug = format!("{err:?}");

        assert_eq!(debug, err.to_string());
        assert!(!debug.contains("BadEncoding"), "{debug}");
    }

    #[test]
    fn token_load_debug_output_redacts_token() {
        let loaded = TokenLoad {
            token: Some(ApiToken::new("secret-token")),
            problems: Vec::new(),
            old_file: None,
        };

        let debug = format!("{loaded:?}");

        assert!(!debug.contains("secret-token"), "{debug}");
        assert!(debug.contains("token"), "{debug}");
    }

    #[test]
    fn clear_removes_entry_and_legacy_file() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "legacy-token");
        let store = MemoryStore::with_token("secret");

        clear(&store, dir.path()).unwrap();

        assert_eq!(store.stored(), None);
        assert!(!legacy_file_path(dir.path()).exists());
    }

    #[test]
    fn clear_without_entry_or_file_is_ok() {
        let dir = tempfile::tempdir().unwrap();
        clear(&MemoryStore::default(), dir.path()).unwrap();
    }

    #[test]
    fn clear_reports_store_failure() {
        let dir = tempfile::tempdir().unwrap();
        let result = clear(&MemoryStore::broken(), dir.path());
        assert!(
            matches!(result, Err(TokenStoreError::NotDeleted(_))),
            "got {result:?}"
        );
    }
}
