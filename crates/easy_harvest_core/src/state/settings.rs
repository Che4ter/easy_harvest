use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::holidays::{YearCarryover, effective_holiday_days};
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Settings {
    pub account_id: String,

    /// Runtime-only — always set by `store::settings::load`, never serialised.
    #[serde(skip)]
    pub data_dir: PathBuf,

    /// Total contracted weekly hours before applying the work percentage.
    /// e.g. 41.0 for a standard Swiss 41-hour week.
    #[serde(default = "default_total_weekly_hours")]
    pub total_weekly_hours: f64,

    /// Fraction of full-time employment (0.0–1.0). e.g. 0.8 = 80%.
    #[serde(default = "default_work_percentage")]
    pub work_percentage: f64,

    pub default_break_minutes: u32,

    /// Vacation days per year (same for full- and part-time; hours/day adjusts via
    /// `work_percentage`).
    #[serde(default = "default_holiday_days")]
    pub total_holiday_days_per_year: u32,

    /// Vacation days carried over from the previous year (positive = banked).
    /// Already adjusted for percentage — stored as absolute days.
    /// Keyed by the year the values are carried *into*.
    #[serde(default)]
    pub carryover: BTreeMap<i32, YearCarryover>,

    pub holiday_task_ids: Vec<i64>,

    /// Optional first day of employment.  If set and `year` matches, vacation
    /// entitlement is prorated by the fraction of the year actually worked.
    #[serde(default)]
    pub first_work_day: Option<Date>,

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

    /// The day year carryovers of zero were removed to be calculated again: versions before 1.14
    /// stored a zero when the request for a year failed. Written once; absent until then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zero_carryovers_checked: Option<Date>,

    /// Whether the app is registered to launch at login.
    /// Runtime-only: `store::settings::load` leaves it `false`; the app sets it from the OS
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
    /// Effective daily hours = (`total_weekly_hours` × `work_percentage`) / 5.
    pub fn expected_hours_per_day(&self) -> f64 {
        (self.total_weekly_hours * self.work_percentage) / 5.0
    }

    /// Effective weekly hours = `total_weekly_hours` × `work_percentage`.
    pub fn expected_hours_per_week(&self) -> f64 {
        self.total_weekly_hours * self.work_percentage
    }

    /// Total vacation days for the year, plus carryover.
    ///
    /// Part-time workers get the same number of vacation *days* as full-time;
    /// only the hours per day differ (handled by `expected_hours_per_day`).
    /// When `first_work_day` falls within `year`, entitlement is prorated by
    /// the fraction of the year actually worked.
    pub fn effective_holiday_days_for(&self, year: i32) -> f64 {
        effective_holiday_days(
            self.total_holiday_days_per_year,
            self.first_work_day,
            &self.carryover,
            self.expected_hours_per_day(),
            year,
        )
    }

    /// Overtime carryover hours for the given year (0.0 if not set).
    pub fn overtime_carryover_for(&self, year: i32) -> f64 {
        self.carryover.get(&year).map_or(0.0, |c| c.overtime_hours)
    }

    /// Check that numeric fields are within sane bounds.
    ///
    /// # Errors
    ///
    /// - Returns a message if `total_weekly_hours` or `work_percentage` is NaN, if `total_weekly_hours` is outside 0 to 168, or if `work_percentage` is outside 0.0 to 1.0.
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.total_weekly_hours.is_nan() || self.work_percentage.is_nan() {
            return Err("numeric settings must not be NaN");
        }
        if !(0.0..=168.0).contains(&self.total_weekly_hours) {
            return Err("total_weekly_hours must be between 0 and 168");
        }
        if !(0.0..=1.0).contains(&self.work_percentage) {
            return Err("work_percentage must be between 0.0 and 1.0");
        }
        Ok(())
    }
}

impl Settings {
    /// Settings stored in `data_dir`, every other field at its default.
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            account_id: String::new(),
            data_dir,
            total_weekly_hours: default_total_weekly_hours(),
            work_percentage: default_work_percentage(),
            default_break_minutes: 60,
            total_holiday_days_per_year: default_holiday_days(),
            carryover: BTreeMap::new(),
            holiday_task_ids: Vec::new(),
            first_work_day: None,
            team_lead_mode: false,
            admin_hint_dismissed: false,
            harvest_web_address: None,
            update_channel: UpdateChannel::Stable,
            midnight_split_since: None,
            zero_carryovers_checked: None,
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

    /// The settings as the app uses them after loading.
    ///
    /// An out-of-range or NaN `total_weekly_hours` or `work_percentage` is reset to its
    /// default; every other field is kept (clamp individual invalid fields rather
    /// than discarding the whole struct). When `first_work_day` is set and its year has no
    /// carryover entry, a zeroed one is inserted so the auto-compute chain has a known
    /// starting point; a user-defined value is never overwritten.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        if self.total_weekly_hours.is_nan() || !(0.0..=168.0).contains(&self.total_weekly_hours) {
            self.total_weekly_hours = default_total_weekly_hours();
        }
        if self.work_percentage.is_nan() || !(0.0..=1.0).contains(&self.work_percentage) {
            self.work_percentage = default_work_percentage();
        }
        if let Some(fwd) = self.first_work_day {
            self.carryover
                .entry(fwd.year())
                .or_insert_with(|| YearCarryover {
                    overtime_hours: 0.0,
                    holiday_hours: 0.0,
                    ..Default::default()
                });
        }
        self
    }
}

/// Every field at its default and an empty data folder. Production code names the folder:
/// [`Settings::new`], or the store's defaults with the default data folder. Test-only: feature
/// `test-utils` gives it to the tests of dependent crates.
#[cfg(any(test, feature = "test-utils"))]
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
    use crate::holidays::days_as_f64;

    #[test]
    fn test_expected_hours() {
        let s = Settings {
            total_weekly_hours: 41.0,
            work_percentage: 0.8,
            ..Default::default()
        };
        assert!((s.expected_hours_per_day() - 6.56).abs() < 1e-9);
        assert!((s.expected_hours_per_week() - 32.8).abs() < 1e-9);
    }

    #[test]
    fn test_expected_hours_full_time() {
        let s = Settings {
            total_weekly_hours: 41.0,
            work_percentage: 1.0,
            ..Default::default()
        };
        assert!((s.expected_hours_per_day() - 8.2).abs() < 1e-9);
    }

    #[test]
    fn test_effective_holiday_days_full_time() {
        let s = Settings {
            total_holiday_days_per_year: 25,
            work_percentage: 1.0,
            ..Default::default()
        };
        assert_eq!(s.effective_holiday_days_for(2026), 25.0);
    }

    #[test]
    fn test_effective_holiday_days_part_time() {
        let s = Settings {
            total_holiday_days_per_year: 25,
            work_percentage: 0.8,
            ..Default::default()
        };
        // Part-time workers get the same number of vacation days.
        assert_eq!(s.effective_holiday_days_for(2026), 25.0);
    }

    #[test]
    fn test_effective_holiday_days_with_carryover() {
        let mut carryover = std::collections::BTreeMap::new();
        // 3.5 days at 80% (6.56 h/day) = 22.96 h
        carryover.insert(
            2026,
            YearCarryover {
                holiday_hours: 22.96,
                overtime_hours: 0.0,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        let s = Settings {
            total_holiday_days_per_year: 25,
            work_percentage: 0.8,
            carryover,
            ..Default::default()
        };
        assert!((s.effective_holiday_days_for(2026) - 28.5).abs() < 1e-9);
    }

    #[test]
    fn test_effective_holiday_days_first_year_proration() {
        // Nov 15 is day 319 of 2025. Dec 31 is day 365.
        // days_worked = 365 - 319 + 1 = 47, days_in_year = 365.
        let s = Settings {
            total_holiday_days_per_year: 25,
            work_percentage: 0.8,
            first_work_day: Some(Date::new(2025, 11, 15).unwrap()),
            ..Default::default()
        };
        let expected = 25.0 * 47.0 / 365.0;
        assert!((s.effective_holiday_days_for(2025) - expected).abs() < 1e-9);
    }

    #[test]
    fn test_effective_holiday_days_non_first_year_unaffected() {
        let s = Settings {
            total_holiday_days_per_year: 25,
            work_percentage: 0.8,
            first_work_day: Some(Date::new(2025, 11, 15).unwrap()),
            ..Default::default()
        };
        // Post-employment years get full entitlement regardless of work_percentage.
        assert_eq!(s.effective_holiday_days_for(2026), 25.0);
        // years before employment started must return 0, not full entitlement.
        assert_eq!(s.effective_holiday_days_for(2024), 0.0);
    }

    #[test]
    fn test_effective_holiday_days_first_work_day_jan1_no_proration() {
        let s = Settings {
            total_holiday_days_per_year: 25,
            work_percentage: 1.0,
            first_work_day: Some(Date::new(2026, 1, 1).unwrap()),
            ..Default::default()
        };
        assert_eq!(s.effective_holiday_days_for(2026), 25.0);
    }

    #[test]
    fn test_validate_ok() {
        let s = Settings::default();
        s.validate().unwrap();
    }

    #[test]
    fn test_validate_bad_percentage() {
        let s = Settings {
            work_percentage: 1.5,
            ..Default::default()
        };
        assert!(s.validate().is_err());
    }

    #[test]
    fn test_validate_negative_hours() {
        let s = Settings {
            total_weekly_hours: -1.0,
            ..Default::default()
        };
        assert!(s.validate().is_err());
    }

    #[test]
    fn test_validate_nan() {
        let s = Settings {
            work_percentage: f64::NAN,
            ..Default::default()
        };
        assert!(s.validate().is_err());
    }

    #[test]
    fn test_carryover_cross_year_isolation() {
        // Carryover stored for 2025 must NOT appear when querying 2026.
        let mut carryover = std::collections::BTreeMap::new();
        // 5 days at 100% (8.2 h/day) = 41.0 h
        carryover.insert(
            2025,
            YearCarryover {
                holiday_hours: 41.0,
                overtime_hours: 10.0,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        let s = Settings {
            total_holiday_days_per_year: 25,
            carryover,
            ..Default::default()
        };
        assert_eq!(s.effective_holiday_days_for(2026), 25.0);
        assert_eq!(s.overtime_carryover_for(2026), 0.0);
        // The 2025 entry is still intact.
        assert!((s.effective_holiday_days_for(2025) - 30.0).abs() < 1e-9);
        assert_eq!(s.overtime_carryover_for(2025), 10.0);
    }

    #[test]
    fn test_carryover_multiple_years_independent() {
        // Two carryover entries — each year returns only its own values.
        let mut carryover = std::collections::BTreeMap::new();
        // 2 days at 100% (8.2 h/day) = 16.4 h; 3.5 days = 28.7 h
        carryover.insert(
            2025,
            YearCarryover {
                holiday_hours: 16.4,
                overtime_hours: 8.0,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        carryover.insert(
            2026,
            YearCarryover {
                holiday_hours: 28.7,
                overtime_hours: -4.0,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        let s = Settings {
            total_holiday_days_per_year: 25,
            carryover,
            ..Default::default()
        };
        assert!((s.effective_holiday_days_for(2025) - 27.0).abs() < 1e-9);
        assert_eq!(s.overtime_carryover_for(2025), 8.0);
        assert!((s.effective_holiday_days_for(2026) - 28.5).abs() < 1e-9);
        assert_eq!(s.overtime_carryover_for(2026), -4.0);
    }

    #[test]
    fn test_carryover_overwrite_replaces_existing_year() {
        // Inserting a new entry for the same year must replace the old one.
        let mut carryover = std::collections::BTreeMap::new();
        // 5 days at 100% (8.2 h/day) = 41.0 h
        carryover.insert(
            2026,
            YearCarryover {
                holiday_hours: 41.0,
                overtime_hours: 20.0,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        let mut s = Settings {
            total_holiday_days_per_year: 25,
            carryover,
            ..Default::default()
        };
        // Overwrite with corrected values: 3 days = 24.6 h
        s.carryover.insert(
            2026,
            YearCarryover {
                holiday_hours: 24.6,
                overtime_hours: 12.0,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        assert!((s.effective_holiday_days_for(2026) - 28.0).abs() < 1e-9);
        assert_eq!(s.overtime_carryover_for(2026), 12.0);
        assert_eq!(s.carryover.len(), 1);
    }

    #[test]
    fn test_effective_holiday_days_proration_plus_carryover() {
        // First-year proration should be computed from the base only;
        // carryover is added on top, independent of proration.
        // Start date: Jul 1, 2025. days_worked = 184 (Jul 1 → Dec 31 inclusive).
        // days_in_year = 365. base ≈ 25 * 184/365 ≈ 12.603.
        let fwd = Date::new(2025, 7, 1).unwrap();
        let year_end = Date::new(2025, 12, 31).unwrap();
        let year_start = Date::new(2025, 1, 1).unwrap();
        let days_in_year = year_start.days_until(year_end) + 1;
        let days_worked = fwd.days_until(year_end) + 1;
        let expected_base = 25.0 * days_as_f64(days_worked) / days_as_f64(days_in_year);

        let mut carryover = std::collections::BTreeMap::new();
        // 2 days at 100% (8.2 h/day) = 16.4 h
        carryover.insert(
            2025,
            YearCarryover {
                holiday_hours: 16.4,
                overtime_hours: 0.0,
                legacy_holiday_days: 0.0,
                is_user_defined: false,
            },
        );
        let s = Settings {
            total_holiday_days_per_year: 25,
            first_work_day: Some(fwd),
            carryover,
            ..Default::default()
        };
        let expected_total = expected_base + 2.0;
        assert!((s.effective_holiday_days_for(2025) - expected_total).abs() < 1e-9);
    }

    #[test]
    fn test_legacy_holiday_days_migration() {
        // Simulate loading an old JSON payload that has "holiday_days" (days, not hours).
        // After the rename the field maps to legacy_holiday_days; the effective calculation
        // must use it directly as a days value without any EPD conversion.
        let json = r#"{
            "2025": { "holiday_days": 2.5, "overtime_hours": 4.0 }
        }"#;
        let carryover: std::collections::BTreeMap<i32, YearCarryover> =
            serde_json::from_str(json).unwrap();

        let s = Settings {
            carryover,
            total_weekly_hours: 41.0,
            work_percentage: 0.8,
            total_holiday_days_per_year: 25,
            ..Default::default()
        };

        // Legacy value should be used as-is in days; no EPD division.
        // 25 base + 2.5 legacy days = 27.5
        assert!((s.effective_holiday_days_for(2025) - 27.5).abs() < 1e-9);
        // Overtime carryover must still work normally.
        assert!((s.overtime_carryover_for(2025) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn test_modern_holiday_hours_not_treated_as_legacy() {
        // When holiday_hours is set, it must be divided by EPD — not treated as days.
        let epd = 41.0 * 0.8 / 5.0; // 6.56h/day
        let holiday_hours = 2.0 * epd; // 2 days worth of hours

        let json =
            format!(r#"{{"2025": {{"holiday_hours": {holiday_hours}, "overtime_hours": 0.0}}}}"#);
        let carryover: std::collections::BTreeMap<i32, YearCarryover> =
            serde_json::from_str(&json).unwrap();

        let s = Settings {
            carryover,
            total_weekly_hours: 41.0,
            work_percentage: 0.8,
            total_holiday_days_per_year: 25,
            ..Default::default()
        };

        // 25 + 2.0 days (converted from hours)
        assert!((s.effective_holiday_days_for(2025) - 27.0).abs() < 1e-9);
    }

    #[test]
    fn effective_holiday_days_matches_method_for_prorated_first_year() {
        let mut carryover = BTreeMap::new();
        carryover.insert(
            2025,
            YearCarryover {
                holiday_hours: 13.12,
                ..Default::default()
            },
        );
        let fwd = Date::new(2025, 7, 1).unwrap();
        let direct = effective_holiday_days(25, Some(fwd), &carryover, 8.2, 2025);

        let s = Settings {
            total_holiday_days_per_year: 25,
            first_work_day: Some(fwd),
            carryover,
            total_weekly_hours: 41.0,
            work_percentage: 1.0,
            ..Default::default()
        };
        assert!((direct - s.effective_holiday_days_for(2025)).abs() < 1e-9);
    }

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
        assert_eq!(s.work_percentage, 1.0);
        assert_eq!(s.default_break_minutes, 60);
        assert_eq!(s.total_holiday_days_per_year, 25);
        assert!(s.account_id.is_empty() && s.carryover.is_empty() && !s.autostart);
    }

    #[test]
    fn normalized_resets_out_of_range_numbers_and_keeps_the_rest() {
        let s = Settings {
            account_id: "keep".into(),
            total_weekly_hours: 200.0,
            work_percentage: f64::NAN,
            ..Default::default()
        }
        .normalized();
        assert_eq!(s.account_id, "keep");
        assert_eq!(s.total_weekly_hours, 41.0);
        assert_eq!(s.work_percentage, 1.0);
        let s = Settings {
            total_weekly_hours: 20.0,
            work_percentage: 0.5,
            ..Default::default()
        }
        .normalized();
        assert_eq!((s.total_weekly_hours, s.work_percentage), (20.0, 0.5));
    }

    #[test]
    fn normalized_seeds_the_first_year_carryover_without_overwriting() {
        let fwd = Date::new(2025, 7, 1).unwrap();
        let s = Settings {
            first_work_day: Some(fwd),
            ..Default::default()
        }
        .normalized();
        let seeded = s.carryover.get(&2025).expect("seeded entry");
        assert_eq!((seeded.overtime_hours, seeded.holiday_hours), (0.0, 0.0));

        let mut carryover = BTreeMap::new();
        carryover.insert(
            2025,
            YearCarryover {
                overtime_hours: 3.0,
                is_user_defined: true,
                ..Default::default()
            },
        );
        let s = Settings {
            first_work_day: Some(fwd),
            carryover,
            ..Default::default()
        }
        .normalized();
        assert_eq!(s.overtime_carryover_for(2025), 3.0);
        assert!(Settings::default().normalized().carryover.is_empty());
    }
}
