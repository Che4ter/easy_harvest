//! Golden round-trip tests on every persisted file format.
//!
//! The files under `tests/fixtures/persisted/` were generated at 00d3e78 by
//! `generate_persisted_fixtures` and are never regenerated: they prove that a later change to
//! a time library, a serde attribute or a store leaves the bytes on disk identical, because the
//! files sync over OneDrive between machines on different app versions.
//! `work_days/2026-10.json` (a split day, a split break, offsets across the October DST night)
//! was written once by `generate_split_fixture` in the commit that added it, and
//! `pensum_history.json` by `generate_pensum_history_fixture`.
//!
//! All values are synthetic. The API token lives in the OS keyring, never in a file, so no
//! fixture holds one.
//!
//! # Fields that do not round-trip
//!
//! - `YearCarryover::legacy_holiday_days` (JSON `holiday_days`) is read for migration and
//!   never written (`skip_serializing`); covered by `legacy_holiday_days_is_read_and_dropped`.
//!   The fixtures carry `holiday_hours` instead.
//! - `Settings::data_dir` and `Settings::autostart` are runtime-only (`serde(skip)`).
//! - `store::settings::load` inserts a zeroed carryover entry for the year of `first_work_day` when
//!   none exists; the fixture already holds one, so it is byte-stable.
//! - A legacy `project_budgets.json` is rewritten in the year-keyed format, under the year
//!   of the migration (current local year); its `start_date` and `created_at` are dropped.
//!   Covered by `legacy_project_budgets_migrate_to_the_year_keyed_format`.
//! - Maps keyed by year (`carryover`, `years`) are `BTreeMap`s, so keys are written in
//!   ascending order and a file with several keys is byte-stable. The fixtures hold two keys
//!   per map.

// In our measurements clippy's `allow-*-in-tests` (clippy.toml) counted this whole file as test
// code at the root's `tests/` but not at `crates/<name>/tests/`, where its helper functions were
// linted as non-test code. We inferred a path-prefix rule from that experiment; clippy's source
// was not checked. The crate-level `cfg(test)`, always true for an integration test, marks the
// file as test code either way.
#![cfg(test)]

use std::fs;
use std::path::{Path, PathBuf};

use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::cache::{ProjectCache, UserDirectoryCache};
use easy_harvest_core::state::favorites::Favorites;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::pensum_history::PensumHistory;
use easy_harvest_core::state::project_budgets::ProjectBudgetStore;
use easy_harvest_core::state::project_tracking_layout::ProjectTrackingLayout;
use easy_harvest_core::state::settings::{Settings, UpdateChannel};
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::state::templates::Templates;
use easy_harvest_core::state::work_day::DayEnd;
use easy_harvest_core::time::{Date, Time, Zone};
use easy_harvest_store::Tracked;
use easy_harvest_store::bootstrap::BootstrapConfig;
use easy_harvest_store::pensum_history::HistoryFile;
use easy_harvest_store::persistence::WorkDayStore;
use serde::de::DeserializeOwned;

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/persisted")
}

fn legacy_fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/persisted_legacy")
}

fn copy_tree(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        let kind = entry.file_type().unwrap();
        // Symlinks (a linked data directory, say) are skipped, not followed.
        if kind.is_symlink() {
            continue;
        }
        if kind.is_dir() {
            copy_tree(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn from_json<T: DeserializeOwned>(json: &str) -> T {
    serde_json::from_str(json).unwrap()
}

// ---------------------------------------------------------------------------
// Synthetic values
// ---------------------------------------------------------------------------

fn sample_settings(data_dir: &Path) -> Settings {
    let first_work_day = Date::new(2026, 2, 16).unwrap();
    let mut settings = Settings {
        account_id: "100001".to_owned(),
        data_dir: data_dir.to_path_buf(),
        total_weekly_hours: 41.0,
        work_percentage: 0.8,
        default_break_minutes: 45,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![3001, 3002],
        first_work_day: Some(first_work_day),
        team_lead_mode: true,
        admin_hint_dismissed: true,
        harvest_web_address: Some("https://example.harvestapp.com".to_owned()),
        update_channel: UpdateChannel::Stable,
        midnight_split_since: None,
        ..Settings::default()
    };
    settings.carryover.insert(
        2025,
        YearCarryover {
            holiday_hours: 4.0,
            legacy_holiday_days: 0.0,
            overtime_hours: 7.5,
            is_user_defined: false,
        },
    );
    settings.carryover.insert(
        2026,
        YearCarryover {
            holiday_hours: 16.5,
            legacy_holiday_days: 0.0,
            overtime_hours: -3.25,
            is_user_defined: true,
        },
    );
    settings
}

const WORK_DAYS_2026_03: &str = r#"{
  "2026-03-02": {
    "date": "2026-03-02",
    "start_time": "08:03:27",
    "breaks": [
      { "start": "12:00:05", "end": "12:45:50" },
      { "start": "15:10:00", "end": null }
    ],
    "end_time": "17:21:09"
  },
  "2026-03-03": {
    "date": "2026-03-03",
    "start_time": "07:58:00",
    "breaks": [],
    "end_time": null
  },
  "2026-03-04": {
    "date": "2026-03-04",
    "start_time": null,
    "breaks": [],
    "end_time": null
  }
}"#;

/// Split days: 24 October ends at 24:00 with a break running into midnight, 25 October
/// continues from 00:00 across the October DST night (+02:00 to +01:00).
const WORK_DAYS_2026_10: &str = r#"{
  "2026-10-24": {"date":"2026-10-24","start_time":"22:00:00","start_offset":"+02:00",
    "breaks":[{"start":"23:30:00","start_offset":"+02:00","end":"23:59:59","end_offset":"+02:00","ends_at_midnight":true}],
    "end_time":"23:59:59","end_offset":"+02:00","ends_at_midnight":true},
  "2026-10-25": {"date":"2026-10-25","start_time":"00:00:00","start_offset":"+02:00",
    "breaks":[{"start":"00:00:00","start_offset":"+02:00","end":"00:15:00","end_offset":"+02:00"}],
    "end_time":"04:00:00","end_offset":"+01:00"},
  "2026-10-26": {"date":"2026-10-26","start_time":"09:00:00","start_offset":"+01:00","breaks":[],
    "end_time":"17:00:00","end_offset":"+01:00"}
}"#;

const FAVORITES: &str = r#"{
  "entries": [
    { "project_id": 1001, "task_id": 2001, "is_pinned": true, "use_count": 12 },
    { "project_id": 1002, "task_id": 2002, "is_pinned": false, "use_count": 0 }
  ]
}"#;

const TEMPLATES: &str = r#"{
  "entries": [
    { "label": "Template A", "project_id": 1001, "task_id": 2001, "hours": "1:30", "notes": "Notes A" },
    { "label": "Template B", "project_id": 1002, "task_id": 2002, "hours": "", "notes": "" }
  ]
}"#;

const OVERTIME_ADJUSTMENTS: &str = r#"{
  "next_id": 4,
  "years": {
    "2025": [
      { "id": 3, "date": "2025-12-01", "hours": 0.5, "reason": "Reason D" }
    ],
    "2026": [
      { "id": 1, "date": "2026-01-15", "hours": 2.5, "reason": "Reason A" },
      { "id": 2, "date": "2026-02-20", "hours": -1.25, "reason": "Reason B" }
    ]
  }
}"#;

const PROJECT_BUDGETS: &str = r#"{
  "next_id": 4,
  "years": {
    "2025": [
      { "id": 3, "name": "Budget C", "budget_hours": 8.0, "project_ids": [1001], "task_ids": [], "scope": "Me" }
    ],
    "2026": [
      { "id": 1, "name": "Budget A", "budget_hours": 120.5, "project_ids": [1001, 1002], "task_ids": [2001], "scope": "Me" },
      { "id": 2, "name": "Budget B", "budget_hours": 40.0, "project_ids": [1003], "task_ids": [], "scope": "MeAndTeam" }
    ]
  }
}"#;

/// The format before budgets were keyed by year; read by `store::project_budgets::load` only.
const LEGACY_PROJECT_BUDGETS: &str = r#"{
  "next_id": 3,
  "budgets": [
    {
      "id": 1,
      "name": "Budget A",
      "budget_hours": 120.5,
      "project_ids": [1001, 1002],
      "task_ids": [2001],
      "start_date": "2025-01-01",
      "created_at": "2025-01-01T08:00:00Z"
    },
    {
      "id": 2,
      "name": "Budget B",
      "budget_hours": 40.0,
      "project_ids": [1003]
    }
  ]
}"#;

const TRACKING_LAYOUT: &str = r#"{
  "order": [
    { "kind": "Harvest", "id": 1001 },
    { "kind": "Manual", "id": 2 }
  ],
  "hidden": [
    { "kind": "Harvest", "id": 1002 }
  ]
}"#;

const TEAM: &str = r#"{
  "members": [
    {
      "harvest_user_id": 4001,
      "display_name": "Member A",
      "work_percentage": 0.6,
      "total_holiday_days_per_year": 25,
      "holiday_task_ids": [3001],
      "first_work_day": "2025-08-04",
      "carryover": {
        "2025": { "holiday_hours": 2.0, "overtime_hours": -0.5, "is_user_defined": false },
        "2026": { "holiday_hours": 8.0, "overtime_hours": 1.5, "is_user_defined": true }
      },
      "overtime_adjustments": {
        "next_id": 3,
        "years": {
          "2025": [ { "id": 2, "date": "2025-11-05", "hours": 1.0, "reason": "Reason E" } ],
          "2026": [ { "id": 1, "date": "2026-01-10", "hours": 0.75, "reason": "Reason C" } ]
        }
      }
    },
    {
      "harvest_user_id": 4002,
      "display_name": "Member B",
      "work_percentage": 1.0,
      "total_holiday_days_per_year": 20,
      "holiday_task_ids": [],
      "first_work_day": null,
      "carryover": {},
      "overtime_adjustments": { "next_id": 0, "years": {} }
    }
  ]
}"#;

const PENSUM_HISTORY: &str = r#"{
  "own": {
    "initial": 1.0,
    "changes": { "2025-03-01": { "percentage": 0.9 }, "2026-07-01": { "percentage": 0.8 } },
    "mirrored": 0.8,
    "carryover": {
      "2025": { "vacation_days": 2.5, "overtime_hours": -3.25, "adopted": true, "vacation_days_per_year": 25 },
      "2026": { "vacation_days": 3.0, "overtime_hours": 12.5, "adopted": false, "vacation_days_per_year": 27 }
    },
    "recalculate_from": null,
    "computed_for": { "first_work_day": "2024-04-01", "weekly_hours": 41.0 }
  },
  "members": {
    "4001": { "initial": 0.6, "changes": {}, "mirrored": 0.6, "carryover": {}, "recalculate_from": 2025 }
  }
}"#;

const PROJECT_CACHE: &str = r#"{
  "assignments": [
    {
      "id": 5001,
      "project": { "id": 1001, "name": "Project A", "code": "PA" },
      "client": { "id": 6001, "name": "Client A" },
      "is_active": true,
      "is_project_manager": true,
      "budget": 80.5,
      "task_assignments": [
        { "id": 7001, "task": { "id": 2001, "name": "Task A" }, "is_active": true, "billable": true },
        { "id": 7002, "task": { "id": 2002, "name": "Task B" }, "is_active": false, "billable": null }
      ]
    },
    {
      "id": 5002,
      "project": { "id": 1002, "name": "Project B", "code": null },
      "client": { "id": 6002, "name": "Client B" },
      "is_active": false,
      "is_project_manager": false,
      "budget": null,
      "task_assignments": []
    }
  ],
  "fetched_at": "2026-03-02T08:15:30.123456789Z"
}"#;

const USER_CACHE: &str = r#"{
  "users": [
    {
      "id": 4001,
      "first_name": "First A",
      "last_name": "Last A",
      "email": "user.a@example.invalid",
      "weekly_capacity": 147600,
      "is_admin": true,
      "is_active": true
    },
    {
      "id": 4002,
      "first_name": "First B",
      "last_name": "Last B",
      "email": "user.b@example.invalid",
      "weekly_capacity": null,
      "is_admin": false,
      "is_active": false
    }
  ],
  "fetched_at": "2026-03-02T08:15:31.5Z"
}"#;

const BOOTSTRAP: &str = r#"{ "data_dir": "data/easy_harvest" }"#;

// ---------------------------------------------------------------------------
// Generator (run once, at the commit named in the header)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "writes the golden fixtures; run once, never again (their bytes are the contract)"]
fn generate_persisted_fixtures() {
    let dir = fixture_dir();
    fs::create_dir_all(&dir).unwrap();

    easy_harvest_store::settings::save(&sample_settings(&dir)).unwrap();

    let mut work_days = WorkDayStore::load(&dir, 2026, 3).0;
    let days: std::collections::BTreeMap<Date, easy_harvest_core::state::work_day::WorkDay> =
        from_json(WORK_DAYS_2026_03);
    for day in days.into_values() {
        work_days.set(day);
    }
    work_days.save(&dir).unwrap();

    Tracked::from(from_json::<Favorites>(FAVORITES))
        .save(&dir)
        .unwrap();
    Tracked::from(from_json::<Templates>(TEMPLATES))
        .save(&dir)
        .unwrap();
    Tracked::from(from_json::<OvertimeAdjustmentStore>(OVERTIME_ADJUSTMENTS))
        .save(&dir)
        .unwrap();
    Tracked::from(from_json::<ProjectBudgetStore>(PROJECT_BUDGETS))
        .save(&dir)
        .unwrap();
    Tracked::from(from_json::<ProjectTrackingLayout>(TRACKING_LAYOUT))
        .save(&dir)
        .unwrap();
    Tracked::from(from_json::<TeamSettings>(TEAM))
        .save(&dir)
        .unwrap();
    easy_harvest_store::cache::save_projects(&from_json::<ProjectCache>(PROJECT_CACHE), &dir)
        .unwrap();
    easy_harvest_store::cache::save_user_directory(
        &from_json::<UserDirectoryCache>(USER_CACHE),
        &dir,
    )
    .unwrap();

    // `BootstrapConfig::save` writes to a fixed path in the OS config directory, so the file
    // is produced the way `save` does it: pretty JSON of the value.
    let bootstrap: BootstrapConfig = from_json(BOOTSTRAP);
    fs::write(
        dir.join("bootstrap.json"),
        serde_json::to_string_pretty(&bootstrap).unwrap(),
    )
    .unwrap();

    let legacy = legacy_fixture_dir();
    fs::create_dir_all(&legacy).unwrap();
    fs::write(legacy.join("project_budgets.json"), LEGACY_PROJECT_BUDGETS).unwrap();
}

#[test]
#[ignore = "writes the split fixture; run once, never again (its bytes are the contract)"]
fn generate_split_fixture() {
    let dir = fixture_dir();
    let mut work_days = WorkDayStore::load(&dir, 2026, 10).0;
    let days: std::collections::BTreeMap<Date, easy_harvest_core::state::work_day::WorkDay> =
        from_json(WORK_DAYS_2026_10);
    for day in days.into_values() {
        work_days.set(day);
    }
    work_days.save(&dir).unwrap();
}

#[test]
#[ignore = "writes the pensum fixture; run once, never again (its bytes are the contract)"]
fn generate_pensum_history_fixture() {
    Tracked::from(from_json::<PensumHistory>(PENSUM_HISTORY))
        .save(&fixture_dir())
        .unwrap();
}

// ---------------------------------------------------------------------------
// Round trip
// ---------------------------------------------------------------------------

fn note_corrupt(rel: &str, was_corrupt: bool, bad: &mut Vec<String>) {
    if was_corrupt {
        bad.push(format!("{rel} (corrupt on load)"));
    }
}

/// `(year, month)` of a `YYYY-MM.json` file name; `None` for anything else
/// (`*.corrupt` backups, stray files), which the store never loads.
fn work_day_month(name: &str) -> Option<(i32, u32)> {
    let (year, month) = name.strip_suffix(".json")?.split_once('-')?;
    let well_formed = year.len() == 4
        && month.len() == 2
        && year
            .bytes()
            .chain(month.bytes())
            .all(|b| b.is_ascii_digit());
    if !well_formed {
        return None;
    }
    Some((year.parse().ok()?, month.parse().ok()?))
}

/// Loads every persisted file found in `src` through its public `load`, saves it into `out`
/// and returns the relative paths whose bytes differ, are missing after the save, or loaded
/// as corrupt.
fn round_trip(src: &Path, out: &Path) -> Vec<String> {
    let mut bad = Vec::new();
    fs::create_dir_all(out).unwrap();

    macro_rules! store {
        ($module:ident, $rel:expr) => {
            if src.join($rel).exists() {
                let (mut value, backup) = easy_harvest_store::$module::load(src);
                note_corrupt($rel, backup.is_some(), &mut bad);
                value.save(out).unwrap();
            }
        };
    }
    store!(favorites, "favorites.json");
    store!(templates, "templates.json");
    store!(overtime_adjustments, "overtime_adjustments.json");
    if src.join("project_budgets.json").exists() {
        let today = easy_harvest_core::time::Date::new(2026, 12, 31).unwrap();
        let (mut value, backup) = easy_harvest_store::project_budgets::load(src, today);
        note_corrupt("project_budgets.json", backup.is_some(), &mut bad);
        value.save(out).unwrap();
    }
    store!(team, "team_settings.json");
    if src.join("project_tracking_layout.json").exists() {
        let (mut layout, backup) = easy_harvest_store::project_tracking_layout::load(src);
        note_corrupt("project_tracking_layout.json", backup.is_some(), &mut bad);
        layout.save(out).unwrap();
    }
    if src.join("pensum_history.json").exists() {
        let (mut history, file) = easy_harvest_store::pensum_history::load(src);
        let found = matches!(file, HistoryFile::Found);
        note_corrupt("pensum_history.json", !found, &mut bad);
        history.save(out).unwrap();
    }
    if src.join("settings.json").exists() {
        let (mut settings, backup) = easy_harvest_store::settings::load(src);
        note_corrupt("settings.json", backup.is_some(), &mut bad);
        settings.data_dir = out.to_path_buf();
        easy_harvest_store::settings::save(&settings).unwrap();
    }
    if src.join("cache/project_assignments.json").exists() {
        match easy_harvest_store::cache::load_projects(src) {
            Some(cache) => easy_harvest_store::cache::save_projects(&cache, out).unwrap(),
            None => bad.push("cache/project_assignments.json (unreadable)".to_owned()),
        }
    }
    if src.join("cache/company_users.json").exists() {
        match easy_harvest_store::cache::load_user_directory(src) {
            Some(cache) => easy_harvest_store::cache::save_user_directory(&cache, out).unwrap(),
            None => bad.push("cache/company_users.json (unreadable)".to_owned()),
        }
    }
    if let Ok(entries) = fs::read_dir(src.join("work_days")) {
        let mut names: Vec<String> = entries
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        for name in names {
            if let Some((year, month)) = work_day_month(&name) {
                let (store, backup) = WorkDayStore::load(src, year, month);
                note_corrupt(&format!("work_days/{name}"), backup.is_some(), &mut bad);
                store.save(out).unwrap();
            }
        }
    }

    let mut compare = Vec::new();
    for rel in [
        "settings.json",
        "favorites.json",
        "templates.json",
        "overtime_adjustments.json",
        "pensum_history.json",
        "project_budgets.json",
        "project_tracking_layout.json",
        "team_settings.json",
        "cache/project_assignments.json",
        "cache/company_users.json",
    ] {
        compare.push(rel.to_owned());
    }
    if let Ok(entries) = fs::read_dir(src.join("work_days")) {
        for entry in entries {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if work_day_month(&name).is_some() {
                compare.push(format!("work_days/{name}"));
            }
        }
    }
    compare.sort();
    for rel in &compare {
        if src.join(rel).exists() {
            match fs::read(out.join(rel)) {
                Ok(saved) if saved == fs::read(src.join(rel)).unwrap() => {}
                _ => bad.push(rel.clone()),
            }
        }
    }
    bad
}

#[test]
fn persisted_files_round_trip_byte_identical() {
    let work = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    copy_tree(&fixture_dir(), work.path());

    let bad = round_trip(work.path(), out.path());
    assert!(bad.is_empty(), "files that changed on round trip: {bad:?}");

    // Every fixture is covered: a file nobody loads would pass silently.
    let mut covered: Vec<String> = fs::read_dir(out.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    covered.sort();
    assert_eq!(
        covered,
        [
            "cache",
            "favorites.json",
            "overtime_adjustments.json",
            "pensum_history.json",
            "project_budgets.json",
            "project_tracking_layout.json",
            "settings.json",
            "team_settings.json",
            "templates.json",
            "work_days",
        ]
    );
    assert!(out.path().join("work_days/2026-03.json").exists());
    assert!(out.path().join("work_days/2026-10.json").exists());
    assert!(out.path().join("cache/project_assignments.json").exists());
    assert!(out.path().join("cache/company_users.json").exists());
}

#[test]
fn bootstrap_round_trips_byte_identical() {
    let original = fs::read_to_string(fixture_dir().join("bootstrap.json")).unwrap();
    let config: BootstrapConfig = serde_json::from_str(&original).unwrap();
    assert_eq!(config.data_dir, Path::new("data/easy_harvest"));
    assert_eq!(serde_json::to_string_pretty(&config).unwrap(), original);
}

#[test]
fn settings_written_by_this_version_loads_in_fixture_form() {
    let dir = tempfile::tempdir().unwrap();
    easy_harvest_store::settings::save(&sample_settings(dir.path())).unwrap();
    let written = fs::read(dir.path().join("settings.json")).unwrap();
    let fixture = fs::read(fixture_dir().join("settings.json")).unwrap();
    assert_eq!(written, fixture);

    let (loaded, backup) = easy_harvest_store::settings::load(&fixture_dir());
    assert!(backup.is_none());
    assert_eq!(loaded.account_id, "100001");
    assert_eq!(loaded.default_break_minutes, 45);
    assert_eq!(
        loaded.carryover[&2026].holiday_hours.to_bits(),
        16.5f64.to_bits()
    );
}

#[test]
fn settings_without_the_update_channel_field_round_trip_byte_identical() {
    let first = tempfile::tempdir().unwrap();
    easy_harvest_store::settings::save(&sample_settings(first.path())).unwrap();
    let text = fs::read_to_string(first.path().join("settings.json")).unwrap();
    assert!(!text.contains("update_channel"), "{text}");

    let (loaded, backup) = easy_harvest_store::settings::load(first.path());
    assert!(backup.is_none());
    let second = tempfile::tempdir().unwrap();
    let mut reloaded = loaded;
    reloaded.data_dir = second.path().to_path_buf();
    easy_harvest_store::settings::save(&reloaded).unwrap();
    let again = fs::read_to_string(second.path().join("settings.json")).unwrap();
    assert_eq!(text, again);
}

#[test]
fn settings_with_the_test_channel_write_the_field_and_reload_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = sample_settings(dir.path());
    settings.update_channel = UpdateChannel::Test;
    easy_harvest_store::settings::save(&settings).unwrap();

    let json: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(json["update_channel"], "test");
    let (loaded, backup) = easy_harvest_store::settings::load(dir.path());
    assert!(backup.is_none());
    assert_eq!(loaded.update_channel, UpdateChannel::Test);
}

#[test]
fn legacy_holiday_days_is_read_and_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let mut value: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture_dir().join("settings.json")).unwrap()).unwrap();
    value["carryover"]["2026"]["holiday_days"] = serde_json::json!(2.5);
    fs::write(
        dir.path().join("settings.json"),
        serde_json::to_string_pretty(&value).unwrap(),
    )
    .unwrap();

    let (settings, backup) = easy_harvest_store::settings::load(dir.path());
    assert!(backup.is_none());
    assert_eq!(
        settings.carryover[&2026].legacy_holiday_days.to_bits(),
        2.5f64.to_bits()
    );
    easy_harvest_store::settings::save(&settings).unwrap();
    let rewritten = fs::read_to_string(dir.path().join("settings.json")).unwrap();
    assert!(!rewritten.contains("\"holiday_days\""));
}

#[test]
fn legacy_project_budgets_migrate_to_the_year_keyed_format() {
    let work = tempfile::tempdir().unwrap();
    copy_tree(&legacy_fixture_dir(), work.path());

    let (mut store, backup) = easy_harvest_store::project_budgets::load(
        work.path(),
        easy_harvest_core::time::Date::new(2026, 12, 31).unwrap(),
    );
    assert!(backup.is_none());
    assert_eq!(store.next_id, 3);
    // The migration files the budgets under the year of `today`.
    assert_eq!(store.years.keys().copied().collect::<Vec<_>>(), [2026]);
    let budgets = store.years.values().next().unwrap();
    assert_eq!(budgets.len(), 2);
    assert_eq!(budgets[0].name, "Budget A");
    assert_eq!(budgets[0].budget_hours.to_bits(), 120.5f64.to_bits());
    assert_eq!(budgets[0].project_ids, [1001, 1002]);
    assert_eq!(budgets[0].task_ids, [2001]);
    assert_eq!(budgets[1].task_ids, Vec::<i64>::new());

    store.save(work.path()).unwrap();
    let rewritten: serde_json::Value =
        serde_json::from_slice(&fs::read(work.path().join("project_budgets.json")).unwrap())
            .unwrap();
    assert!(rewritten.get("budgets").is_none());
    assert!(rewritten["years"].is_object());
    assert!(!rewritten.to_string().contains("start_date"));
}

#[test]
fn work_day_fixture_keeps_seconds_and_open_break() {
    let (store, backup) = WorkDayStore::load(&fixture_dir(), 2026, 3);
    assert!(backup.is_none());
    let day = store.get(Date::new(2026, 3, 2).unwrap()).unwrap();
    assert_eq!(day.start_time.unwrap().to_string(), "08:03:27");
    assert_eq!(day.breaks.len(), 2);
    assert!(day.breaks[1].end.is_none());
}

#[test]
fn split_fixture_reads_flags_and_offsets() {
    let (store, backup) = WorkDayStore::load(&fixture_dir(), 2026, 10);
    assert!(backup.is_none());
    let zurich = Zone::named("Europe/Zurich").unwrap();
    let later = zurich
        .instant(
            Date::new(2026, 11, 1).unwrap(),
            Time::new(12, 0, 0).unwrap(),
            None,
        )
        .unwrap();
    let day = |d| store.get(Date::new(2026, 10, d).unwrap()).unwrap();
    assert_eq!(day(24).day_end(), Some(DayEnd::Midnight));
    assert_eq!(
        day(24).breaks[0].end_stamp().unwrap().value,
        DayEnd::Midnight
    );
    assert_eq!(day(24).worked_hours(later, &zurich), 1.5);
    // 00:00 at +02:00 to 04:00 at +01:00 is 5 h, less a 15 min break.
    assert_eq!(day(25).worked_hours(later, &zurich), 4.75);
    assert_eq!(day(26).worked_hours(later, &zurich), 8.0);
}

/// An app version from before the split reads the split month: every day and break has an
/// end (a split day ends at 23:59:59), and writing it back drops the new fields cleanly.
#[test]
fn older_version_reads_split_fixture_as_ended_days() {
    #[derive(serde::Deserialize, serde::Serialize)]
    struct OldBreak {
        start: Time,
        end: Option<Time>,
    }
    #[derive(serde::Deserialize, serde::Serialize)]
    struct OldWorkDay {
        date: Date,
        start_time: Option<Time>,
        breaks: Vec<OldBreak>,
        end_time: Option<Time>,
    }
    let text = fs::read_to_string(fixture_dir().join("work_days/2026-10.json")).unwrap();
    let old: std::collections::BTreeMap<Date, OldWorkDay> = serde_json::from_str(&text).unwrap();
    assert_eq!(old.len(), 3);
    assert!(
        old.values()
            .all(|d| d.end_time.is_some() && d.breaks.iter().all(|b| b.end.is_some()))
    );
    assert_eq!(
        old[&Date::new(2026, 10, 24).unwrap()]
            .end_time
            .unwrap()
            .to_string(),
        "23:59:59"
    );

    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("work_days")).unwrap();
    fs::write(
        dir.path().join("work_days/2026-10.json"),
        serde_json::to_string_pretty(&old).unwrap(),
    )
    .unwrap();
    let (store, backup) = WorkDayStore::load(dir.path(), 2026, 10);
    assert!(backup.is_none());
    let d24 = store.get(Date::new(2026, 10, 24).unwrap()).unwrap();
    assert_eq!(d24.day_end(), Some(DayEnd::At(Time::LAST_SECOND)));
    assert_eq!(store.all_days().count(), 3);
    for (date, was) in &old {
        let day = store.get(*date).unwrap();
        assert_eq!(day.start_time, was.start_time, "{date}");
        assert_eq!(day.end_time, was.end_time, "{date}");
        assert!(
            day.start_offset.is_none() && day.end_offset.is_none(),
            "{date}"
        );
        assert!(!day.ends_at_midnight, "{date}");
        assert_eq!(day.breaks.len(), was.breaks.len(), "{date}");
        for (b, ob) in day.breaks.iter().zip(&was.breaks) {
            assert_eq!(b.start, ob.start, "{date}");
            assert_eq!(b.end, ob.end, "{date}");
            assert!(b.start_offset.is_none() && b.end_offset.is_none(), "{date}");
            assert!(!b.ends_at_midnight, "{date}");
        }
    }
}

#[test]
fn midnight_split_since_round_trips_and_is_absent_when_unset() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = sample_settings(dir.path());
    settings.midnight_split_since = Date::new(2026, 12, 17);
    easy_harvest_store::settings::save(&settings).unwrap();
    let text = fs::read_to_string(dir.path().join("settings.json")).unwrap();
    assert!(
        text.contains(r#""midnight_split_since": "2026-12-17""#),
        "{text}"
    );
    let (loaded, backup) = easy_harvest_store::settings::load(dir.path());
    assert!(backup.is_none());
    assert_eq!(loaded.midnight_split_since, Date::new(2026, 12, 17));

    let unset = tempfile::tempdir().unwrap();
    easy_harvest_store::settings::save(&sample_settings(unset.path())).unwrap();
    let text = fs::read_to_string(unset.path().join("settings.json")).unwrap();
    assert!(!text.contains("midnight_split_since"), "{text}");
}

#[test]
fn pensum_history_since_round_trips_and_is_absent_when_unset() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = sample_settings(dir.path());
    settings.pensum_history_since = Date::new(2026, 12, 22);
    easy_harvest_store::settings::save(&settings).unwrap();
    let text = fs::read_to_string(dir.path().join("settings.json")).unwrap();
    assert!(
        text.contains(r#""pensum_history_since": "2026-12-22""#),
        "{text}"
    );
    let (loaded, problem) = easy_harvest_store::settings::load(dir.path());
    assert!(problem.is_none());
    assert_eq!(loaded.pensum_history_since, Date::new(2026, 12, 22));

    settings.pensum_history_since = None;
    easy_harvest_store::settings::save(&settings).unwrap();
    assert_eq!(
        fs::read(dir.path().join("settings.json")).unwrap(),
        fs::read(fixture_dir().join("settings.json")).unwrap()
    );
}

/// v1.13.0 reads settings with the marker and saves them: only the marker is gone.
#[test]
fn an_older_version_drops_only_pensum_history_since() {
    /// The fields v1.13.0 writes, in its order.
    #[derive(serde::Deserialize, serde::Serialize)]
    struct OldSettings {
        account_id: String,
        total_weekly_hours: f64,
        work_percentage: f64,
        default_break_minutes: u32,
        total_holiday_days_per_year: u32,
        carryover: std::collections::BTreeMap<i32, YearCarryover>,
        holiday_task_ids: Vec<i64>,
        first_work_day: Option<Date>,
        team_lead_mode: bool,
        admin_hint_dismissed: bool,
        harvest_web_address: Option<String>,
        #[serde(default, skip_serializing_if = "UpdateChannel::is_stable")]
        update_channel: UpdateChannel,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        midnight_split_since: Option<Date>,
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut settings = sample_settings(dir.path());
    settings.update_channel = UpdateChannel::Test;
    settings.midnight_split_since = Date::new(2026, 12, 17);
    easy_harvest_store::settings::save(&settings).unwrap();
    let without = fs::read_to_string(&path).unwrap();
    settings.pensum_history_since = Date::new(2026, 12, 22);
    easy_harvest_store::settings::save(&settings).unwrap();
    let with = fs::read_to_string(&path).unwrap();
    assert_ne!(with, without);

    let old: OldSettings = from_json(&with);
    assert_eq!(serde_json::to_string_pretty(&old).unwrap(), without);
}

#[test]
fn settings_without_optional_fields_round_trip() {
    let first = tempfile::tempdir().unwrap();
    let second = tempfile::tempdir().unwrap();
    let mut settings = sample_settings(first.path());
    settings.first_work_day = None;
    settings.harvest_web_address = None;
    settings.carryover.clear();
    easy_harvest_store::settings::save(&settings).unwrap();
    let written = fs::read_to_string(first.path().join("settings.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert!(json["first_work_day"].is_null());
    assert!(json["harvest_web_address"].is_null());

    let (mut loaded, backup) = easy_harvest_store::settings::load(first.path());
    assert!(backup.is_none());
    assert_eq!(loaded.first_work_day, None);
    assert_eq!(loaded.harvest_web_address, None);
    loaded.data_dir = second.path().to_path_buf();
    easy_harvest_store::settings::save(&loaded).unwrap();
    assert_eq!(
        fs::read_to_string(second.path().join("settings.json")).unwrap(),
        written
    );
}

#[test]
fn work_day_month_accepts_only_month_files() {
    assert_eq!(work_day_month("2026-03.json"), Some((2026, 3)));
    assert_eq!(work_day_month("2026-03.json.corrupt"), None);
    assert_eq!(work_day_month("2026-3.json"), None);
    assert_eq!(work_day_month("notes.json"), None);
    assert_eq!(work_day_month("2026-03.corrupt"), None);
}

#[test]
fn fixtures_hold_no_secrets() {
    for rel in ["settings.json", "bootstrap.json"] {
        let text = fs::read_to_string(fixture_dir().join(rel))
            .unwrap()
            .to_lowercase();
        assert!(!text.contains("token"), "{rel}");
    }
}

/// Owner-run check against a copy of a real data directory:
/// `EASY_HARVEST_FORMAT_DIR=<copy> cargo test --test persisted_format -- --ignored real_data_round_trips`.
/// Reads only; works on a copy in a temporary directory and writes nowhere else.
#[test]
#[ignore = "needs EASY_HARVEST_FORMAT_DIR pointing at a copy of a data directory"]
fn real_data_round_trips() {
    let source = std::env::var_os("EASY_HARVEST_FORMAT_DIR")
        .expect("EASY_HARVEST_FORMAT_DIR must name a data directory");
    let work = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    copy_tree(Path::new(&source), work.path());

    let bad = round_trip(work.path(), out.path());
    assert!(bad.is_empty(), "files that changed on round trip: {bad:?}");
}
