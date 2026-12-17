//! `settings.json` in the data folder.

use std::path::{Path, PathBuf};

use super::StoreError;
use super::io::CorruptFile;
use crate::state::settings::Settings;

fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.json")
}

/// The default settings: every field at its default, the data folder at
/// [`super::bootstrap::default_data_dir`].
pub fn defaults() -> Settings {
    Settings::new(super::bootstrap::default_data_dir())
}

/// Load `settings.json` from `data_dir`, or the [`defaults`] in `data_dir` when the file is
/// missing or corrupt. The result is [`Settings::normalized`] and names `data_dir`.
///
/// The second value is the corrupt-file report when the file was corrupt.
pub fn load(data_dir: &Path) -> (Settings, Option<CorruptFile>) {
    let path = settings_path(data_dir);
    let (loaded, backup) = super::io::load_json::<Settings>(&path).into_parts();
    let mut settings = loaded.unwrap_or_else(|| Settings {
        data_dir: data_dir.to_path_buf(),
        ..defaults()
    });
    settings.data_dir = data_dir.to_path_buf();
    (settings.normalized(), backup)
}

/// Persist the settings to `settings.json` in their data folder.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save(settings: &Settings) -> Result<(), StoreError> {
    super::io::create_dir(&settings.data_dir)?;
    let path = settings_path(&settings.data_dir);
    let json = super::io::to_json(&path, settings)?;
    super::io::atomic_write(&path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::holidays::YearCarryover;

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
        assert_eq!(backup, None);
        assert_eq!(loaded.data_dir, dir.path());
        assert_eq!(
            serde_json::to_value(&loaded).unwrap(),
            serde_json::to_value(Settings::default()).unwrap()
        );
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
        assert_eq!(loaded.overtime_carryover_for(2026), 5.5);
        assert!((loaded.effective_holiday_days_for(2026) - 27.0).abs() < 1e-9);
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
