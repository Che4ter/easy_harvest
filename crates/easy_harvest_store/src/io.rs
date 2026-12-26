use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use super::{StoreError, schema};

/// Most backups kept of one corrupt file. Enough to keep the first damaged version beside a few
/// later ones, and a file that is damaged again and again cannot fill the disk.
pub(crate) const MAX_BACKUPS: usize = 5;

/// How often a rename is tried on Windows, where a sync client or virus scanner that has the file
/// open makes it fail for a moment.
#[cfg(windows)]
const RENAME_ATTEMPTS: u32 = 5;
/// Elsewhere an open file does not stop a rename, so a refusal is final.
#[cfg(not(windows))]
const RENAME_ATTEMPTS: u32 = 1;

/// The pause between two attempts: with [`RENAME_ATTEMPTS`] at most 0.2 s, short enough for a
/// save in `update`.
const RENAME_PAUSE: std::time::Duration = std::time::Duration::from_millis(50);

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

/// Why a load gave defaults although the file exists.
#[derive(Debug)]
pub enum LoadProblem {
    /// The file is not valid; a backup was attempted.
    Corrupt(CorruptFile),
    /// The file could not be read (a permission, a lock, a cloud file that is not here yet), or this
    /// version does not understand it.
    Unreadable(StoreError),
}

impl LoadProblem {
    /// The report of the corrupt file, `None` for one that could not be read.
    #[must_use]
    pub fn into_corrupt(self) -> Option<CorruptFile> {
        match self {
            Self::Corrupt(corrupt) => Some(corrupt),
            Self::Unreadable(_) => None,
        }
    }
}

impl From<CorruptFile> for LoadProblem {
    fn from(corrupt: CorruptFile) -> Self {
        Self::Corrupt(corrupt)
    }
}

/// The banner text for the problems a load pass found, or `None` when there are none: one line
/// for all corrupt files, then one per file that could not be read.
#[must_use]
pub fn problem_banner(problems: &[LoadProblem]) -> Option<String> {
    let mut lines = Vec::new();
    let backups: Vec<String> = problems
        .iter()
        .filter_map(|p| match p {
            LoadProblem::Corrupt(corrupt) => Some(corrupt.to_string()),
            LoadProblem::Unreadable(_) => None,
        })
        .collect();
    if !backups.is_empty() {
        lines.push(format!(
            "Some saved data could not be read and was reset. Backups: {}",
            backups.join(", ")
        ));
    }
    for problem in problems {
        if let LoadProblem::Unreadable(e) = problem {
            let name = e.path().and_then(Path::file_name).unwrap_or_default();
            lines.push(format!(
                "{} could not be read ({e}). Its data is not shown, and the file is left as it is.",
                name.display()
            ));
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// What a load found at a path.
#[derive(Debug, PartialEq, Eq)]
pub enum Loaded<T> {
    /// No file exists.
    Missing,
    /// The file parsed.
    Found(T),
    /// The file exists but is not valid JSON for `T`; a backup was attempted.
    Corrupt(CorruptFile),
}

impl<T> Loaded<T> {
    /// Split into the value (if found) and the corrupt-file report (if corrupt).
    #[must_use]
    pub(crate) fn into_parts(self) -> (Option<T>, Option<CorruptFile>) {
        match self {
            Self::Missing => (None, None),
            Self::Found(v) => (Some(v), None),
            Self::Corrupt(c) => (None, Some(c)),
        }
    }
}

/// Create `dir` and its parents; on Unix only the user can open the folders it creates.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] naming `dir` when it cannot be created.
pub fn create_dir(dir: &Path) -> Result<(), StoreError> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(dir).map_err(|source| StoreError::Write {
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

/// Create the new file `path` and write `data` to it, synced to disk; on Unix only the user can
/// read it. A file this could not write completely is removed again.
///
/// # Errors
///
/// - Returns the error of the system, `AlreadyExists` when there is something at `path`.
fn write_new(path: &Path, data: &[u8]) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path)?;
    let written = file.write_all(data).and_then(|()| file.sync_all());
    drop(file);
    if written.is_err() {
        remove_leftover(path);
    }
    written
}

/// Removes a file a failed write left; what stays is only a small unused file.
fn remove_leftover(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        tracing::warn!(path = %path.display(), error = %e, "could not remove a temporary file");
    }
}

/// Checks that files can be created in the folder `dir`, with an empty one that is removed again.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] naming `dir` when they cannot.
pub(crate) fn check_writable(dir: &Path) -> Result<(), StoreError> {
    let probe = dir.join(format!("write-test.{}.tmp", std::process::id()));
    let checked = match write_new(&probe, &[]) {
        Ok(()) => {
            remove_leftover(&probe);
            Ok(())
        }
        // Left by a crash of a process with the same number. Removing it shows the same.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => std::fs::remove_file(&probe),
        Err(e) => Err(e),
    };
    checked.map_err(|source| StoreError::Write {
        path: dir.to_path_buf(),
        source,
    })
}

/// Runs `op` until it succeeds, at most `attempts` times, with [`RENAME_PAUSE`] in between, as
/// long as it fails because access is denied.
fn retry_denied(attempts: u32, mut op: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 1..attempts {
        match op() {
            Err(e) if is_denied(&e) => std::thread::park_timeout(RENAME_PAUSE),
            result => return result,
        }
    }
    op()
}

/// Access denied, or on Windows a sharing or lock violation (32, 33), which std maps to no kind.
fn is_denied(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::PermissionDenied
        || (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

/// [`atomic_write_if`] for a file that nothing speaks against.
///
/// # Errors
///
/// - As [`atomic_write_if`].
pub(crate) fn atomic_write(path: &Path, data: &str) -> Result<(), StoreError> {
    atomic_write_if(path, data, &|| Ok(()))
}

/// Write `data` to `path` atomically: write to a temp file, fsync, then rename.
/// This prevents data loss if the process is killed mid-write.
///
/// A link at `path` stays: the file it leads to is written, which keeps its rights.
///
/// `may_replace` is asked right before each attempt to rename.
///
/// # Errors
///
/// - Returns the error of `may_replace` when it refuses; the temporary file is removed then.
/// - Returns [`StoreError::Write`] naming `path` for a failure creating the temporary file, writing or syncing it, or renaming it onto `path`; the temporary file is removed then. Also when `path` is a link that leads nowhere.
pub(crate) fn atomic_write_if(
    path: &Path,
    data: &str,
    may_replace: &dyn Fn() -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    let may_replace = || may_replace().map_err(std::io::Error::other);
    let written = if path.is_symlink() {
        write_target(path, data.as_bytes(), &may_replace)
    } else {
        write_whole(path, data.as_bytes(), None, &may_replace)
    };
    written.map_err(|e| to_write_error(path, e))
}

/// The error of a write to `path`; one that was refused keeps its reason.
fn to_write_error(path: &Path, e: std::io::Error) -> StoreError {
    e.downcast().unwrap_or_else(|source| StoreError::Write {
        path: path.to_path_buf(),
        source,
    })
}

/// [`create_if`] for a file that nothing speaks against.
///
/// # Errors
///
/// - As [`create_if`].
pub(crate) fn create(path: &Path, data: &str) -> Result<(), StoreError> {
    create_if(path, data, &|| Ok(()))
}

/// Writes `data` to the new file `path`, whole or not at all. `may_create` is asked right before
/// each attempt to give it its name.
///
/// # Errors
///
/// - Returns the error of `may_create` when it refuses.
/// - Returns [`StoreError::Write`] naming `path` when that fails, also when there is something at
///   `path`, which stays: the kind is `AlreadyExists` then.
pub(crate) fn create_if(
    path: &Path,
    data: &str,
    may_create: &dyn Fn() -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    let name = |tmp: PathBuf| {
        let attempt = || {
            may_create().map_err(std::io::Error::other)?;
            nothing_at(path)?;
            std::fs::rename(&tmp, path)
        };
        retry_denied(RENAME_ATTEMPTS, attempt).inspect_err(|_| remove_leftover(&tmp))
    };
    let created = write_beside(path, data.as_bytes()).and_then(name);
    created.map_err(|e| to_write_error(path, e))
}

/// Replaces the file that `link` leads to.
fn write_target(
    link: &Path,
    data: &[u8],
    may_replace: &dyn Fn() -> std::io::Result<()>,
) -> std::io::Result<()> {
    let target = std::fs::canonicalize(link)?;
    let rights = std::fs::metadata(&target)?.permissions();
    write_whole(&target, data, Some(rights), may_replace)
}

/// Writes `data` to a new temporary file beside `path`, whole and synced, and returns it.
pub(crate) fn write_beside(path: &Path, data: &[u8]) -> std::io::Result<PathBuf> {
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    // The process id and a counter keep two writers of the same `path` apart, in this process
    // and in another one; `create_new` refuses a name that is taken all the same.
    let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{}-{n}.tmp", std::process::id()));
    write_new(&tmp, data)?;
    Ok(tmp)
}

/// Renames `from` to `to`, where no file is yet.
///
/// # Errors
///
/// - Returns the error of the system, `AlreadyExists` when there is something at `to`, also a link
///   that leads nowhere.
pub(crate) fn rename_new(from: &Path, to: &Path) -> std::io::Result<()> {
    retry_denied(RENAME_ATTEMPTS, || {
        nothing_at(to).and_then(|()| std::fs::rename(from, to))
    })
}

fn nothing_at(path: &Path) -> std::io::Result<()> {
    match path.symlink_metadata() {
        Ok(_) => Err(std::io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Writes `data` to a temporary file and renames it to `path` if `may_replace` allows it right before.
/// Without `rights` only the user can read it.
fn write_whole(
    path: &Path,
    data: &[u8],
    rights: Option<std::fs::Permissions>,
    may_replace: &dyn Fn() -> std::io::Result<()>,
) -> std::io::Result<()> {
    let tmp = write_beside(path, data)?;
    // Asked again before each attempt: a file can come while the rename is denied (FS-01).
    let rename = || may_replace().and_then(|()| std::fs::rename(&tmp, path));
    rights
        .map_or(Ok(()), |rights| std::fs::set_permissions(&tmp, rights))
        .and_then(|()| retry_denied(RENAME_ATTEMPTS, rename))
        .inspect_err(|_| remove_leftover(&tmp))
}

/// Load and parse JSON from `path` in `data_dir`, treating any read error the same as "no data yet".
///
/// For the caches only: a caller that saves the file again must use [`load_json_checked`], or a
/// passing lock would turn into an overwritten file.
pub(crate) fn load_json<T: serde::de::DeserializeOwned>(data_dir: &Path, path: &Path) -> Loaded<T> {
    match load_json_checked(data_dir, path) {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "failed to read file, treating as missing");
            Loaded::Missing
        }
    }
}

/// Load and parse JSON from `path` in `data_dir`, distinguishing a missing file from a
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
/// - Returns [`StoreError::NotUnderstood`] when the file is whole but this version does not know what it holds.
/// - Returns [`StoreError::Read`] when the file exists but cannot be read; a missing file is `Ok(Loaded::Missing)` and corrupt JSON is `Ok(Loaded::Corrupt { .. })` after a backup attempt.
pub(crate) fn load_json_checked<T: serde::de::DeserializeOwned>(
    data_dir: &Path,
    path: &Path,
) -> Result<Loaded<T>, StoreError> {
    let Some(contents) = read(path)? else {
        return Ok(Loaded::Missing);
    };
    Ok(match parse(path, &contents)? {
        Ok(v) => Loaded::Found(v),
        Err(e) => Loaded::Corrupt(back_up_corrupt(data_dir, path, &contents, &e)),
    })
}

/// What the file at `path` with these `contents` holds; the inner error is that of a damaged file.
///
/// # Errors
///
/// - Returns [`StoreError::NotUnderstood`] when the file is whole but this version does not know what it holds: a later version on another computer can have written it, so it must stay.
pub(crate) fn parse<T: serde::de::DeserializeOwned>(
    path: &Path,
    contents: &str,
) -> Result<serde_json::Result<T>, StoreError> {
    let parsed = serde_json::from_str(contents);
    if let Err(e) = &parsed
        && serde_json::from_str::<serde::de::IgnoredAny>(contents).is_ok()
    {
        tracing::warn!(
            path = %path.display(),
            line = e.line(),
            column = e.column(),
            "the file holds something this version does not know, leaving it as it is"
        );
        return Err(StoreError::NotUnderstood {
            path: path.to_path_buf(),
        });
    }
    Ok(parsed)
}

/// The text of the file at `path`, `None` when there is no file.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when the file exists but cannot be read.
pub(crate) fn read(path: &Path) -> Result<Option<String>, StoreError> {
    match std::fs::read_to_string(path) {
        Ok(contents) => Ok(Some(contents)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StoreError::Read {
            path: path.to_path_buf(),
            source,
        }),
    }
}

/// What a backup of a damaged file is called after its name.
pub(crate) const CORRUPT: &str = "corrupt";

/// Keeps a copy of the file at `path` with these `contents` before they are replaced, and returns
/// it: `x.json.` and `kind`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] when the copy cannot be made.
pub(crate) fn keep_copy(path: &Path, contents: &[u8], kind: &str) -> Result<PathBuf, StoreError> {
    back_up(path, contents, kind).map_err(|source| StoreError::Write {
        path: path.to_path_buf(),
        source,
    })
}

/// Renames `aside`, an earlier file of `path`, to the first free name of a copy, and returns it.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] when it cannot be renamed or no name is free; it stays then.
pub(crate) fn keep_as_copy(aside: &Path, path: &Path, kind: &str) -> Result<PathBuf, StoreError> {
    let is_taken = |e: &std::io::Error| e.kind() == std::io::ErrorKind::AlreadyExists;
    let mut result = Err(std::io::ErrorKind::AlreadyExists.into());
    for n in 1..=MAX_BACKUPS {
        let copy = backup_path(path, kind, n);
        result = rename_new(aside, &copy).map(|()| copy);
        if !result.as_ref().is_err_and(is_taken) {
            break;
        }
    }
    result.map_err(|source| StoreError::Write {
        path: path.to_path_buf(),
        source,
    })
}

/// Keeps a copy of the file at `path` in `data_dir`, whose `contents` failed to parse with `cause`.
/// The log gets the kind and position of the error only: its text can quote the file.
pub(crate) fn back_up_corrupt(
    data_dir: &Path,
    path: &Path,
    contents: &str,
    cause: &serde_json::Error,
) -> CorruptFile {
    let kept = schema::check(data_dir).and_then(|()| keep_copy(path, contents.as_bytes(), CORRUPT));
    let backup = match kept {
        Ok(backup) => Some(backup),
        Err(e) => {
            tracing::warn!(path = %path.display(), error = %e, "failed to back up corrupt file");
            None
        }
    };
    tracing::warn!(
        path = %path.display(),
        backup = ?backup.as_deref().map(Path::display),
        category = ?cause.classify(),
        line = cause.line(),
        column = cause.column(),
        "corrupt JSON, falling back to defaults"
    );
    CorruptFile {
        file: path.to_path_buf(),
        backup,
    }
}

/// The name of backup `n` (from 1) of `path`: `x.json.corrupt`, `x.json.corrupt-2`, ... for the
/// `kind` "corrupt".
fn backup_path(path: &Path, kind: &str, n: usize) -> PathBuf {
    match n {
        1 => path.with_extension(format!("json.{kind}")),
        n => path.with_extension(format!("json.{kind}-{n}")),
    }
}

/// Writes `contents` to a backup of `path` that does not replace an earlier one, and returns it.
/// The same contents are kept once. Of [`MAX_BACKUPS`] backups the first stays, the oldest of
/// the others makes room.
fn back_up(path: &Path, contents: &[u8], kind: &str) -> std::io::Result<PathBuf> {
    let mut free = None;
    let mut oldest: Option<(std::time::SystemTime, PathBuf)> = None;
    for n in 1..=MAX_BACKUPS {
        let candidate = backup_path(path, kind, n);
        match std::fs::read(&candidate) {
            Ok(kept) if kept == contents => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                free.get_or_insert(candidate);
            }
            Ok(_) if n > 1 => {
                let modified = std::fs::metadata(&candidate)?.modified()?;
                if oldest.as_ref().is_none_or(|(at, _)| modified < *at) {
                    oldest = Some((modified, candidate));
                }
            }
            // The first backup, and anything that is not a readable file, stays where it is.
            Ok(_) | Err(_) => {}
        }
    }
    let target = match (free, oldest) {
        (Some(free), _) => free,
        (None, Some((_, oldest))) => {
            std::fs::remove_file(&oldest)?;
            oldest
        }
        (None, None) => return Err(std::io::ErrorKind::AlreadyExists.into()),
    };
    write_new(&target, contents)?;
    Ok(target)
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

    /// A crash can leave the test file, and a later process can get the same number.
    #[test]
    fn a_left_test_file_is_in_nobodys_way() {
        let dir = tempfile::tempdir().unwrap();
        let left = format!("write-test.{}.tmp", std::process::id());
        std::fs::write(dir.path().join(left), "").unwrap();
        check_writable(dir.path()).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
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
        let result: Loaded<Dummy> = load_json(dir.path(), &dir.path().join("missing.json"));
        assert_eq!(result, Loaded::Missing);
    }

    #[test]
    fn load_json_parses_valid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::write(&path, r#"{"value":7}"#).unwrap();
        assert_eq!(
            load_json(dir.path(), &path),
            Loaded::Found(Dummy { value: 7 })
        );
    }

    #[test]
    fn load_json_corrupt_returns_none_and_creates_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::write(&path, b"this is not json").unwrap();

        let backup = path.with_extension("json.corrupt");
        let result: Loaded<Dummy> = load_json(dir.path(), &path);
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
    fn corrupt_file_without_working_backup_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        std::fs::write(&path, b"this is not json").unwrap();
        // Directories where the backups should go leave no place for one.
        for n in 1..=MAX_BACKUPS {
            std::fs::create_dir(backup_path(&path, CORRUPT, n)).unwrap();
        }

        let result: Loaded<Dummy> = load_json(dir.path(), &path);
        let Loaded::Corrupt(corrupt) = result else {
            panic!("expected a corrupt report");
        };
        assert_eq!(corrupt.file, path);
        assert_eq!(corrupt.backup, None);
        assert_eq!(
            problem_banner(&[corrupt.into()]),
            Some(format!(
                "Some saved data could not be read and was reset. Backups: {} (no backup)",
                path.display()
            ))
        );
    }

    #[test]
    fn banner_is_none_without_corrupt_files() {
        assert_eq!(problem_banner(&[]), None);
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
            problem_banner(&[one.into(), two.into()]).as_deref(),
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
        let err = load_json_checked::<Dummy>(dir.path(), &path).unwrap_err();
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

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.json");
        std::fs::create_dir(&path).unwrap();
        atomic_write(&path, "{}").unwrap_err();
        assert_eq!(names(dir.path()), ["x.json"]);
    }

    #[test]
    fn a_denied_rename_is_tried_again_and_other_errors_are_final() {
        use std::io::ErrorKind::{NotFound, PermissionDenied};
        let run = |errors: &[std::io::ErrorKind]| {
            let mut errors = errors.iter();
            let result = retry_denied(3, || errors.next().map_or(Ok(()), |&e| Err(e.into())));
            (result.map_err(|e| e.kind()), errors.len())
        };
        assert_eq!(run(&[PermissionDenied, PermissionDenied]), (Ok(()), 0));
        assert_eq!(run(&[PermissionDenied; 4]), (Err(PermissionDenied), 1));
        assert_eq!(run(&[NotFound, NotFound]), (Err(NotFound), 1));
    }

    #[test]
    fn every_damaged_version_is_kept_once_up_to_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.json");
        let damage = |text: &str| {
            std::fs::write(&path, text).unwrap();
            let Loaded::Corrupt(corrupt) = load_json::<Dummy>(dir.path(), &path) else {
                panic!("expected a corrupt report");
            };
            std::fs::read_to_string(corrupt.backup.unwrap()).unwrap()
        };
        assert_eq!(damage("first"), "first");
        assert_eq!(damage(""), "");
        assert_eq!(damage("first"), "first");
        assert_eq!(names(dir.path()).len(), 3);
        for n in 0..2 * MAX_BACKUPS {
            let text = format!("later {n}");
            assert_eq!(damage(&text), text);
        }
        assert_eq!(names(dir.path()).len(), 1 + MAX_BACKUPS);
        assert_eq!(
            std::fs::read_to_string(dir.path().join("x.json.corrupt")).unwrap(),
            "first"
        );
    }

    #[test]
    fn an_unreadable_file_is_named_in_the_banner() {
        let problem = LoadProblem::Unreadable(StoreError::Read {
            path: PathBuf::from("/d/team_settings.json"),
            source: std::io::Error::other("locked"),
        });
        assert_eq!(
            problem_banner(&[problem]).as_deref(),
            Some(
                "team_settings.json could not be read (locked). Its data is not shown, and the file is left as it is."
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn new_files_and_folders_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("a").join("b");
        create_dir(&folder).unwrap();
        let file = folder.join("x.json");
        atomic_write(&file, "damaged").unwrap();
        let Loaded::Corrupt(corrupt) = load_json::<Dummy>(dir.path(), &file) else {
            panic!("expected a corrupt report");
        };
        let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(folder.parent().unwrap()), 0o700);
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&corrupt.backup.unwrap()), 0o600);
    }
}
