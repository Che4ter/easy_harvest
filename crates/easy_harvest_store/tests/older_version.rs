//! v1.13.0 reads the two files with the mark `employment_since` and saves them. Its types are copied
//! here with their fields in its order: only the mark is gone then, to the last byte.

use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::settings::UpdateChannel;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_core::time::Date;
use easy_harvest_store::Tracked;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize, serde::Serialize)]
struct OldSettings {
    account_id: String,
    total_weekly_hours: f64,
    work_percentage: f64,
    default_break_minutes: u32,
    total_holiday_days_per_year: u32,
    carryover: BTreeMap<i32, YearCarryover>,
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

#[derive(serde::Deserialize, serde::Serialize)]
struct OldMember {
    harvest_user_id: i64,
    display_name: String,
    work_percentage: f64,
    total_holiday_days_per_year: u32,
    holiday_task_ids: Vec<i64>,
    first_work_day: Option<Date>,
    carryover: BTreeMap<i32, YearCarryover>,
    overtime_adjustments: OvertimeAdjustmentStore,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct OldTeam {
    members: Vec<OldMember>,
}

const MARK: &str = r#""employment_since": "2026-12-22""#;

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/persisted")
}

#[test]
fn an_older_version_drops_only_employment_since() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut settings = easy_harvest_store::settings::load(&fixtures()).0;
    settings.data_dir = dir.path().to_path_buf();
    settings.update_channel = UpdateChannel::Test;
    settings.midnight_split_since = Date::new(2026, 12, 17);
    easy_harvest_store::settings::save(&settings).unwrap();
    let without = fs::read_to_string(&path).unwrap();
    settings.employment_since = Date::new(2026, 12, 22);
    easy_harvest_store::settings::save(&settings).unwrap();
    let with = fs::read_to_string(&path).unwrap();
    assert!(with.contains(MARK), "{with}");

    let old: OldSettings = serde_json::from_str(&with).unwrap();
    assert_eq!(serde_json::to_string_pretty(&old).unwrap(), without);
}

#[test]
fn an_older_version_drops_only_the_mark_of_the_team() {
    let name = "team_settings.json";
    let without = fs::read_to_string(fixtures().join(name)).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut team: TeamSettings = serde_json::from_str(&without).unwrap();
    team.employment_since = Date::new(2026, 12, 22);
    Tracked::from(team).save(dir.path()).unwrap();
    let with = fs::read_to_string(dir.path().join(name)).unwrap();
    assert!(with.contains(MARK), "{with}");

    let old: OldTeam = serde_json::from_str(&with).unwrap();
    assert_eq!(serde_json::to_string_pretty(&old).unwrap(), without);
}
