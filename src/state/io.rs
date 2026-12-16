use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::StoreError;

/// A saved file that could not be parsed and was reset to defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorruptFile {
    /// The file that could not be parsed; it is left in place.
    pub file: PathBuf,
    /// Where the corrupt file was copied, or `None` when the copy failed.
    pub backup: Option<PathBuf>,
}

impl std::fmt::Display for CorruptFile {
    /// The backup path, or `<file> (no backup)` when no backup exists.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.backup {
            Some(backup) => write!(f, "{}", backup.display()),
            None => write!(f, "{} (no backup)", self.file.display()),
        }
    }
}

/// The one banner text for the corrupt files a load pass found, or `None`
/// when there are none.
#[must_use]
pub fn corrupt_banner(files: &[CorruptFile]) -> Option<String> {
    if files.is_empty() {
        return None;
    }
    let list: Vec<String> = files.iter().map(ToString::to_string).collect();
    Some(format!(
        "Some saved data could not be read and was reset. Backups: {}",
        list.join(", ")
    ))
}

/// What a load found at a path.
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded<T> {
    /// No file exists (or, for [`load_json`], it could not be read).
    Missing,
    /// The file parsed.
    Found(T),
    /// The file exists but is not valid JSON for `T`; a backup was attempted.
    Corrupt(CorruptFile),
}

impl<T> Loaded<T> {
    /// Split into the value (if found) and the corrupt-file report (if corrupt).
    #[must_use]
    pub fn into_parts(self) -> (Option<T>, Option<CorruptFile>) {
        match self {
            Self::Missing => (None, None),
            Self::Found(v) => (Some(v), None),
            Self::Corrupt(c) => (None, Some(c)),
        }
    }
}

/// Create `dir` and its parents.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] naming `dir` when it cannot be created.
pub(crate) fn create_dir(dir: &Path) -> Result<(), StoreError> {
    std::fs::create_dir_all(dir).map_err(|source| StoreError::Write {
        path: dir.to_path_buf(),
        source,
    })
}

/// Serialise `value` as pretty JSON for the file at `path`.
///
/// # Errors
///
/// - Returns [`StoreError::Serialize`] naming `path` when `value` cannot be serialised.
pub(crate) fn to_json<T: serde::Serialize + ?Sized>(
    path: &Path,
    value: &T,
) -> Result<String, StoreError> {
    serde_json::to_string_pretty(value).map_err(|source| StoreError::Serialize {
        path: path.to_path_buf(),
        source,
    })
}

/// Write `data` to `path` atomically: write to a temp file, fsync, then rename.
/// This prevents data loss if the process is killed mid-write.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] naming `path` for a failure creating the temporary file, writing or syncing it, or renaming it onto `path`.
pub fn atomic_write(path: &Path, data: &str) -> Result<(), StoreError> {
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let write_err = |source: std::io::Error| StoreError::Write {
        path: path.to_path_buf(),
        source,
    };
    // Give the temp file a counter-based unique suffix so two concurrent
    // writers targeting the same `path` (e.g. an auto-save racing a manual
    // sync, both as separate async tasks in this process) never share one
    // temp file and clobber each other's in-flight write.
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{n}.tmp"));
    let mut file = std::fs::File::create(&tmp).map_err(write_err)?;
    file.write_all(data.as_bytes()).map_err(write_err)?;
    file.sync_all().map_err(write_err)?;
    std::fs::rename(&tmp, path).map_err(write_err)?;
    Ok(())
}

/// Try to load and parse JSON from `path`, treating any read error the same
/// as "no data yet".
///
/// Any read error includes a real I/O failure, not just a missing file.
/// Use [`load_json_checked`] instead when the caller needs
/// to tell those two cases apart before doing a read-modify-write.
///
/// On parse failure (file exists but JSON is corrupt), backs up the corrupt file
/// to `<path>.json.corrupt` and returns [`Loaded::Corrupt`] so the caller can
/// fall back to defaults and report the backup.
pub fn load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Loaded<T> {
    match load_json_checked(path) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "failed to read file, treating as missing");
            Loaded::Missing
        }
    }
}

/// Load and parse JSON from `path`, distinguishing a missing file from a
/// read error.
///
/// "File genuinely does not exist" is `Ok(Loaded::Missing)`; a real read error such as
/// a permission problem or a sharing-violation lock is `Err` — e.g. from
/// OneDrive mid-sync on a file that exists and is intact. A caller that then
/// does a read-modify-write (like [`super::persistence::WorkDayStore`]) must not
/// treat `Err` the same as "missing", or a transient lock would turn into
/// silently overwriting real data with an empty store on the next save.
///
/// Corrupt JSON is `Ok(Loaded::Corrupt { .. })` (after backing up to
/// `<path>.json.corrupt`), since that is a genuine "this file is unusable, fall
/// back to defaults" case rather than a transient read failure.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when the file exists but cannot be read; a missing file is `Ok(Loaded::Missing)` and corrupt JSON is `Ok(Loaded::Corrupt { .. })` after a backup attempt.
pub fn load_json_checked<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Loaded<T>, StoreError> {
    let contents = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Loaded::Missing),
        Err(source) => {
            return Err(StoreError::Read {
                path: path.to_path_buf(),
                source,
            });
        }
    };
    match serde_json::from_str(&contents) {
        Ok(v) => Ok(Loaded::Found(v)),
        Err(e) => {
            let backup = path.with_extension("json.corrupt");
            let backup = match std::fs::copy(path, &backup) {
                Ok(_) => Some(backup),
                Err(copy_err) => {
                    tracing::warn!(path = %path.display(), backup = %backup.display(), error = %copy_err, "failed to back up corrupt file");
                    None
                }
            };
            tracing::warn!(path = %path.display(), backup = ?backup.as_deref().map(Path::display), error = %e, "corrupt JSON, falling back to defaults");
            Ok(Loaded::Corrupt(CorruptFile {
                file: path.to_path_buf(),
                backup,
            }))
        }
    }
}

/// Load `path` like [`load_json`], falling back to `T::default()`; the second
/// value is the corrupt-file report when the file was corrupt.
pub fn load_or_default<T: serde::de::DeserializeOwned + Default>(
    path: &Path,
) -> (T, Option<CorruptFile>) {
    let (value, corrupt) = load_json::<T>(path).into_parts();
    (value.unwrap_or_default(), corrupt)
}

/// Like [`load_json`], but returns `None` silently on parse failure without
/// logging or backing up.  Use this for the *first* attempt in migration
/// scenarios where a different schema will be tried next.
pub fn try_load_json<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let contents = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&contents).ok()
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Dummy {
        value: i32,
    }

    #[test]
    fn atomic_write_creates_and_reads_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.json");
        atomic_write(&path, r#"{"value":42}"#).unwrap();
        let contents = std::fs::read_to_string(&path).unwrap();
        assert_eq!(contents, r#"{"value":42}"#);
    }

    #[test]
    fn atomic_write_overwrites_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.json");
        atomic_write(&path, r#"{"value":1}"#).unwrap();
        atomic_write(&path, r#"{"value":2}"#).unwrap();
        let d: Dummy = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(d.value, 2);
    }

    #[test]
    fn load_json_returns_none_for_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let result: Loaded<Dummy> = load_json(&dir.path().join("missing.json"));
        assert_eq!(result, Loaded::Missing);
    }

    #[test]
    fn load_json_parses_valid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::write(&path, r#"{"value":7}"#).unwrap();
        assert_eq!(load_json(&path), Loaded::Found(Dummy { value: 7 }));
    }

    #[test]
    fn load_json_corrupt_returns_none_and_creates_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::write(&path, b"this is not json").unwrap();

        let backup = path.with_extension("json.corrupt");
        let result: Loaded<Dummy> = load_json(&path);
        assert_eq!(
            result,
            Loaded::Corrupt(CorruptFile {
                file: path,
                backup: Some(backup.clone())
            })
        );

        // The corrupt original must have been backed up.
        assert!(backup.exists(), "backup file should have been created");
        let backup_contents = std::fs::read_to_string(&backup).unwrap();
        assert_eq!(backup_contents, "this is not json");
    }

    #[test]
    fn try_load_json_corrupt_returns_none_without_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::write(&path, b"not valid json at all").unwrap();

        let result: Option<Dummy> = try_load_json(&path);
        assert!(result.is_none());

        // try_load_json must NOT create a backup file.
        let backup = path.with_extension("json.corrupt");
        assert!(!backup.exists(), "try_load_json must not create a backup");
    }

    #[test]
    fn try_load_json_missing_file_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let result: Option<Dummy> = try_load_json(&dir.path().join("gone.json"));
        assert!(result.is_none());
    }

    #[test]
    fn corrupt_file_without_working_backup_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::write(&path, b"this is not json").unwrap();
        // A directory where the backup should go makes the copy fail.
        std::fs::create_dir(path.with_extension("json.corrupt")).unwrap();

        let result: Loaded<Dummy> = load_json(&path);
        let Loaded::Corrupt(corrupt) = result else {
            panic!("expected a corrupt report");
        };
        assert_eq!(corrupt.file, path);
        assert_eq!(corrupt.backup, None);
        assert_eq!(
            corrupt_banner(&[corrupt]),
            Some(format!(
                "Some saved data could not be read and was reset. Backups: {} (no backup)",
                path.display()
            ))
        );
    }

    #[test]
    fn banner_is_none_without_corrupt_files() {
        assert_eq!(corrupt_banner(&[]), None);
    }

    #[test]
    fn banner_lists_every_backup_in_one_text() {
        let one = CorruptFile {
            file: PathBuf::from("/d/a.json"),
            backup: Some(PathBuf::from("/d/a.json.corrupt")),
        };
        let two = CorruptFile {
            file: PathBuf::from("/d/b.json"),
            backup: None,
        };
        assert_eq!(
            corrupt_banner(&[one, two]).as_deref(),
            Some(
                "Some saved data could not be read and was reset. Backups: /d/a.json.corrupt, /d/b.json (no backup)"
            )
        );
    }

    #[test]
    fn load_json_checked_unreadable_path_is_a_read_error_naming_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::create_dir(&path).unwrap();
        let err = load_json_checked::<Dummy>(&path).unwrap_err();
        assert!(matches!(err, StoreError::Read { .. }));
        assert_eq!(err.path(), Some(path.as_path()));
    }

    #[test]
    fn atomic_write_failure_is_a_write_error_naming_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("no_such_dir").join("data.json");
        let err = atomic_write(&path, "{}").unwrap_err();
        assert!(matches!(err, StoreError::Write { .. }));
        assert_eq!(err.path(), Some(path.as_path()));
    }
}
