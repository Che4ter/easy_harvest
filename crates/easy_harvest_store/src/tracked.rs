//! The one way a store is loaded and saved: a save reads the file again and applies only what
//! this session changed (`merge.rs`).

use std::ops::{Deref, DerefMut};
use std::path::Path;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::StoreError;
use super::io::{self, CorruptFile, LoadProblem};
use super::merge::merge;
use easy_harvest_core::time::Date;

/// A store kept in one JSON file of the data folder.
pub trait Stored: Serialize + DeserializeOwned + Default {
    /// The file's name in the data folder.
    const FILE_NAME: &'static str;

    /// The store read from the format of an older version, if `text` is in one; `today` is the
    /// day the store was loaded.
    fn from_old_format(_text: &str, _today: Option<Date>) -> Option<Self> {
        None
    }
}

/// A store together with what its file held when this session last read or wrote it.
///
/// Dereferences to the store. A file that was missing or could not be read counts as an empty
/// store, so a change made on top of that is still applied to what the file really holds.
#[derive(Debug, Clone)]
pub struct Tracked<T> {
    value: T,
    seen: Seen,
    today: Option<Date>,
}

/// What a file held when this session last read or wrote it.
#[derive(Debug, Clone, Default)]
pub struct Seen(Value);

impl Seen {
    /// The state in which `value` is what the file holds; a value that is no JSON counts as
    /// nothing, and its save then reports the error.
    pub(crate) fn of<T: Serialize>(value: &T) -> Self {
        Self(serde_json::to_value(value).unwrap_or_default())
    }
}

impl<T> Deref for Tracked<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.value
    }
}

impl<T> DerefMut for Tracked<T> {
    fn deref_mut(&mut self) -> &mut T {
        &mut self.value
    }
}

/// The empty store.
impl<T: Stored> Default for Tracked<T> {
    fn default() -> Self {
        Self::from(T::default())
    }
}

/// A store that is not in any file yet: its first save adds all of it.
impl<T: Stored> From<T> for Tracked<T> {
    fn from(value: T) -> Self {
        Self {
            value,
            seen: Seen::of(&T::default()),
            today: None,
        }
    }
}

impl<T: Stored> Tracked<T> {
    /// Load the store from its file in `data_dir`, or the empty store when the file is missing
    /// or cannot be used; the second value says why it cannot.
    pub(crate) fn load(data_dir: &Path, today: Option<Date>) -> (Self, Option<LoadProblem>) {
        let empty = Self {
            today,
            ..Self::default()
        };
        match Self::load_existing(data_dir, today) {
            Ok(found) => (found.unwrap_or(empty), None),
            Err(problem) => (empty, Some(problem)),
        }
    }

    /// Load the store from its file in `data_dir`, `None` when there is no file.
    ///
    /// # Errors
    ///
    /// - Returns the [`LoadProblem`] when the file exists but cannot be used.
    pub(crate) fn load_existing(
        data_dir: &Path,
        today: Option<Date>,
    ) -> Result<Option<Self>, LoadProblem> {
        let path = data_dir.join(T::FILE_NAME);
        match read_file(&path, |text| T::from_old_format(text, today)) {
            Ok(File::Missing) => Ok(None),
            Ok(File::Found(_, value)) => Ok(Some(Self {
                seen: Seen::of(&value),
                value,
                today,
            })),
            Ok(File::Corrupt(corrupt)) => Err(LoadProblem::Corrupt(corrupt)),
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "failed to read file, showing no data");
                Err(LoadProblem::Unreadable(e))
            }
        }
    }

    /// Take over what other sessions wrote into the store's file in `data_dir`, without writing
    /// it. Changes of this session that are not saved yet stay.
    ///
    /// # Errors
    ///
    /// - Returns [`NotTakenOver`] when the file is missing or cannot be used; the store stays as
    ///   it is and no backup is made.
    pub fn take_over(&mut self, data_dir: &Path) -> Result<(), NotTakenOver> {
        let path = data_dir.join(T::FILE_NAME);
        (self.value, self.seen) = read_changes(&path, &self.seen, &self.value)?;
        Ok(())
    }

    /// Save this session's changes to the store's file in `data_dir`. Afterwards the store also
    /// holds what another session wrote there meanwhile. Returns the report of a file that
    /// was corrupt; the store then replaced it.
    ///
    /// # Errors
    ///
    /// Nothing is written and the store stays as it is:
    ///
    /// - [`StoreError::FolderMissing`] when `data_dir` does not exist.
    /// - [`StoreError::Read`] when the file exists but cannot be read.
    /// - [`StoreError::NoBackup`] when the file is corrupt and could not be backed up.
    /// - [`StoreError::Write`] or [`StoreError::Serialize`] when the write failed.
    pub fn save(&mut self, data_dir: &Path) -> Result<Option<CorruptFile>, StoreError> {
        let path = data_dir.join(T::FILE_NAME);
        let old_format = |text: &str| T::from_old_format(text, self.today);
        let (value, corrupt) = write_changes(&path, &self.seen, &self.value, old_format)?;
        self.seen = Seen::of(&value);
        self.value = value;
        Ok(corrupt)
    }
}

/// Why nothing was taken over from a file. It may be on its way from another computer.
#[derive(Debug, thiserror::Error)]
pub enum NotTakenOver {
    /// There is no file.
    #[error("the file is missing")]
    Missing,
    /// The file exists but cannot be read.
    #[error(transparent)]
    Unreadable(#[from] StoreError),
    /// The file does not hold the store. The cause can quote the file, so the text leaves it out.
    #[error("the file is damaged")]
    Damaged(#[from] serde_json::Error),
}

/// Reads the file at `path` and applies the changes from `seen` to `mine` to it, without writing
/// it. Returns the result and what the file holds.
pub(crate) fn read_changes<T: Serialize + DeserializeOwned>(
    path: &Path,
    seen: &Seen,
    mine: &T,
) -> Result<(T, Seen), NotTakenOver> {
    let text = io::read(path)?.ok_or(NotTakenOver::Missing)?;
    let raw = serde_json::from_str::<Value>(&text)?;
    let theirs = Seen::of(&serde_json::from_str::<T>(&text)?);
    let mine = serde_json::to_value(mine)?;
    let value = serde_json::from_value(merge(&seen.0, &mine, raw))?;
    Ok((value, theirs))
}

/// A store's file as read just now.
enum File<T> {
    Missing,
    /// The file as it is there, and as the store.
    Found(Value, T),
    Corrupt(CorruptFile),
}

fn read_file<T: Serialize + DeserializeOwned>(
    path: &Path,
    old_format: impl Fn(&str) -> Option<T>,
) -> Result<File<T>, StoreError> {
    let Some(text) = io::read(path)? else {
        return Ok(File::Missing);
    };
    let parsed = serde_json::from_str::<Value>(&text)
        .and_then(|raw| serde_json::from_str(&text).map(|value| File::Found(raw, value)));
    Ok(match parsed {
        Ok(found) => found,
        Err(e) => match old_format(&text) {
            Some(value) => File::Found(serde_json::to_value(&value).unwrap_or_default(), value),
            None => File::Corrupt(io::back_up_corrupt(path, &text, &e)),
        },
    })
}

/// Applies the changes from `seen` to `mine` to the file at `path` and writes it, unless the
/// file holds them already. Returns what it holds now.
pub(crate) fn write_changes<T: Serialize + DeserializeOwned>(
    path: &Path,
    seen: &Seen,
    mine: &T,
    old_format: impl Fn(&str) -> Option<T>,
) -> Result<(T, Option<CorruptFile>), StoreError> {
    let folder = path.parent().unwrap_or(path);
    if !folder.is_dir() {
        return Err(StoreError::FolderMissing {
            path: folder.to_path_buf(),
        });
    }
    let serialize = |source| StoreError::Serialize {
        path: path.to_path_buf(),
        source,
    };
    let (text, corrupt) = match read_file(path, old_format)? {
        File::Missing => (io::to_json(path, mine)?, None),
        File::Corrupt(corrupt) if corrupt.backup.is_none() => {
            return Err(StoreError::NoBackup {
                path: path.to_path_buf(),
            });
        }
        File::Corrupt(corrupt) => (io::to_json(path, mine)?, Some(corrupt)),
        File::Found(theirs, _) => {
            let mine = serde_json::to_value(mine).map_err(serialize)?;
            (io::to_json(path, &merge(&seen.0, &mine, theirs))?, None)
        }
    };
    // Parsed before the write: what is written can be loaded.
    let value = serde_json::from_str(&text).map_err(serialize)?;
    if !std::fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
        io::atomic_write(path, &text)?;
    }
    Ok((value, corrupt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::state::overtime_adjustments::{
        OvertimeAdjustment, OvertimeAdjustmentStore,
    };

    type Store = Tracked<OvertimeAdjustmentStore>;

    fn load(dir: &Path) -> Store {
        Store::load(dir, None).0
    }

    fn add(store: &mut Store, reason: &str) {
        let id = store.next_id;
        store.next_id += 1;
        store.adjustments_for_mut(2025).push(OvertimeAdjustment {
            id,
            date: "2025-01-10".into(),
            hours: 1.0,
            reason: reason.into(),
        });
    }

    fn reasons(store: &Store) -> Vec<(u64, &str)> {
        store
            .adjustments_for(2025)
            .iter()
            .map(|a| (a.id, a.reason.as_str()))
            .collect()
    }

    #[test]
    fn two_sessions_keep_each_others_changes() {
        let dir = tempfile::tempdir().unwrap();
        let (mut a, mut b) = (load(dir.path()), load(dir.path()));
        add(&mut a, "a");
        a.save(dir.path()).unwrap();
        add(&mut b, "b");
        b.save(dir.path()).unwrap();
        assert_eq!(reasons(&b), [(0, "a"), (1, "b")]);
        assert_eq!(reasons(&load(dir.path())), [(0, "a"), (1, "b")]);

        b.adjustments_for_mut(2025).retain(|x| x.id != 0);
        b.save(dir.path()).unwrap();
        add(&mut a, "a2");
        a.save(dir.path()).unwrap();
        assert_eq!(reasons(&load(dir.path())), [(1, "b"), (2, "a2")]);
    }

    #[test]
    fn taking_over_reads_the_others_changes_keeps_the_own_ones_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(OvertimeAdjustmentStore::FILE_NAME);
        let (mut a, mut b) = (load(dir.path()), load(dir.path()));
        add(&mut a, "a");
        a.save(dir.path()).unwrap();
        b.take_over(dir.path()).unwrap();
        assert_eq!(reasons(&b), [(0, "a")]);

        add(&mut b, "b");
        a.adjustments_for_mut(2025).clear();
        a.save(dir.path()).unwrap();
        let written = std::fs::read(&path).unwrap();
        b.take_over(dir.path()).unwrap();
        assert_eq!(reasons(&b), [(1, "b")]);
        assert_eq!(std::fs::read(&path).unwrap(), written);
        b.save(dir.path()).unwrap();
        assert_eq!(reasons(&load(dir.path())), [(1, "b")]);

        // The last bytes are no text, like a file that is locked or not downloaded yet.
        for unusable in [Some(&b"{\"next_id\": 7, \"ye"[..]), Some(&[0xff]), None] {
            match unusable {
                Some(bytes) => std::fs::write(&path, bytes).unwrap(),
                None => std::fs::remove_file(&path).unwrap(),
            }
            let problem = b.take_over(dir.path()).unwrap_err();
            let is_expected = match unusable {
                Some([0xff]) => matches!(problem, NotTakenOver::Unreadable(_)),
                Some(_) => matches!(problem, NotTakenOver::Damaged(_)),
                None => matches!(problem, NotTakenOver::Missing),
            };
            assert!(is_expected, "{problem:?}");
            assert_eq!(reasons(&b), [(1, "b")], "{unusable:?}");
        }
        let files = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(files, 0, "no backup, no new file");
    }

    /// Bytes that are no text give the same error as a locked or not yet downloaded file.
    #[test]
    fn a_file_that_cannot_be_read_is_reported_and_never_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(OvertimeAdjustmentStore::FILE_NAME);
        std::fs::write(&path, [0xff, 0xfe]).unwrap();
        let (mut store, problem) = Store::load(dir.path(), None);
        assert!(matches!(problem, Some(LoadProblem::Unreadable(_))));
        add(&mut store, "mine");
        let err = store.save(dir.path()).unwrap_err();
        assert!(matches!(err, StoreError::Read { .. }));
        assert_eq!(std::fs::read(&path).unwrap(), [0xff, 0xfe]);

        // Once it can be read, the change is added to what it holds.
        let mut other = Store::from(OvertimeAdjustmentStore::default());
        add(&mut other, "real");
        std::fs::write(&path, serde_json::to_string(&*other).unwrap()).unwrap();
        store.save(dir.path()).unwrap();
        assert_eq!(reasons(&load(dir.path())), [(0, "real"), (1, "mine")]);
    }

    #[test]
    fn a_missing_folder_is_not_created() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("gone");
        let mut store = load(&gone);
        add(&mut store, "mine");
        let err = store.save(&gone).unwrap_err();
        assert!(matches!(err, StoreError::FolderMissing { .. }));
        assert!(!gone.exists());
    }

    #[test]
    fn a_corrupt_file_is_replaced_only_after_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(OvertimeAdjustmentStore::FILE_NAME);
        let mut store = load(dir.path());
        add(&mut store, "mine");
        store.save(dir.path()).unwrap();
        std::fs::write(&path, "damaged").unwrap();
        // Nothing can be created under the backup names.
        for n in 1..=io::MAX_BACKUPS {
            let suffix = if n == 1 {
                String::new()
            } else {
                format!("-{n}")
            };
            std::fs::create_dir(path.with_extension(format!("json.corrupt{suffix}"))).unwrap();
        }
        let err = store.save(dir.path()).unwrap_err();
        assert!(matches!(err, StoreError::NoBackup { .. }));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "damaged");

        std::fs::remove_dir(path.with_extension("json.corrupt")).unwrap();
        let report = store.save(dir.path()).unwrap().unwrap();
        assert_eq!(
            std::fs::read_to_string(report.backup.unwrap()).unwrap(),
            "damaged"
        );
        assert_eq!(reasons(&load(dir.path())), [(0, "mine")]);
    }

    #[test]
    fn a_field_of_a_newer_version_survives_a_save() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(OvertimeAdjustmentStore::FILE_NAME);
        std::fs::write(&path, r#"{"next_id": 0, "years": {}, "from_v9": [1]}"#).unwrap();
        let mut store = load(dir.path());
        add(&mut store, "mine");
        store.save(dir.path()).unwrap();
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["from_v9"], serde_json::json!([1]));
        assert_eq!(reasons(&load(dir.path())), [(0, "mine")]);
    }
}
