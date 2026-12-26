//! The one way a store is loaded and saved: a save reads the file again and applies only what
//! this session changed (`merge.rs`).

use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::time::Instant;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use super::file_mark::FileMark;
use super::io::{self, CorruptFile, LoadProblem};
use super::merge::{keep_known_records, merge};
use super::{StoreError, schema};

/// A store kept in one JSON file of the data folder.
pub trait Stored: Serialize + DeserializeOwned + Default {
    /// The file's name in the data folder.
    const FILE_NAME: &'static str;
}

/// A store together with what its file held when this session last read or wrote it.
///
/// Dereferences to the store. A file that was missing or could not be read counts as an empty
/// store, so a change made on top of that is still applied to what the file really holds.
#[derive(Debug, Clone)]
pub struct Tracked<T> {
    value: T,
    seen: Seen,
}

/// What a file held when this session last read or wrote it.
#[derive(Debug, Clone, Default)]
pub struct Seen {
    value: Value,
    file: FileMark,
}

impl Seen {
    /// The state before a file was seen, in which `value` counts as saved; a value that is no JSON
    /// counts as nothing, and its save then reports the error.
    pub(crate) fn without_file<T: Serialize>(value: &T) -> Self {
        Self {
            value: serde_json::to_value(value).unwrap_or_default(),
            file: FileMark::default(),
        }
    }

    /// The state in which the file was just seen to hold `value`.
    pub(crate) fn in_file<T: Serialize>(value: &T) -> Self {
        Self {
            file: FileMark::seen(),
            ..Self::without_file(value)
        }
    }

    /// From now on it is about a file in another folder, which may not be there yet.
    pub fn forget_file(&mut self) {
        self.file = FileMark::default();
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
            seen: Seen::without_file(&T::default()),
        }
    }
}

impl<T: Stored> Tracked<T> {
    /// Load the store from its file in `data_dir`, or the empty store when the file is missing
    /// or cannot be used; the second value says why it cannot.
    pub fn load(data_dir: &Path) -> (Self, Option<LoadProblem>) {
        Self::or_empty(Self::load_existing(data_dir))
    }

    /// [`Self::load`] in a session that has read the file before: when it is missing now, it may only
    /// be away for a moment, so the store stays as it is.
    pub fn read_again(self, data_dir: &Path) -> (Self, Option<LoadProblem>) {
        match Self::load_existing(data_dir) {
            Ok(None) if self.seen.file.is_seen() => (self, None),
            loaded => Self::or_empty(loaded),
        }
    }

    fn or_empty(loaded: Result<Option<Self>, LoadProblem>) -> (Self, Option<LoadProblem>) {
        match loaded {
            Ok(found) => (found.unwrap_or_default(), None),
            Err(problem) => {
                let value = T::default();
                let seen = match problem {
                    LoadProblem::Corrupt(_) => Seen::without_file(&value),
                    LoadProblem::Unreadable(_) => Seen::in_file(&value),
                };
                (Self { value, seen }, Some(problem))
            }
        }
    }

    /// Load the store from its file in `data_dir`, `None` when there is no file.
    ///
    /// # Errors
    ///
    /// - Returns the [`LoadProblem`] when the file exists but cannot be used.
    pub(crate) fn load_existing(data_dir: &Path) -> Result<Option<Self>, LoadProblem> {
        let path = data_dir.join(T::FILE_NAME);
        match read_file::<T>(data_dir, &path) {
            Ok(File::Missing) => Ok(None),
            Ok(File::Found(_, _, value)) => Ok(Some(Self {
                seen: Seen::in_file(&value),
                value,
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

    /// [`Self::take_over`] of a store that counts as empty without its file: once that is gone,
    /// nothing that was in it counts, and no later save writes it back.
    ///
    /// # Errors
    ///
    /// - As [`Self::take_over`]; [`NotTakenOver::Missing`] only when the whole folder is missing.
    pub fn take_over_or_empty(&mut self, data_dir: &Path) -> Result<(), NotTakenOver> {
        match self.take_over(data_dir) {
            Err(NotTakenOver::Missing) if data_dir.is_dir() => {
                self.value = T::default();
                // What is known of the file stays: a save waits for it for a while.
                self.seen.value = Seen::without_file(&self.value).value;
                Ok(())
            }
            read => read,
        }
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
    /// - [`StoreError::NewerFolder`] when `data_dir` has files of a newer version.
    /// - [`StoreError::Read`] when the file, or the number of the folder, exists but cannot be read.
    /// - [`StoreError::NotUnderstood`] when the file is whole but a later version wrote it.
    /// - [`StoreError::Missing`] when the file was there earlier in this session and is missing for
    ///   less than [`super::MISSING_WAIT`]: it may come back with changes of another computer.
    /// - [`StoreError::NoBackup`] when the file is corrupt and could not be backed up.
    /// - [`StoreError::Write`] or [`StoreError::Serialize`] when the write failed.
    pub fn save(&mut self, data_dir: &Path) -> Result<Option<CorruptFile>, StoreError> {
        let (corrupt, _) = self.save_for_now(data_dir)?;
        Ok(corrupt)
    }

    /// [`Self::save`] as the first of two saves that belong together: the second value takes it
    /// back when the other one fails.
    ///
    /// # Errors
    ///
    /// As [`Self::save`].
    pub fn save_for_now(
        &mut self,
        data_dir: &Path,
    ) -> Result<(Option<CorruptFile>, Replaced<T>), StoreError> {
        let path = data_dir.join(T::FILE_NAME);
        let written = write_changes(data_dir, &path, &self.seen, &self.value)?;
        self.seen = Seen::in_file(&written.value);
        self.value = written.value;
        Ok((written.corrupt, written.replaced))
    }

    /// Takes back what the save changed that `replaced` is of. What the save had found in the file
    /// stays, and so does what another session wrote since.
    ///
    /// # Errors
    ///
    /// As [`Self::save`]; the store stays as it is.
    pub fn take_back(
        &mut self,
        data_dir: &Path,
        replaced: Replaced<T>,
    ) -> Result<Option<CorruptFile>, StoreError> {
        let path = data_dir.join(T::FILE_NAME);
        // Without the rules for two sessions, which can keep a result that was changed here.
        if io::read(&path)?.as_ref() == Some(&replaced.by) {
            schema::write_file(data_dir, &path, &replaced.text)?;
            self.seen = Seen::in_file(&replaced.value);
            self.value = replaced.value;
            return Ok(None);
        }
        // Not against `self.seen`: this session may have read or written the file since.
        let saved = serde_json::from_str::<T>(&replaced.by).map_err(|source| {
            let path = path.clone();
            StoreError::Serialize { path, source }
        })?;
        let written = write_changes(data_dir, &path, &Seen::in_file(&saved), &replaced.value)?;
        self.seen = Seen::in_file(&written.value);
        self.value = written.value;
        Ok(written.corrupt)
    }
}

/// What a save replaced: the file as it was just before, with what other sessions had written.
#[derive(Debug)]
pub struct Replaced<T> {
    text: String,
    value: T,
    /// The text the save wrote.
    by: String,
}

impl<T> Replaced<T> {
    /// What the file held just before the save.
    pub const fn value(&self) -> &T {
        &self.value
    }
}

/// Why nothing was taken over from a file. It may be on its way from another computer.
#[derive(Debug, thiserror::Error)]
pub enum NotTakenOver {
    /// There is no file.
    #[error("the file is missing")]
    Missing,
    /// The file exists but cannot be read, or this version does not understand it.
    #[error(transparent)]
    Unreadable(#[from] StoreError),
    /// The file does not hold the store. The cause can quote the file, so the text leaves it out.
    #[error("the file is damaged")]
    Damaged(#[from] serde_json::Error),
}

/// Reads the file at `path` and applies the changes from `seen` to `mine` to it, without writing
/// it. Returns the result and what counts as seen now: what the file holds, and the records of
/// [`keep_known_records`].
pub(crate) fn read_changes<T: Serialize + DeserializeOwned>(
    path: &Path,
    seen: &Seen,
    mine: &T,
) -> Result<(T, Seen), NotTakenOver> {
    let text = io::read(path)?.ok_or(NotTakenOver::Missing)?;
    let mut theirs = Seen::in_file(&io::parse::<T>(path, &text)??);
    let raw = serde_json::from_str::<Value>(&text)?;
    let mine = serde_json::to_value(mine)?;
    keep_known_records(&seen.value, &mine, &mut theirs.value);
    let value = serde_json::from_value(merge(&seen.value, &mine, raw))?;
    Ok((value, theirs))
}

/// A store's file as read just now.
enum File<T> {
    Missing,
    /// The text of the file, and what it is as JSON and as the store.
    Found(String, Value, T),
    Corrupt(CorruptFile),
}

/// Reads the file `path` in `data_dir`; of a damaged one a copy is kept.
fn read_file<T: DeserializeOwned>(data_dir: &Path, path: &Path) -> Result<File<T>, StoreError> {
    let Some(text) = io::read(path)? else {
        return Ok(File::Missing);
    };
    let parsed = io::parse::<T>(path, &text)?
        .and_then(|value| serde_json::from_str::<Value>(&text).map(|raw| (raw, value)));
    Ok(match parsed {
        Ok((raw, value)) => File::Found(text, raw, value),
        Err(e) => File::Corrupt(io::back_up_corrupt(data_dir, path, &text, &e)),
    })
}

/// What a save did.
pub(crate) struct Written<T> {
    /// What the file holds now.
    pub(crate) value: T,
    /// The report of a damaged file the save replaced.
    pub(crate) corrupt: Option<CorruptFile>,
    pub(crate) replaced: Replaced<T>,
}

/// Applies the changes from `seen` to `mine` to the file `path` in `data_dir` and writes it, unless the
/// file holds them already.
pub(crate) fn write_changes<T: Serialize + DeserializeOwned>(
    data_dir: &Path,
    path: &Path,
    seen: &Seen,
    mine: &T,
) -> Result<Written<T>, StoreError> {
    if !data_dir.is_dir() {
        return Err(StoreError::FolderMissing {
            path: data_dir.to_path_buf(),
        });
    }
    // Before the file is looked at: a newer version can have changed what it holds, and that is
    // the reason to tell.
    schema::check(data_dir)?;
    let serialize = |source| StoreError::Serialize {
        path: path.to_path_buf(),
        source,
    };
    // A file that cannot be used goes back to what this session last knew of it.
    let known = || -> Result<_, StoreError> {
        let value = serde_json::from_value::<T>(seen.value.clone()).map_err(serialize)?;
        Ok((io::to_json(path, &value)?, value))
    };
    let file = read_file::<T>(data_dir, path)?;
    if !matches!(file, File::Missing) {
        seen.file.found();
    }
    let (by, corrupt, (text, value)) = match file {
        File::Missing => {
            seen.file.may_start_anew(path, Instant::now())?;
            (io::to_json(path, mine)?, None, known()?)
        }
        File::Corrupt(corrupt) if corrupt.backup.is_none() => {
            return Err(StoreError::NoBackup {
                path: path.to_path_buf(),
            });
        }
        File::Corrupt(corrupt) => (io::to_json(path, mine)?, Some(corrupt), known()?),
        File::Found(text, theirs, value) => {
            let mine = serde_json::to_value(mine).map_err(serialize)?;
            let merged = io::to_json(path, &merge(&seen.value, &mine, theirs))?;
            (merged, None, (text, value))
        }
    };
    let replaced = Replaced { text, value, by };
    // Parsed before the write: what is written can be loaded.
    let value = serde_json::from_str(&replaced.by).map_err(serialize)?;
    if !std::fs::read(path).is_ok_and(|old| old == replaced.by.as_bytes()) {
        schema::write_file(data_dir, path, &replaced.by)?;
    }
    Ok(Written {
        value,
        corrupt,
        replaced,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::state::overtime_adjustments::{
        OvertimeAdjustment, OvertimeAdjustmentStore,
    };

    type Store = Tracked<OvertimeAdjustmentStore>;

    fn load(dir: &Path) -> Store {
        Store::load(dir).0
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

    /// The sync tool took it away, or somebody deleted it.
    #[test]
    fn a_store_whose_file_is_gone_is_empty_and_a_save_brings_nothing_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(OvertimeAdjustmentStore::FILE_NAME);
        let mut store = load(dir.path());
        add(&mut store, "gone");
        store.save(dir.path()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        store.take_over_or_empty(dir.path()).unwrap();
        assert_eq!(reasons(&store), []);

        add(&mut store, "new");
        // It can still come back, and then both count.
        store.clone().save(dir.path()).unwrap_err();
        let mut late = store.clone();
        std::fs::write(&path, bytes).unwrap();
        late.save(dir.path()).unwrap();
        let mut both = reasons(&late);
        both.sort_by_key(|(_, reason)| *reason);
        assert_eq!(both.len(), 2);
        assert_eq!([both[0].1, both[1].1], ["gone", "new"]);

        // It did not come back.
        std::fs::remove_file(&path).unwrap();
        store.seen.file = FileMark::default();
        store.save(dir.path()).unwrap();
        assert_eq!(reasons(&load(dir.path())), [(0, "new")]);
    }

    #[test]
    fn a_store_stays_while_its_folder_is_away_or_its_file_is_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = load(dir.path());
        add(&mut store, "kept");
        store.save(dir.path()).unwrap();
        let away = dir.path().join("away");
        let missing = store.take_over_or_empty(&away).unwrap_err();
        assert!(matches!(missing, NotTakenOver::Missing), "{missing:?}");
        std::fs::write(dir.path().join(OvertimeAdjustmentStore::FILE_NAME), "{").unwrap();
        let damaged = store.take_over_or_empty(dir.path()).unwrap_err();
        assert!(matches!(damaged, NotTakenOver::Damaged(_)), "{damaged:?}");
        assert_eq!(reasons(&store), [(0, "kept")]);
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
        let (mut store, problem) = Store::load(dir.path());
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

    /// The first of two saves is taken back: what others wrote before it or since stays.
    #[test]
    fn what_a_save_changed_is_taken_back_without_the_changes_of_others() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(OvertimeAdjustmentStore::FILE_NAME);
        std::fs::write(&path, r#"{"next_id": 0, "years": {}, "from_v9": [1]}"#).unwrap();
        let (mut here, mut there) = (load(dir.path()), load(dir.path()));
        add(&mut there, "before");
        there.save(dir.path()).unwrap();
        let before = std::fs::read(&path).unwrap();
        add(&mut here, "mine");
        let (_, replaced) = here.save_for_now(dir.path()).unwrap();
        assert_eq!(reasons(&here), [(0, "before"), (1, "mine")]);
        here.take_back(dir.path(), replaced).unwrap();
        assert_eq!(reasons(&here), [(0, "before")]);
        assert_eq!(std::fs::read(&path).unwrap(), before);

        add(&mut here, "mine again");
        let (_, replaced) = here.save_for_now(dir.path()).unwrap();
        there.take_over(dir.path()).unwrap();
        add(&mut there, "since");
        there.save(dir.path()).unwrap();
        here.take_back(dir.path(), replaced).unwrap();
        assert_eq!(reasons(&here), [(0, "before"), (2, "since")]);
        assert_eq!(reasons(&load(dir.path())), reasons(&here));

        // Nothing is left of the first save of a file.
        std::fs::remove_file(&path).unwrap();
        let mut here = load(dir.path());
        add(&mut here, "first");
        let (_, replaced) = here.save_for_now(dir.path()).unwrap();
        here.take_back(dir.path(), replaced).unwrap();
        assert!(reasons(&here).is_empty());
        assert!(reasons(&load(dir.path())).is_empty());
    }

    /// Between the two saves this session reads the file again, so it knows of the later change.
    #[test]
    fn what_was_taken_over_since_the_save_is_not_taken_back() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = load(dir.path());
        add(&mut first, "first");
        first.save(dir.path()).unwrap();
        let (mut here, mut there) = (load(dir.path()), load(dir.path()));
        add(&mut here, "mine");
        let (_, replaced) = here.save_for_now(dir.path()).unwrap();
        there.take_over(dir.path()).unwrap();
        add(&mut there, "theirs");
        there.save(dir.path()).unwrap();
        here.take_over(dir.path()).unwrap();
        here.take_back(dir.path(), replaced).unwrap();
        assert_eq!(reasons(&here), [(0, "first"), (2, "theirs")]);
        assert_eq!(reasons(&load(dir.path())), reasons(&here));
    }

    /// When the file is gone or locked, the save stays until something else changes the store.
    #[test]
    fn a_save_that_cannot_be_taken_back_stays() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(OvertimeAdjustmentStore::FILE_NAME);
        let mut store = load(dir.path());
        add(&mut store, "mine");
        let (_, replaced) = store.save_for_now(dir.path()).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        let err = store.take_back(dir.path(), replaced).unwrap_err();
        assert!(matches!(err, StoreError::Read { .. }));
        assert_eq!(reasons(&store), [(0, "mine")]);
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
