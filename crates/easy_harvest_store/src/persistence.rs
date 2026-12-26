use std::{collections::BTreeMap, path::Path};

use super::StoreError;
use super::io::{LoadProblem, Loaded};
use easy_harvest_core::state::work_day::WorkDay;
use easy_harvest_core::time::Date;

/// Persistent store for all [`WorkDay`] records in one calendar month.
///
/// Stored at `<data_dir>/work_days/YYYY-MM.json` as a JSON object mapping
/// ISO date strings to [`WorkDay`] values.
///
/// # Read-modify-write
///
/// To safely update a day (including across OneDrive-synced laptops) always
/// use the read-modify-write pattern:
///
/// ```ignore
/// let mut store = WorkDayStore::load(&data_dir, 2026, 4).0;
/// let mut today = store.get_or_default(date);
/// today.start(now.time(), zone.offset_at(now_stamp));
/// store.set(today);
/// store.save(&data_dir)?;
/// ```
#[derive(Debug, Clone)]
pub struct WorkDayStore {
    pub year: i32,
    pub month: u32,
    days: BTreeMap<Date, WorkDay>,
    /// Set when the last load hit a real read error (not just "file
    /// missing") — e.g. an OneDrive sharing-violation lock on a file that
    /// exists and is intact. `save` refuses to write while this is set, so
    /// a transient read glitch can never silently overwrite this month's
    /// real data with an empty store.
    unread: Option<Unread>,
    /// Set when the last load found the file and parsed it (not missing,
    /// not corrupt, not unreadable).
    from_file: bool,
}

/// Why the file of a month that exists is not in its store.
#[derive(Debug, Clone, Copy)]
enum Unread {
    /// It could not be read, or it is damaged and the only copy.
    Failed,
    /// A later version wrote it.
    NotUnderstood,
}

impl WorkDayStore {
    fn path(data_dir: &Path, year: i32, month: u32) -> std::path::PathBuf {
        data_dir
            .join("work_days")
            .join(format!("{year}-{month:02}.json"))
    }

    /// A month without a day, for before the data folder is known.
    #[must_use]
    pub fn empty(year: i32, month: u32) -> Self {
        Self {
            year,
            month,
            days: BTreeMap::new(),
            unread: None,
            from_file: false,
        }
    }

    /// Load the month's store from disk.  Returns an empty store when the
    /// file doesn't exist yet or is corrupt, so the caller never needs to
    /// handle a cold-start case specially. A real read error (as opposed to
    /// "file missing") instead marks the store so [`Self::save`] refuses to
    /// write, rather than risk overwriting real data with this incomplete
    /// in-memory copy.
    ///
    /// A corrupt file that could not be backed up is marked the same way: it is
    /// the only copy.
    ///
    /// The second value says why an existing file could not be used.
    pub fn load(data_dir: &Path, year: i32, month: u32) -> (Self, Option<LoadProblem>) {
        let path = Self::path(data_dir, year, month);
        let (days, unread, problem, from_file) = match super::io::load_json_checked(data_dir, &path)
        {
            Ok(Loaded::Found(days)) => (days, None, None, true),
            Ok(Loaded::Missing) => (BTreeMap::new(), None, None, false),
            Ok(Loaded::Corrupt(corrupt)) => {
                let only_copy = corrupt.backup.is_none();
                let unread = only_copy.then_some(Unread::Failed);
                (BTreeMap::new(), unread, Some(corrupt.into()), false)
            }
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "failed to read file, refusing to save this month until it can be read again");
                let unread = match e {
                    StoreError::NotUnderstood { .. } => Unread::NotUnderstood,
                    _ => Unread::Failed,
                };
                (
                    BTreeMap::new(),
                    Some(unread),
                    Some(LoadProblem::Unreadable(e)),
                    false,
                )
            }
        };
        let store = Self {
            year,
            month,
            days,
            unread,
            from_file,
        };
        (store, problem)
    }

    /// Persist the store to disk (creates the `work_days` folder as needed,
    /// never the data folder itself: a missing one is not connected).
    ///
    /// Returns an error without writing if the load that produced this
    /// store failed to read the existing file (see [`Self::load`]) —
    /// writing here would permanently replace the real, unread file with
    /// this store's incomplete in-memory contents.
    ///
    /// # Errors
    ///
    /// - Returns [`super::StoreError::NewerFolder`] if `data_dir` has files of a newer version, and
    ///   [`super::StoreError::Read`] or [`super::StoreError::NotUnderstood`] if its number cannot be told.
    /// - Returns [`super::StoreError::FolderMissing`] if `data_dir` does not exist.
    /// - Returns [`super::StoreError::NotLoaded`] or [`super::StoreError::MonthNotUnderstood`] without writing if the load of this store failed to read the existing file.
    /// - Otherwise returns [`super::StoreError::Write`] from creating the directory or the atomic write of the file, or [`super::StoreError::Serialize`] when the days cannot be turned into JSON.
    pub fn save(&self, data_dir: &Path) -> Result<(), super::StoreError> {
        super::schema::check(data_dir)?;
        if let Some(refusal) = self.refusal() {
            return Err(refusal);
        }
        if !data_dir.is_dir() {
            return Err(super::StoreError::FolderMissing {
                path: data_dir.to_path_buf(),
            });
        }
        let path = Self::path(data_dir, self.year, self.month);
        if let Some(parent) = path.parent() {
            super::io::create_dir(parent)?;
        }
        let json = super::io::to_json(&path, &self.days)?;
        super::schema::write_file(data_dir, &path, &json)
    }

    /// Whether the load read the file (or found none); `false` when the
    /// file could not be read, and [`Self::save`] then refuses to write.
    #[must_use]
    pub fn is_loaded(&self) -> bool {
        self.unread.is_none()
    }

    /// Why [`Self::save`] writes nothing whatever this store holds; `None` when it
    /// [`Self::is_loaded`].
    #[must_use]
    pub fn refusal(&self) -> Option<StoreError> {
        let (year, month) = (self.year, self.month);
        self.unread.map(|unread| match unread {
            Unread::Failed => StoreError::NotLoaded { year, month },
            Unread::NotUnderstood => StoreError::MonthNotUnderstood { year, month },
        })
    }

    /// Whether the load found the month's file and parsed it; `false` for a
    /// missing, corrupt or unreadable file, whose store holds no days.
    #[must_use]
    pub fn was_read(&self) -> bool {
        self.from_file
    }

    /// Return the record for `date`, or `None` if no entry exists yet.
    pub fn get(&self, date: Date) -> Option<&WorkDay> {
        self.days.get(&date)
    }

    /// Return the record for `date`, or a fresh [`WorkDay`] if absent.
    pub fn get_or_default(&self, date: Date) -> WorkDay {
        self.days
            .get(&date)
            .cloned()
            .unwrap_or_else(|| WorkDay::new(date))
    }

    /// Insert or replace the record for `day.date`.
    pub fn set(&mut self, day: WorkDay) {
        self.days.insert(day.date, day);
    }

    /// Remove the record for `date`, if any.
    pub fn remove(&mut self, date: Date) {
        self.days.remove(&date);
    }

    /// All stored days in ascending date order.
    pub fn all_days(&self) -> impl Iterator<Item = &WorkDay> {
        self.days.values()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::time::{Time, UtcOffset};

    fn date(d: u32) -> Date {
        Date::new(2026, 4, d).unwrap()
    }

    fn t(h: u32, m: u32) -> Time {
        Time::new(h, m, 0).unwrap()
    }

    fn utc() -> UtcOffset {
        UtcOffset::from_seconds(0).unwrap()
    }

    #[test]
    fn test_get_or_default_missing() {
        let store = WorkDayStore::load(std::path::Path::new("/nonexistent"), 2026, 4).0;
        let day = store.get_or_default(date(10));
        assert_eq!(day.date, date(10));
        assert!(day.start_time.is_none());
    }

    #[test]
    fn test_set_and_get() {
        let mut store = WorkDayStore::load(std::path::Path::new("/nonexistent"), 2026, 4).0;
        let mut day = store.get_or_default(date(10));
        day.start(t(9, 0), utc());
        store.set(day);

        let retrieved = store.get(date(10)).unwrap();
        assert_eq!(retrieved.start_time, Some(t(9, 0)));
    }

    #[test]
    fn test_set_overwrites_existing() {
        let mut store = WorkDayStore::load(std::path::Path::new("/nonexistent"), 2026, 4).0;
        let mut day = store.get_or_default(date(10));
        day.start(t(9, 0), utc());
        store.set(day);

        let mut updated = store.get_or_default(date(10));
        updated.end(t(17, 0), utc());
        store.set(updated);

        let final_day = store.get(date(10)).unwrap();
        assert_eq!(final_day.end_time, Some(t(17, 0)));
    }

    #[test]
    fn test_save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = WorkDayStore::load(dir.path(), 2026, 4).0;

        let mut day1 = store.get_or_default(date(7));
        day1.start(t(9, 0), utc());
        day1.end(t(17, 0), utc());
        store.set(day1);

        let mut day2 = store.get_or_default(date(8));
        day2.start(t(8, 30), utc());
        store.set(day2);

        store.save(dir.path()).expect("save failed");

        let loaded = WorkDayStore::load(dir.path(), 2026, 4).0;
        let d7 = loaded.get(date(7)).unwrap();
        assert_eq!(d7.start_time, Some(t(9, 0)));
        assert_eq!(d7.end_time, Some(t(17, 0)));

        let d8 = loaded.get(date(8)).unwrap();
        assert_eq!(d8.start_time, Some(t(8, 30)));
        assert!(d8.end_time.is_none());
    }

    #[test]
    fn test_all_days_sorted() {
        let mut store = WorkDayStore::load(std::path::Path::new("/nonexistent"), 2026, 4).0;
        store.set(WorkDay::new(date(10)));
        store.set(WorkDay::new(date(7)));
        store.set(WorkDay::new(date(14)));

        let dates: Vec<Date> = store.all_days().map(|d| d.date).collect();
        assert_eq!(dates, vec![date(7), date(10), date(14)]);
    }

    #[test]
    fn save_after_failed_load_is_not_loaded_and_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let file = WorkDayStore::path(dir.path(), 2026, 4);
        std::fs::create_dir_all(&file).unwrap();
        let (store, backup) = WorkDayStore::load(dir.path(), 2026, 4);
        assert!(matches!(backup, Some(LoadProblem::Unreadable(_))));
        assert!(!store.is_loaded());
        assert!(WorkDayStore::load(dir.path(), 2026, 5).0.is_loaded());
        let err = store.save(dir.path()).unwrap_err();
        assert!(matches!(
            err,
            crate::StoreError::NotLoaded {
                year: 2026,
                month: 4
            }
        ));
        assert_eq!(
            err.to_string(),
            "not saving 2026-04: the existing file could not be read earlier in this session"
        );
        // Still the directory the test made: nothing replaced it.
        assert!(file.is_dir());
    }

    /// The month as a later version wrote it: this one knows neither `site` nor `place`.
    const LATER: &str = r#"{
  "2026-04-07": {
    "date": "2026-04-07",
    "start_time": "08:00:00",
    "breaks": [
      {
        "start": "12:00:00",
        "end": "12:30:00",
        "place": "Test Chamber 17"
      }
    ],
    "end_time": "17:00:00",
    "site": "Enrichment Center"
  },
  "2026-04-08": {
    "date": "2026-04-08",
    "start_time": "08:00:00",
    "breaks": [],
    "end_time": null,
    "site": "Old Aperture"
  }
}"#;

    #[test]
    fn a_save_keeps_what_a_later_version_wrote_for_every_day() {
        let dir = tempfile::tempdir().unwrap();
        let file = WorkDayStore::path(dir.path(), 2026, 4);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, LATER).unwrap();
        let mut store = WorkDayStore::load(dir.path(), 2026, 4).0;
        let mut today = store.get_or_default(date(8));
        today.end(t(17, 0), utc());
        store.set(today);
        store.save(dir.path()).unwrap();

        let ended = r#""end_time": "17:00:00",
    "end_offset": "+00:00",
    "site": "Old Aperture""#;
        let expected = LATER.replace("\"end_time\": null,\n    \"site\": \"Old Aperture\"", ended);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), expected);
    }
}
