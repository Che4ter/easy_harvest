//! Storage for the Harvest API token.
//!
//! Access to the OS credential store goes through [`CredentialStore`] so the
//! storage rules can be tested without a real keyring.

use std::path::{Path, PathBuf};

const SERVICE: &str = "easy_harvest";
const USER: &str = "harvest_api_token";
const LEGACY_FILE: &str = "harvest_token";

/// The single credential entry holding the Harvest API token.
pub trait CredentialStore {
    /// Read the stored token.
    ///
    /// # Errors
    ///
    /// - A [`keyring::Error`] if the credential store cannot be read; [`keyring::Error::NoEntry`] if no token is stored.
    fn get(&self) -> keyring::Result<String>;
    /// Store `token`, replacing any existing one.
    ///
    /// # Errors
    ///
    /// - A [`keyring::Error`] if the credential store refuses the token.
    fn set(&self, token: &str) -> keyring::Result<()>;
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
    fn get(&self) -> keyring::Result<String> {
        keyring::Entry::new(SERVICE, USER)?.get_password()
    }

    fn set(&self, token: &str) -> keyring::Result<()> {
        keyring::Entry::new(SERVICE, USER)?.set_password(token)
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
pub enum TokenStoreError {
    /// The credential store refused the token; it is only held in memory.
    NotSaved(keyring::Error),
    /// Reading the credential store failed (other than "no entry").
    NotLoaded(keyring::Error),
    /// Removing the token from the credential store failed.
    NotDeleted(keyring::Error),
    /// A plaintext token file from an older version could not be deleted.
    LegacyFileNotRemoved(PathBuf, std::io::Error),
    /// A plaintext token file from an older version exists but could not be
    /// read, so its token was not migrated.
    LegacyFileUnreadable(PathBuf, std::io::Error),
}

impl std::fmt::Display for TokenStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotSaved(e) => write!(
                f,
                "The API token could not be stored securely ({e}). \
                 It is only valid until the app is closed.{KEYRING_HINT}"
            ),
            Self::NotLoaded(e) => write!(
                f,
                "The stored API token could not be read from the system \
                 credential store ({e}).{KEYRING_HINT}"
            ),
            Self::NotDeleted(e) => write!(
                f,
                "The API token could not be removed from the system \
                 credential store ({e}).{KEYRING_HINT}"
            ),
            Self::LegacyFileNotRemoved(path, e) => write!(
                f,
                "The old plaintext token file {} could not be deleted ({e}). \
                 Please delete it manually.",
                path.display()
            ),
            Self::LegacyFileUnreadable(path, e) => write!(
                f,
                "The old plaintext token file {} could not be read ({e}). \
                 Please enter the API token again.",
                path.display()
            ),
        }
    }
}

/// Same text as `Display`: the wrapped errors' `Debug` output can carry raw
/// credential bytes (e.g. `keyring::Error::BadEncoding`).
impl std::fmt::Debug for TokenStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(self, f)
    }
}

impl std::error::Error for TokenStoreError {}

#[cfg(target_os = "linux")]
const KEYRING_HINT: &str = " Is GNOME Keyring or KWallet running?";
#[cfg(not(target_os = "linux"))]
const KEYRING_HINT: &str = "";

/// Result of loading the token at startup.
#[derive(Default)]
pub struct TokenLoad {
    pub token: Option<String>,
    pub problems: Vec<TokenStoreError>,
}

/// Redacts the token.
impl std::fmt::Debug for TokenLoad {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenLoad")
            .field("token", &self.token.as_ref().map(|_| "<redacted>"))
            .field("problems", &self.problems)
            .finish()
    }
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
    TokenLoad { token, problems }
}

/// Read and delete the legacy plaintext token file, if any.
fn take_legacy_file(data_dir: &Path, problems: &mut Vec<TokenStoreError>) -> Option<String> {
    let path = legacy_file_path(data_dir);
    let contents = match std::fs::read_to_string(&path) {
        Ok(contents) => Some(contents),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
        Err(e) => {
            problems.push(TokenStoreError::LegacyFileUnreadable(path.clone(), e));
            None
        }
    };
    if let Err(e) = remove_if_exists(&path) {
        problems.push(TokenStoreError::LegacyFileNotRemoved(path, e));
    }
    contents
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn remove_if_exists(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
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
    token: &str,
    data_dir: &Path,
) -> Result<(), TokenStoreError> {
    store.set(token).map_err(TokenStoreError::NotSaved)?;
    let path = legacy_file_path(data_dir);
    remove_if_exists(&path).map_err(|e| TokenStoreError::LegacyFileNotRemoved(path, e))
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
    let path = legacy_file_path(data_dir);
    let file = remove_if_exists(&path).map_err(|e| TokenStoreError::LegacyFileNotRemoved(path, e));
    let entry = match store.delete() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(TokenStoreError::NotDeleted(e)),
    };
    entry.and(file)
}

/// In-memory [`CredentialStore`] for tests.
#[cfg(test)]
pub(crate) mod fake {
    use std::sync::{Arc, Mutex};

    use super::CredentialStore;

    /// Shared in-memory store; clones see the same entry. When `broken` is
    /// set every operation fails with a platform error.
    #[derive(Clone, Default)]
    pub(crate) struct MemoryStore {
        pub(crate) entry: Arc<Mutex<Option<String>>>,
        pub(crate) broken: bool,
    }

    impl MemoryStore {
        pub(crate) fn with_token(token: &str) -> Self {
            Self {
                entry: Arc::new(Mutex::new(Some(token.to_string()))),
                broken: false,
            }
        }

        pub(crate) fn broken() -> Self {
            Self {
                broken: true,
                ..Self::default()
            }
        }

        pub(crate) fn stored(&self) -> Option<String> {
            self.entry.lock().unwrap().clone()
        }

        fn failure() -> keyring::Error {
            keyring::Error::NoStorageAccess(Box::new(std::io::Error::other("store locked")))
        }
    }

    impl CredentialStore for MemoryStore {
        fn get(&self) -> keyring::Result<String> {
            if self.broken {
                return Err(Self::failure());
            }
            self.entry
                .lock()
                .unwrap()
                .clone()
                .ok_or(keyring::Error::NoEntry)
        }

        fn set(&self, token: &str) -> keyring::Result<()> {
            if self.broken {
                return Err(Self::failure());
            }
            *self.entry.lock().unwrap() = Some(token.to_string());
            Ok(())
        }

        fn delete(&self) -> keyring::Result<()> {
            if self.broken {
                return Err(Self::failure());
            }
            self.entry
                .lock()
                .unwrap()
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

        let result = save(&store, "secret", dir.path());

        assert!(
            matches!(result, Err(TokenStoreError::NotSaved(_))),
            "got {result:?}"
        );
        assert!(!legacy_file_path(dir.path()).exists());
    }

    #[test]
    fn save_failure_notice_says_token_is_session_only() {
        let dir = tempfile::tempdir().unwrap();
        let err = save(&MemoryStore::broken(), "secret", dir.path()).unwrap_err();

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

        save(&store, "secret", dir.path()).unwrap();

        assert_eq!(store.stored().as_deref(), Some("secret"));
        assert!(!legacy_file_path(dir.path()).exists());
    }

    #[test]
    fn load_migrates_legacy_file_into_working_store() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "legacy-token\n");
        let store = MemoryStore::default();

        let loaded = load(&store, dir.path());

        assert_eq!(loaded.token.as_deref(), Some("legacy-token"));
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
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

        assert_eq!(loaded.token.as_deref(), Some("legacy-token"));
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
    }

    #[test]
    fn load_deletes_stale_legacy_file_when_store_has_token() {
        let dir = tempfile::tempdir().unwrap();
        write_legacy(dir.path(), "old");
        let store = MemoryStore::with_token("current");

        let loaded = load(&store, dir.path());

        assert_eq!(loaded.token.as_deref(), Some("current"));
        assert!(loaded.problems.is_empty());
        assert!(!legacy_file_path(dir.path()).exists());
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
            token: Some("secret-token".into()),
            problems: Vec::new(),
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
