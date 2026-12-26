use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::holidays::YearCarryover;
use crate::time::Date;

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

/// Which releases the update check offers.
///
/// A value this version does not know reads as `Stable`: a newer version on another computer may
/// write one, and the rest of the settings must stay usable.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", from = "String")]
pub enum UpdateChannel {
    /// Stable releases only.
    #[default]
    Stable,
    /// Stable releases and test (`-beta.N`) versions.
    Test,
}

impl UpdateChannel {
    /// Whether this is the default channel (used to omit it from the saved file).
    #[expect(
        clippy::trivially_copy_pass_by_ref,
        reason = "serde's `skip_serializing_if` calls it with a reference"
    )]
    pub const fn is_stable(&self) -> bool {
        matches!(self, Self::Stable)
    }
}

impl From<String> for UpdateChannel {
    fn from(name: String) -> Self {
        match name.as_str() {
            "test" => Self::Test,
            _ => Self::Stable,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    pub account_id: String,

    /// Runtime-only — always set by `store::settings::load_checked`, never serialised.
    #[serde(skip)]
    pub data_dir: PathBuf,

    /// Total contracted weekly hours before applying the work percentage.
    /// e.g. 41.0 for a standard Swiss 41-hour week.
    #[serde(default = "default_total_weekly_hours")]
    pub total_weekly_hours: f64,

    /// The pensum as versions before 1.14 know it, 0 to 1. Like all `old_…` fields it is read once,
    /// at the import of `employment.json`, and then stays as it is for those versions.
    #[serde(default = "default_work_percentage", rename = "work_percentage")]
    pub old_work_percentage: f64,

    pub default_break_minutes: u32,

    /// The vacation days per year, the same for full- and part-time.
    #[serde(
        default = "default_holiday_days",
        rename = "total_holiday_days_per_year"
    )]
    pub old_vacation_days_per_year: u32,

    /// By the year that starts with them.
    #[serde(default, rename = "carryover")]
    pub old_carryover: BTreeMap<i32, YearCarryover>,

    pub holiday_task_ids: Vec<i64>,

    #[serde(default, rename = "first_work_day")]
    pub old_first_work_day: Option<Date>,

    /// Enables the Team tab and Team management section in Settings.
    /// Manual toggle only — the Harvest "manager" access role is per-project,
    /// not a reliable "is a team lead" signal, so this is never auto-detected.
    #[serde(default)]
    pub team_lead_mode: bool,

    /// Whether the user dismissed the "you have Harvest Administrator
    /// access — enable Team Lead mode?" hint. Harvest Administrator access
    /// (unlike the per-project "manager" role) is a reliable company-wide
    /// signal, so this hint is shown once and remembered rather than
    /// re-prompting on every launch.
    #[serde(default)]
    pub admin_hint_dismissed: bool,

    /// Harvest web address, e.g. `https://acme.harvestapp.com` — used to
    /// link the unsubmitted-weeks banner to the web timesheet. Entered by the
    /// user, or filled once from `GET /v2/company` for admins.
    #[serde(default)]
    pub harvest_web_address: Option<String>,

    /// Which releases the update check offers.
    /// Written only for `Test`, so files of users who never enabled it stay unchanged.
    #[serde(default, skip_serializing_if = "UpdateChannel::is_stable")]
    pub update_channel: UpdateChannel,

    /// The day the first version with the midnight split started; open records dated
    /// before it are not split. Written once through [`Settings::mark_split_since`]; absent
    /// from the file while unset, so files written before stay unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub midnight_split_since: Option<Date>,

    /// The day this version noted that `employment.json` holds the facts. Versions before 1.14
    /// drop it when they save, which shows that one is still used with the folder. Only a mark: no
    /// figure depends on it. Absent from the file while unset, so files written before stay unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub employment_since: Option<Date>,

    /// Whether the app is registered to launch at login.
    /// Runtime-only: `store::settings::load_checked` leaves it `false`; the app sets it from the OS
    /// autostart state at start-up. Not persisted to JSON.
    #[serde(skip)]
    pub autostart: bool,
}

fn default_total_weekly_hours() -> f64 {
    41.0
}

fn default_work_percentage() -> f64 {
    1.0
}

fn default_holiday_days() -> u32 {
    25
}

impl Settings {
    /// Settings stored in `data_dir`, every other field at its default.
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            account_id: String::new(),
            data_dir,
            total_weekly_hours: default_total_weekly_hours(),
            old_work_percentage: default_work_percentage(),
            default_break_minutes: 60,
            old_vacation_days_per_year: default_holiday_days(),
            old_carryover: BTreeMap::new(),
            holiday_task_ids: Vec::new(),
            old_first_work_day: None,
            team_lead_mode: false,
            admin_hint_dismissed: false,
            harvest_web_address: None,
            update_channel: UpdateChannel::Stable,
            midnight_split_since: None,
            employment_since: None,
            autostart: false,
        }
    }

    /// Records `today` as the day splitting began, unless a day is already recorded.
    /// Returns whether the field changed (and the settings need saving).
    pub fn mark_split_since(&mut self, today: Date) -> bool {
        if self.midnight_split_since.is_some() {
            return false;
        }
        self.midnight_split_since = Some(today);
        true
    }

    /// The settings as the app uses them after loading: a `total_weekly_hours` that is out of range
    /// or no number is reset to its default, and every other field is kept.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        if self.total_weekly_hours.is_nan() || !(0.0..=168.0).contains(&self.total_weekly_hours) {
            self.total_weekly_hours = default_total_weekly_hours();
        }
        self
    }
}

/// Every field at its default and an empty data folder. Production code names the folder:
/// [`Settings::new`], or the store's defaults with the default data folder. Test-only: feature
/// `test-util` gives it to the tests of dependent crates.
#[cfg(any(test, feature = "test-util"))]
impl Default for Settings {
    fn default() -> Self {
        Self::new(PathBuf::new())
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn team_lead_mode_defaults_to_false() {
        assert!(!Settings::default().team_lead_mode);
    }

    #[test]
    fn admin_hint_dismissed_defaults_to_false() {
        assert!(!Settings::default().admin_hint_dismissed);
    }

    #[test]
    fn old_settings_files_load_without_web_address() {
        // A settings.json written before the field existed.
        let json = r#"{"account_id":"1","default_break_minutes":60,"holiday_task_ids":[]}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert_eq!(s.harvest_web_address, None);
        assert_eq!(Settings::default().harvest_web_address, None);
    }

    #[test]
    fn mark_split_since_writes_once() {
        let mut s = Settings::default();
        assert!(s.mark_split_since(Date::new(2026, 12, 17).unwrap()));
        assert!(!s.mark_split_since(Date::new(2026, 12, 18).unwrap()));
        assert_eq!(s.midnight_split_since, Date::new(2026, 12, 17));
    }

    #[test]
    fn an_unknown_update_channel_reads_as_stable_and_keeps_the_other_settings() {
        let read = |channel: &str| -> Settings {
            serde_json::from_value(serde_json::json!({
                "account_id": "4711",
                "default_break_minutes": 60,
                "holiday_task_ids": [],
                "total_weekly_hours": 38.5,
                "update_channel": channel,
            }))
            .unwrap()
        };
        let unknown = read("nightly");
        assert_eq!(unknown.update_channel, UpdateChannel::Stable);
        assert_eq!(unknown.total_weekly_hours, 38.5);
        assert_eq!(read("test").update_channel, UpdateChannel::Test);
    }

    #[test]
    fn update_channel_defaults_to_stable() {
        assert_eq!(Settings::default().update_channel, UpdateChannel::Stable);
    }

    #[test]
    fn new_names_the_data_folder_and_defaults_the_rest() {
        let s = Settings::new(PathBuf::from("some/folder"));
        assert_eq!(s.data_dir, PathBuf::from("some/folder"));
        assert_eq!(s.total_weekly_hours, 41.0);
        assert_eq!(s.old_work_percentage, 1.0);
        assert_eq!(s.default_break_minutes, 60);
        assert_eq!(s.old_vacation_days_per_year, 25);
        assert!(s.account_id.is_empty() && s.old_carryover.is_empty() && !s.autostart);
    }

    #[test]
    fn normalized_resets_an_impossible_week_and_keeps_the_rest() {
        for hours in [200.0, -1.0, f64::NAN] {
            let s = Settings {
                account_id: "keep".into(),
                total_weekly_hours: hours,
                ..Default::default()
            }
            .normalized();
            assert_eq!(
                (s.account_id.as_str(), s.total_weekly_hours),
                ("keep", 41.0)
            );
        }
        let s = Settings {
            total_weekly_hours: 20.0,
            ..Default::default()
        };
        assert_eq!(s.normalized().total_weekly_hours, 20.0);
    }

    /// The next save would write another value into the file of an older version.
    #[test]
    fn normalized_leaves_the_fields_of_older_versions_alone() {
        let s = Settings {
            old_work_percentage: 1.5,
            old_first_work_day: Date::new(2025, 7, 1),
            ..Default::default()
        }
        .normalized();
        assert_eq!(s.old_work_percentage, 1.5);
        assert!(s.old_carryover.is_empty());
    }
}
