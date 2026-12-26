//! `settings.json` in the data folder.

use std::path::{Path, PathBuf};

use super::StoreError;
#[cfg(any(test, feature = "test-util"))]
use super::io::LoadProblem;
use super::io::{CorruptFile, Loaded};
use super::tracked::{NotTakenOver, Seen, read_changes, write_changes};
use easy_harvest_core::state::settings::Settings;

const FILE_NAME: &str = "settings.json";

fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

/// The default settings: every field at its default, the data folder at
/// [`super::bootstrap::default_data_dir`].
pub(crate) fn defaults() -> Settings {
    Settings::new(super::bootstrap::default_data_dir())
}

/// How [`load_checked`] found `settings.json`.
#[derive(Debug)]
pub enum SettingsFile {
    /// The file was read and parsed; the settings are its contents.
    Found,
    /// No file exists; the settings are the defaults.
    Missing,
    /// The file exists but is not valid JSON; the settings are the defaults.
    Corrupt(CorruptFile),
    /// The file exists but could not be read (for example a permission
    /// problem or a sync lock), or this version does not understand it; the
    /// settings are the defaults.
    Unreadable(StoreError),
}

/// [`load_checked`] with only the reason why an existing file could not be used; feature
/// `test-util` gives it to the tests of dependent crates.
#[cfg(any(test, feature = "test-util"))]
pub fn load(data_dir: &Path) -> (Settings, Option<LoadProblem>) {
    let (settings, file) = load_checked(data_dir);
    let problem = match file {
        SettingsFile::Corrupt(corrupt) => Some(LoadProblem::Corrupt(corrupt)),
        SettingsFile::Unreadable(e) => Some(LoadProblem::Unreadable(e)),
        SettingsFile::Found | SettingsFile::Missing => None,
    };
    (settings, problem)
}

/// Load `settings.json` from `data_dir`, or the default settings in `data_dir` when the file is
/// missing, corrupt or unreadable. The result is [`Settings::normalized`] and names `data_dir`.
///
/// The second value says how the file was found, so a caller can tell a file it read from one it
/// could not read before saving over it.
pub fn load_checked(data_dir: &Path) -> (Settings, SettingsFile) {
    let path = settings_path(data_dir);
    let (loaded, file) = match super::io::load_json_checked::<Settings>(data_dir, &path) {
        Ok(Loaded::Found(settings)) => (Some(settings), SettingsFile::Found),
        Ok(Loaded::Missing) => (None, SettingsFile::Missing),
        Ok(Loaded::Corrupt(backup)) => (None, SettingsFile::Corrupt(backup)),
        Err(e) => (None, SettingsFile::Unreadable(e)),
    };
    let mut settings = loaded.unwrap_or_else(defaults);
    settings.data_dir = data_dir.to_path_buf();
    (settings.normalized(), file)
}

/// Read `settings.json` from `data_dir`, for a folder that another computer may still be filling:
/// nothing is written, not even a backup.
///
/// # Errors
///
/// - Returns [`NotTakenOver`] when the file is missing, cannot be read or is not whole.
pub fn read(data_dir: &Path) -> Result<Settings, NotTakenOver> {
    let path = settings_path(data_dir);
    let text = super::io::read(&path)?.ok_or(NotTakenOver::Missing)?;
    let mut settings: Settings = super::io::parse(&path, &text)??;
    settings.data_dir = data_dir.to_path_buf();
    Ok(settings.normalized())
}

/// What [`save_changes`] takes as already saved: `settings` as they are now, in a folder that has no
/// file yet.
#[must_use]
pub fn seen(settings: &Settings) -> Seen {
    Seen::without_file(settings)
}

/// [`seen`] for `settings` that were just read from their file.
#[must_use]
pub fn seen_in_file(settings: &Settings) -> Seen {
    Seen::in_file(settings)
}

/// Save what changed in `settings` since `seen` to `settings.json` in their data folder.
///
/// Afterwards both hold what the file holds, with the changes another session made meanwhile.
/// Returns the report of a file that was corrupt; the settings then replaced it.
///
/// # Errors
///
/// As [`super::Tracked::save`]; nothing is written then and both values stay.
pub fn save_changes(
    settings: &mut Settings,
    seen: &mut Seen,
) -> Result<Option<CorruptFile>, StoreError> {
    let path = settings_path(&settings.data_dir);
    let written = write_changes::<Settings>(&settings.data_dir, &path, seen, settings)?;
    follow_file(settings, written.value);
    *seen = Seen::in_file(settings);
    Ok(written.corrupt)
}

/// Take over what another session wrote into `settings.json`, without writing it. Changes since
/// `seen` stay.
///
/// # Errors
///
/// As [`super::Tracked::take_over`]; both values stay then.
pub fn take_over(settings: &mut Settings, seen: &mut Seen) -> Result<(), NotTakenOver> {
    let path = settings_path(&settings.data_dir);
    let (merged, theirs) = read_changes::<Settings>(&path, seen, settings)?;
    follow_file(settings, merged);
    *seen = theirs;
    Ok(())
}

/// Replaces `settings` by `merged`, but for what belongs to this computer.
fn follow_file(settings: &mut Settings, mut merged: Settings) {
    merged.data_dir = std::mem::take(&mut settings.data_dir);
    merged.autostart = settings.autostart;
    *settings = merged.normalized();
}

/// Write all of the settings to `settings.json` in their data folder, creating the folder, for
/// tests: the app saves with [`save_changes`]. Feature `test-util` gives it to dependent crates.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
#[cfg(any(test, feature = "test-util"))]
pub fn save(settings: &Settings) -> Result<(), StoreError> {
    super::io::create_dir(&settings.data_dir)?;
    let path = settings_path(&settings.data_dir);
    let json = super::io::to_json(&path, settings)?;
    super::schema::write_file(&settings.data_dir, &path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::holidays::{YearCarryover, effective_holiday_days};
    use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};

    #[test]
    fn defaults_use_the_default_data_folder() {
        let defaults = defaults();
        assert_eq!(
            defaults.data_dir,
            super::super::bootstrap::default_data_dir()
        );
        assert_eq!(
            serde_json::to_value(&defaults).unwrap(),
            serde_json::to_value(Settings::default()).unwrap()
        );
    }

    #[test]
    fn load_without_a_file_gives_the_defaults_in_that_folder() {
        let dir = tempfile::tempdir().expect("tempdir");
        let (loaded, backup) = load(dir.path());
        assert!(backup.is_none());
        assert_eq!(loaded.data_dir, dir.path());
        assert_eq!(
            serde_json::to_value(&loaded).unwrap(),
            serde_json::to_value(Settings::default()).unwrap()
        );
    }

    #[test]
    fn load_checked_tells_found_missing_corrupt_and_unreadable_apart() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert!(matches!(load_checked(dir.path()).1, SettingsFile::Missing));
        save(&Settings::new(dir.path().to_path_buf())).unwrap();
        assert!(matches!(load_checked(dir.path()).1, SettingsFile::Found));
        std::fs::write(dir.path().join("settings.json"), b"not json").unwrap();
        assert!(matches!(
            load_checked(dir.path()).1,
            SettingsFile::Corrupt(_)
        ));
        std::fs::remove_file(dir.path().join("settings.json")).unwrap();
        std::fs::create_dir(dir.path().join("settings.json")).unwrap();
        let (settings, file) = load_checked(dir.path());
        assert!(matches!(file, SettingsFile::Unreadable(_)), "{file:?}");
        assert_eq!(settings.data_dir, dir.path());
        assert!(matches!(
            load(dir.path()).1,
            Some(LoadProblem::Unreadable(_))
        ));
    }

    #[test]
    fn a_half_file_is_read_without_a_trace_until_it_is_whole() {
        let dir = tempfile::tempdir().unwrap();
        assert!(matches!(read(dir.path()), Err(NotTakenOver::Missing)));
        let mut settings = Settings::new(dir.path().to_path_buf());
        settings.account_id = "10254".into();
        save(&settings).unwrap();
        let file = dir.path().join(FILE_NAME);
        let whole = std::fs::read(&file).unwrap();
        for part in [0, whole.len() / 2, whole.len() - 1] {
            std::fs::write(&file, &whole[..part]).unwrap();
            let found = read(dir.path());
            assert!(matches!(found, Err(NotTakenOver::Damaged(_))), "{part}");
            assert_eq!(std::fs::read(&file).unwrap(), whole[..part]);
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        }
        std::fs::write(&file, &whole).unwrap();
        let found = read(dir.path()).unwrap();
        assert_eq!(found.account_id, "10254");
        assert_eq!(found.data_dir, dir.path());
    }

    #[test]
    fn test_save_load_roundtrip() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut carryover = std::collections::BTreeMap::new();
        // 2 days at 80% (6.56 h/day) = 13.12 h
        carryover.insert(
            2026,
            YearCarryover {
                holiday_hours: 13.12,
                overtime_hours: 5.5,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        let settings = Settings {
            account_id: "12345".into(),
            data_dir: dir.path().to_path_buf(),
            total_weekly_hours: 41.0,
            work_percentage: 0.8,
            carryover,
            ..Default::default()
        };
        save(&settings).expect("save failed");

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.account_id, "12345");
        assert_eq!(loaded.work_percentage, 0.8);
        assert_eq!(loaded.carryover[&2026].overtime_hours, 5.5);
        let hours = WorkHours {
            weekly: loaded.total_weekly_hours,
            pensum: Pensum::constant(Percentage::new(loaded.work_percentage).unwrap()),
        };
        let carried = loaded.carryover[&2026].vacation_days(2026, &hours);
        let days = effective_holiday_days(
            loaded.total_holiday_days_per_year,
            loaded.first_work_day,
            carried,
            2026,
        );
        assert!((days - 27.0).abs() < 1e-9);
        assert_eq!(loaded.data_dir, dir.path());
    }

    #[test]
    fn test_load_missing_new_fields() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir_all(dir.path()).unwrap();
        let json = r#"{
            "account_id": "999",
            "default_break_minutes": 60,
            "total_holiday_days_per_year": 25,
            "holiday_task_ids": []
        }"#;
        std::fs::write(dir.path().join("settings.json"), json).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.account_id, "999");
        assert_eq!(loaded.total_weekly_hours, 41.0);
        assert_eq!(loaded.work_percentage, 1.0);
        assert!(loaded.carryover.is_empty());
    }
}
