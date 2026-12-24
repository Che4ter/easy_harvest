use super::super::drawn::shown;
use super::super::harvest_stub::{
    NOBODY, carryover_answer, client, entry, finish, no_entries, stub,
};
use super::super::setup::tests::{open_work, open_work_fields};
use super::super::tasks::{balance_end_for_year, year_balance_and_holidays};
use super::super::{
    Clock, HolidayStats, SettingsMsg, SetupMsg, StatsMsg, TeamMsg, VacationMsg, WorkDayMsg,
    YearBalance,
};
use super::*;
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::PensumChange;
use easy_harvest_core::state::pensum_history::ComputedCarryover;
use easy_harvest_core::stats::PeriodStats;
use easy_harvest_core::time::{Time, Timestamp, Zone};
use std::collections::BTreeMap;
use std::path::Path;

/// What v1.13.0 left behind: 80 % with a typed carryover and a computed one.
const SETTINGS: &str = r#"{
  "account_id": "1",
  "total_weekly_hours": 41.0,
  "work_percentage": 0.8,
  "default_break_minutes": 60,
  "total_holiday_days_per_year": 25,
  "carryover": {
    "2023": { "holiday_hours": 0.0, "overtime_hours": 0.0, "is_user_defined": false },
    "2024": { "holiday_hours": 13.12, "overtime_hours": 5.5, "is_user_defined": true },
    "2025": { "holiday_hours": 32.8, "overtime_hours": -3.25, "is_user_defined": false }
  },
  "holiday_task_ids": [99],
  "first_work_day": "2023-03-01",
  "team_lead_mode": true,
  "midnight_split_since": "2024-12-01",
  "zero_carryovers_checked": "2024-12-01"
}"#;

/// A member at 50 % whose computed carryover is still in the days of an older version.
const TEAM: &str = r#"{
  "members": [
    {
      "harvest_user_id": 9,
      "display_name": "Sam",
      "work_percentage": 0.5,
      "total_holiday_days_per_year": 20,
      "holiday_task_ids": [99],
      "first_work_day": "2024-07-01",
      "carryover": {
        "2024": { "holiday_hours": 0.0, "overtime_hours": 0.0, "is_user_defined": false },
        "2025": { "holiday_days": 3.0, "overtime_hours": 1.5, "is_user_defined": false }
      },
      "overtime_adjustments": { "next_id": 0, "years": {} }
    }
  ]
}"#;

pub(in crate::app) const HISTORY: &str = "pensum_history.json";
const SAM: Person = Person::Member(9);

pub(in crate::app) fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

fn pct(percent: f64) -> Percentage {
    Percentage::new(percent / 100.0).unwrap()
}

fn noon(date: Date) -> Timestamp {
    let time = Time::new(12, 0, 0).unwrap();
    Zone::utc().instant(date, time, None).unwrap()
}

/// A data folder as v1.13.0 left it.
pub(in crate::app) fn old_folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), SETTINGS).unwrap();
    std::fs::write(dir.path().join("team_settings.json"), TEAM).unwrap();
    dir
}

/// The app as startup leaves it on `date`, with the profile of user 1 loaded.
pub(in crate::app) fn started_on(dir: &Path, date: Date) -> EasyHarvest {
    let bootstrap = super::super::BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    let at = noon(date);
    let zone = Zone::utc();
    let stores = super::super::load_startup_stores(&bootstrap, None, (at, &zone), false);
    let mut app = EasyHarvest::test_instance(dir);
    app.clock = Clock::Fixed(at);
    app.now = zone.local(at);
    app.current_date = date;
    app.midnight = super::super::MidnightState::new(date);
    app.settings = stores.settings;
    app.settings_seen = stores.settings_seen;
    app.settings_writes = stores.settings_writes;
    app.team_settings = stores.team_settings;
    app.pensum = stores.pensum;
    app.error_banner = stores.banner;
    app.client = Some(client(NOBODY));
    app.harvest_user_id = Some(1);
    app.start_with_loaded_history();
    app.recompute_expected_hours();
    app
}

fn started(dir: &Path) -> EasyHarvest {
    started_on(dir, d(2025, 1, 15))
}

pub(in crate::app) fn read(dir: &Path, name: &str) -> Vec<u8> {
    std::fs::read(dir.join(name)).unwrap()
}

pub(in crate::app) fn json(dir: &Path, name: &str) -> serde_json::Value {
    serde_json::from_slice(&read(dir, name)).unwrap()
}

/// Every file of the folder with its bytes and the time of its last write.
pub(in crate::app) fn state_of(
    dir: &Path,
) -> Vec<(std::path::PathBuf, std::time::SystemTime, Vec<u8>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|file| file.unwrap())
        .filter(|file| file.file_type().unwrap().is_file())
        .map(|file| {
            let written = file.metadata().unwrap().modified().unwrap();
            (file.path(), written, std::fs::read(file.path()).unwrap())
        })
        .collect();
    files.sort();
    files
}

/// What is there of a file that is still being synced.
pub(in crate::app) fn half_of(text: &str) -> &str {
    text.split_at(text.len() / 2).0
}

/// What v1.14 leaves out or an older version changes in a JSON file of the folder.
fn edit(dir: &Path, name: &str, change: impl FnOnce(&mut serde_json::Value)) {
    let mut value = json(dir, name);
    change(&mut value);
    std::fs::write(dir.join(name), serde_json::to_vec_pretty(&value).unwrap()).unwrap();
}

/// What the form of a later version does: `percent` from `date` on.
fn plan(app: &mut EasyHarvest, who: Person, date: Date, percent: f64) {
    app.change_history(|history| {
        let changes = &mut entry_mut(history, who).unwrap().pensum.changes;
        changes.insert(
            date,
            PensumChange {
                percentage: pct(percent),
            },
        );
    })
    .unwrap();
    app.copy_pensum_to_old_fields();
}

/// Enters `percent` in the row of the list that is in force today, and saves it.
pub(in crate::app) fn set_in_force(
    app: &mut EasyHarvest,
    who: Person,
    percent: &str,
) -> Task<Message> {
    let mut rows = app.pensum_rows(who).into_iter();
    let now = rows.find(|row| row.mark == Some(super::form::RowMark::Now));
    let row = now.expect("a row is in force").row;
    for msg in [
        PensumMsg::EditOpen(who, row),
        PensumMsg::PercentageChanged(percent.into()),
    ] {
        send(app, Message::Pensum(msg));
    }
    app.update(Message::Pensum(PensumMsg::Save))
}

fn send(app: &mut EasyHarvest, message: Message) {
    drop(app.update(message));
}

fn read_clock_on(app: &mut EasyHarvest, date: Date) {
    app.clock = Clock::Fixed(noon(date));
    send(app, Message::WorkDay(WorkDayMsg::Tick));
}

const COMPUTED: ComputedCarryover = ComputedCarryover {
    vacation_days: 4.0,
    overtime_hours: 10.0,
    adopted: false,
    vacation_days_per_year: None,
    calculated_with: None,
};

/// The job of `who` starts, and its answer has the carryover `COMPUTED` into each of `years`.
fn calculate(app: &mut EasyHarvest, who: Person, years: &[i32]) {
    drop(app.start_carryover_job(who));
    let years = years.iter().map(|&year| (year, COMPUTED)).collect();
    let answer = carryover_answer(app, who, years);
    send(app, answer);
}

fn year_result() -> (YearBalance, HolidayStats) {
    let balance = YearBalance {
        period: PeriodStats {
            total_hours: 1604.0,
            expected_hours: 1600.0,
            balance_hours: 4.0,
            working_days_expected: 250,
            days_with_entries: 250,
        },
        carryover_hours: 6.0,
        manual_adjustments_hours: 0.0,
        total_balance: 10.0,
    };
    let holidays = HolidayStats {
        days_taken: 21.0,
        days_remaining: 4.0,
        total_days: 25.0,
    };
    (balance, holidays)
}

/// The total balance, the remaining and all vacation days, and the days carried into `year`.
fn figures(app: &EasyHarvest, who: Person, year: i32) -> [f64; 4] {
    let on = |id, day: &str, hours, task| entry(id, &format!("{year}-{day}"), hours, task, false);
    let entries = [
        on(1, "01-06", 8.0, 1),
        on(2, "01-07", 7.25, 1),
        on(3, "01-08", 6.56, 99),
        on(4, "01-10", 9.0, 1),
        on(5, "08-20", 4.1, 99),
    ];
    let inputs = app.year_inputs(who, year).unwrap();
    let end = balance_end_for_year(year, app.now.date());
    let (balance, holidays) = year_balance_and_holidays(&entries, year, end, &inputs);
    [
        balance.total_balance,
        holidays.days_remaining,
        holidays.total_days,
        inputs.carried.vacation_days,
    ]
}

// ── First start and adoption ─────────────────────────────────────────────────

/// The expected numbers were printed by v1.13.0 itself for this folder and these entries.
#[test]
fn the_first_start_changes_no_figure_of_v1_13_0() {
    let dir = old_folder();
    for start in ["first", "second"] {
        let app = started(dir.path());
        assert_eq!(app.error_banner, None, "{start}");
        let own = [
            (2024, [-1596.31, 25.375, 27.0, 1.999_999_999_999_999_8]),
            (
                2025,
                [-38.040_000_000_000_006, 28.375, 30.0, 4.999_999_999_999_999],
            ),
        ];
        for (year, expected) in own {
            assert_eq!(figures(&app, Person::Own, year), expected, "{start} {year}");
        }
        let sam = [
            (
                2024,
                [
                    -512.499_999_999_999_9,
                    7.454_644_808_743_17,
                    10.054_644_808_743_17,
                    0.0,
                ],
            ),
            (2025, [-8.689_999_999_999_994, 20.4, 23.0, 3.0]),
        ];
        for (year, expected) in sam {
            assert_eq!(figures(&app, SAM, year), expected, "{start} {year}");
        }
        assert!((app.cached_expected_hours - 6.56).abs() < 1e-9, "{start}");
    }
}

#[test]
fn the_first_start_takes_over_everyone_and_only_adds_the_marker_to_the_settings() {
    let dir = old_folder();
    drop(started(dir.path()));

    let history = json(dir.path(), HISTORY);
    let own = &history["own"];
    assert_eq!(own["initial"], 0.8);
    assert_eq!(own["mirrored"], 0.8);
    assert_eq!(own["carryover"]["2025"]["adopted"], true);
    assert_eq!(own["carryover"]["2025"]["overtime_hours"], -3.25);
    let typed = own["carryover"].get("2024");
    assert_eq!(typed, None, "typed entries stay in the old file only");
    let sam = &history["members"]["9"];
    assert_eq!(sam["initial"], 0.5);
    assert_eq!(sam["carryover"]["2025"]["vacation_days"], 3.0);

    let before: serde_json::Value = serde_json::from_str(SETTINGS).unwrap();
    let after = json(dir.path(), "settings.json");
    for (name, value) in before.as_object().unwrap() {
        assert_eq!(&after[name], value, "{name}");
    }
    assert_eq!(after["pensum_history_since"], "2025-01-15");
    assert_eq!(read(dir.path(), "team_settings.json"), TEAM.as_bytes());

    let written = state_of(dir.path());
    drop(started(dir.path()));
    assert_eq!(
        state_of(dir.path()),
        written,
        "the next start writes nothing"
    );
}

#[test]
fn an_old_percentage_that_is_no_pensum_is_taken_over_as_100_and_stays_in_its_field() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |s| {
        s["work_percentage"] = 0.0.into();
    });
    let app = started(dir.path());
    assert_eq!(app.pensum_today(Person::Own), Percentage::FULL);
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.0);
}

#[test]
fn nobody_is_taken_over_without_the_file_that_describes_them() {
    let broken = |name: &str, how: &str| {
        let dir = old_folder();
        let file = dir.path().join(name);
        std::fs::remove_file(&file).unwrap();
        match how {
            "corrupt" => std::fs::write(&file, "{").unwrap(),
            "unreadable" => std::fs::create_dir(&file).unwrap(),
            _ => {}
        }
        dir
    };
    for how in ["missing", "corrupt", "unreadable"] {
        let dir = broken("settings.json", how);
        let mut app = started(dir.path());
        assert!(app.has_usable_history(), "{how}");
        assert_eq!(app.person_pensum(Person::Own), None, "{how}");
        read_clock_on(&mut app, d(2025, 1, 16));
        assert!(!dir.path().join(HISTORY).exists(), "{how}");

        let dir = broken("team_settings.json", how);
        let app = started(dir.path());
        assert!(app.person_pensum(Person::Own).is_some(), "{how}");
        assert_eq!(
            json(dir.path(), HISTORY)["members"],
            serde_json::json!({}),
            "{how}"
        );
    }
}

#[test]
fn a_history_beside_missing_settings_is_used_and_not_changed() {
    let dir = old_folder();
    let mut app = started(dir.path());
    // In force by the time the app starts without its settings.
    plan(&mut app, Person::Own, d(2025, 1, 20), 60.0);
    let history = read(dir.path(), HISTORY);
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    let app = started_on(dir.path(), d(2025, 1, 21));
    assert_eq!(app.pensum_today(Person::Own), pct(60.0));
    assert_eq!(app.settings.work_percentage, 0.6);
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
    assert_eq!(read(dir.path(), HISTORY), history);
    assert!(!dir.path().join("settings.json").exists());
}

// ── Older versions beside this one ───────────────────────────────────────────

#[test]
fn a_save_by_v1_13_0_that_drops_the_marker_keeps_the_history() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.6);
    let history = read(dir.path(), HISTORY);
    edit(dir.path(), "settings.json", |settings| {
        settings
            .as_object_mut()
            .unwrap()
            .remove("pensum_history_since");
        settings["default_break_minutes"] = 45.into();
    });

    let app = started_on(dir.path(), d(2025, 1, 20));
    assert_eq!(read(dir.path(), HISTORY), history);
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
    let settings = json(dir.path(), "settings.json");
    assert_eq!(settings["pensum_history_since"], "2025-01-20");
    assert_eq!(settings["default_break_minutes"], 45);
}

#[test]
fn a_pensum_changed_by_an_older_version_is_noticed_until_it_is_ignored() {
    for who in [Person::Own, SAM] {
        let dir = old_folder();
        drop(started(dir.path()));
        let old_field = |dir: &Path| match who {
            Person::Own => json(dir, "settings.json")["work_percentage"].clone(),
            Person::Member(_) => {
                json(dir, "team_settings.json")["members"][0]["work_percentage"].clone()
            }
        };
        match who {
            Person::Own => edit(dir.path(), "settings.json", |s| {
                s["work_percentage"] = 0.6.into();
            }),
            Person::Member(_) => edit(dir.path(), "team_settings.json", |t| {
                t["members"][0]["work_percentage"] = 0.6.into();
            }),
        }
        let before = started(old_folder().path()).pensum_today(who);

        let mut app = started(dir.path());
        assert_eq!(app.pensum_changed_outside(who), Some(pct(60.0)));
        assert_eq!(app.pensum_today(who), before, "the history stays in force");
        read_clock_on(&mut app, d(2025, 1, 16));
        assert_eq!(
            old_field(dir.path()),
            0.6,
            "left alone until it is dealt with"
        );
        assert_eq!(app.pensum_changed_outside(who), Some(pct(60.0)));

        send(&mut app, Message::Pensum(PensumMsg::IgnoreOutside(who)));
        assert_eq!(app.pensum_changed_outside(who), None);
        assert_eq!(old_field(dir.path()), before.share());
        assert_eq!(started(dir.path()).pensum_changed_outside(who), None);
    }
}

#[test]
fn a_change_to_the_same_pensum_settles_what_an_older_version_changed() {
    let dir = old_folder();
    drop(started(dir.path()));
    edit(dir.path(), "settings.json", |s| {
        s["work_percentage"] = 0.6.into();
    });
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 10), 70.0);
    assert_eq!(app.pensum_changed_outside(Person::Own), Some(pct(60.0)));
    plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
    assert_eq!(json(dir.path(), HISTORY)["own"]["mirrored"], 0.6);
}

/// The history is written first; a crash before the settings leaves the pensum of before.
#[test]
fn the_pensum_before_the_latest_change_is_not_a_change_from_outside() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
    edit(dir.path(), "settings.json", |s| {
        s["work_percentage"] = 0.8.into();
    });
    let app = started(dir.path());
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.6);
}

/// Another computer with this version saved both files; the settings are read on the next save.
#[test]
fn a_change_made_by_this_version_on_another_computer_is_not_reported() {
    let dir = old_folder();
    let [mut here, mut team_page, mut there] = [(); 3].map(|()| started(dir.path()));
    drop(set_in_force(&mut there, Person::Own, "60"));
    drop(set_in_force(&mut there, SAM, "70"));

    // Saves the team file and nothing in the history.
    send(&mut team_page, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    assert_eq!(team_page.pensum_changed_outside(SAM), None);
    assert_eq!(team_page.pensum_today(SAM), pct(70.0));

    send(
        &mut here,
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
    );
    assert_eq!(here.pensum_changed_outside(Person::Own), None);
    assert_eq!(here.pensum_today(Person::Own), pct(60.0));
}

#[test]
fn a_changed_row_reaches_the_old_field_and_the_next_start() {
    let dir = old_folder();
    let mut app = started(dir.path());
    drop(set_in_force(&mut app, Person::Own, "60"));
    drop(set_in_force(&mut app, SAM, "70"));

    assert_eq!(app.error_banner, None);
    for app in [app, started(dir.path())] {
        assert_eq!(app.pensum_today(Person::Own), pct(60.0));
        assert_eq!(app.pensum_today(SAM), pct(70.0));
        for who in [Person::Own, SAM] {
            assert_eq!(app.pensum_changed_outside(who), None, "{who:?}");
        }
    }
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.6);
    let team = json(dir.path(), "team_settings.json");
    assert_eq!(team["members"][0]["work_percentage"], 0.7);
}

#[test]
fn the_values_after_a_log_in_create_the_own_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started(dir.path());
    open_work_fields(&mut app);
    for msg in [SetupMsg::PensumChanged("80".into()), SetupMsg::FitsMe] {
        send(&mut app, Message::Setup(msg));
    }
    assert_eq!(app.setup.error, None);
    assert_eq!(json(dir.path(), HISTORY)["own"]["initial"], 0.8);
    let settings = json(dir.path(), "settings.json");
    assert_eq!(settings["work_percentage"], 0.8);
    assert_eq!(settings["pensum_history_since"], "2025-01-15");
}

// ── Midnight ─────────────────────────────────────────────────────────────────

#[test]
fn midnight_puts_a_planned_change_in_force_also_with_only_the_tray() {
    for is_visible in [true, false] {
        let dir = old_folder();
        let mut app = started(dir.path());
        app.window.visible = is_visible;
        plan(&mut app, Person::Own, d(2025, 1, 16), 50.0);
        plan(&mut app, SAM, d(2025, 1, 16), 100.0);
        assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.8);

        read_clock_on(&mut app, d(2025, 1, 16));
        assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.5);
        let team = json(dir.path(), "team_settings.json");
        assert_eq!(team["members"][0]["work_percentage"], 1.0);
        app.current_date = app.now.date();
        app.recompute_expected_hours();
        assert!((app.cached_expected_hours - 4.1).abs() < 1e-9);
    }
}

#[test]
fn the_day_target_follows_a_change_at_midnight() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 16), 50.0);
    app.window.visible = true;
    read_clock_on(&mut app, d(2025, 1, 16));
    // The page moves to the new day with the follow-up message.
    send(&mut app, Message::Nav(super::super::NavMsg::DateToday));
    assert!((app.cached_expected_hours - 4.1).abs() < 1e-9);
}

#[test]
fn days_asleep_over_two_changes_end_with_the_last_one() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 17), 50.0);
    plan(&mut app, Person::Own, d(2025, 1, 20), 90.0);
    read_clock_on(&mut app, d(2025, 1, 23));
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.9);
    assert_eq!(app.pensum_changed_outside(Person::Own), None);
}

#[test]
fn a_midnight_without_a_change_writes_no_file() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 6, 1), 50.0);
    // No past year has its mark, so that is settled at once.
    drop(app.start_carryover_job(Person::Own));
    let before = state_of(dir.path());
    for day in 16..=20 {
        read_clock_on(&mut app, d(2025, 1, day));
    }
    assert_eq!(state_of(dir.path()), before);
}

/// Who has a carryover into 2026 after the clock was read on `date`, with the app started on
/// 31 December.
async fn carried_into_2026(date: Date, prepare: fn(&mut EasyHarvest)) -> Vec<Person> {
    let dir = old_folder();
    let (url, _) = stub(|_, _| no_entries());
    let mut app = started_on(dir.path(), d(2025, 12, 31));
    app.client = Some(client(&url));
    prepare(&mut app);
    app.clock = Clock::Fixed(noon(date));
    let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
    finish(&mut app, task).await;
    let mut people = vec![Person::Own, SAM];
    people.retain(|&who| {
        let person = app.person_pensum(who);
        person.is_some_and(|person| person.carryover.contains_key(&2026))
    });
    people
}

/// The app can stay in the tray for weeks, and the computer asleep over the holidays.
#[tokio::test]
async fn a_new_year_calculates_the_year_that_ended() {
    let nothing: fn(&mut EasyHarvest) = |_| {};
    let only_tray: fn(&mut EasyHarvest) = |app| {
        app.window.visible = false;
        app.window_id = None;
    };
    for prepare in [nothing, only_tray] {
        for date in [d(2026, 1, 1), d(2026, 1, 2)] {
            let people = carried_into_2026(date, prepare).await;
            assert_eq!(people, [Person::Own, SAM], "{date:?}");
        }
    }
}

#[tokio::test]
async fn a_new_year_starts_no_job_without_an_account_or_a_usable_history() {
    let logged_out: fn(&mut EasyHarvest) = |app| {
        let client = app.client.clone();
        send(app, Message::Settings(SettingsMsg::Disconnect));
        app.client = client;
    };
    let unusable: fn(&mut EasyHarvest) = |app| {
        std::fs::write(app.settings.data_dir.join(HISTORY), "{").unwrap();
        send(app, Message::Pensum(PensumMsg::TryAgain));
        assert!(!app.has_usable_history());
    };
    for prepare in [logged_out, unusable] {
        let people = carried_into_2026(d(2026, 1, 2), prepare).await;
        assert!(people.is_empty(), "{people:?}");
    }
}

#[test]
fn a_midnight_within_the_year_starts_the_jobs_too() {
    let dir = old_folder();
    let mut app = started_on(dir.path(), d(2026, 1, 15));
    for who in [Person::Own, SAM] {
        calculate(&mut app, who, &[2026]);
    }
    let number = app.carryover_jobs.last_number;
    read_clock_on(&mut app, d(2026, 1, 16));
    assert_eq!(app.carryover_jobs.last_number, number + 2);
}

#[test]
fn an_open_form_survives_midnight() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 16), 50.0);
    send(&mut app, Message::Pensum(PensumMsg::AddOpen(Person::Own)));
    let typed = PensumMsg::PercentageChanged("75".into());
    send(&mut app, Message::Pensum(typed));
    read_clock_on(&mut app, d(2025, 1, 16));
    let form = app.pensum_form(Person::Own).unwrap();
    assert_eq!(form.percentage_input, "75");
}

// ── Whose data is written ────────────────────────────────────────────────────

#[test]
fn viewing_a_member_never_mixes_the_two_histories() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let own = app.person_pensum(Person::Own).cloned();
    let own_settings = read(dir.path(), "settings.json");
    app.impersonating = Some(9);
    app.overtime_year = 2024;
    app.settings.carryover.remove(&2025);
    let (balance, holidays) = year_result();
    let loaded = StatsMsg::Loaded(app.stats_gen, Ok((balance, holidays, Vec::new())));
    send(&mut app, Message::Stats(loaded));
    drop(set_in_force(&mut app, SAM, "60"));
    assert_eq!(app.person_pensum(Person::Own).cloned(), own);
    assert_eq!(read(dir.path(), "settings.json"), own_settings);

    let sam = app.person_pensum(SAM).cloned();
    let team = read(dir.path(), "team_settings.json");
    drop(set_in_force(&mut app, Person::Own, "90"));
    calculate(&mut app, Person::Own, &[2025]);
    assert_eq!(app.pensum_today(Person::Own), pct(90.0));
    assert_eq!(app.person_pensum(SAM).cloned(), sam);
    assert_eq!(read(dir.path(), "team_settings.json"), team);
}

#[test]
fn logging_out_keeps_the_history() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let before = read(dir.path(), HISTORY);
    send(&mut app, Message::Settings(SettingsMsg::Disconnect));
    assert_eq!(read(dir.path(), HISTORY), before);
    assert_eq!(app.pensum_today(Person::Own), pct(80.0));
}

// ── Carryover ────────────────────────────────────────────────────────────────

#[test]
fn a_computed_carryover_is_kept_in_days_and_copied_in_hours() {
    let dir = old_folder();
    let mut app = started_on(dir.path(), d(2026, 1, 15));
    for who in [Person::Own, SAM] {
        calculate(&mut app, who, &[2026]);
    }
    for (who, hours) in [(Person::Own, 4.0 * 6.56), (SAM, 4.0 * 4.1)] {
        let result = &app.person_pensum(who).unwrap().carryover[&2026];
        assert_eq!((result.vacation_days, result.overtime_hours), (4.0, 10.0));
        let old = match who {
            Person::Own => json(dir.path(), "settings.json")["carryover"].clone(),
            Person::Member(_) => {
                json(dir.path(), "team_settings.json")["members"][0]["carryover"].clone()
            }
        };
        let copied = old["2026"]["holiday_hours"].as_f64().unwrap();
        assert!((copied - hours).abs() < 1e-9, "{who:?}: {copied}");
        assert_eq!(old["2026"]["overtime_hours"], 10.0);
        assert_eq!(old["2026"]["is_user_defined"], false);
        assert_eq!(
            app.year_inputs(who, 2026).unwrap().carried.vacation_days,
            4.0
        );
    }
}

#[test]
fn zeros_taken_over_from_the_old_field_are_calculated_again() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings
            .as_object_mut()
            .unwrap()
            .remove("zero_carryovers_checked");
        settings["carryover"]["2025"] = serde_json::json!({ "holiday_hours": 0.0, "overtime_hours": 0.0, "is_user_defined": false });
    });
    let mut app = started(dir.path());
    app.recheck_zero_carryovers();
    let years = |app: &EasyHarvest| -> Vec<i32> {
        app.person_pensum(Person::Own)
            .unwrap()
            .carryover
            .keys()
            .copied()
            .collect()
    };
    assert_eq!(years(&app), [2023]);
    let old = json(dir.path(), "settings.json");
    assert_eq!(old["carryover"].get("2025"), None);
    assert_eq!(old["zero_carryovers_checked"], "2025-01-15");
    let again = app.start_carryover_job(Person::Own);
    assert_eq!(again.units(), 1);
}

#[test]
fn recalculating_and_deleting_reach_both_files() {
    let dir = old_folder();
    let mut app = started(dir.path());
    send(
        &mut app,
        Message::Settings(SettingsMsg::CarryoverDelete(2024)),
    );
    send(
        &mut app,
        Message::Settings(SettingsMsg::CarryoverDelete(2025)),
    );
    let team = read(dir.path(), "team_settings.json");
    send(&mut app, Message::Team(TeamMsg::CarryoverReset(9)));
    assert_eq!(read(dir.path(), "team_settings.json"), team, "until then");
    calculate(&mut app, SAM, &[2025]);
    let old = json(dir.path(), "settings.json");
    assert_eq!(
        old["carryover"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        ["2023"]
    );
    let history = json(dir.path(), HISTORY);
    assert_eq!(history["own"]["carryover"].get("2025"), None);
    let sam = &history["members"]["9"]["carryover"];
    assert_eq!(sam.as_object().unwrap().len(), 1);
    assert_eq!(sam["2025"]["overtime_hours"], 10.0);
    let team = json(dir.path(), "team_settings.json");
    let sam = team["members"][0]["carryover"].as_object().unwrap();
    assert_eq!(
        sam.keys().collect::<Vec<_>>(),
        ["2024", "2025"],
        "with the zero of the first year"
    );
    assert_eq!(sam["2025"]["overtime_hours"], 10.0);
}

// ── Vacation page ────────────────────────────────────────────────────────────

#[test]
fn vacation_on_both_sides_of_a_pensum_change_counts_whole_days() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 6, 1), 60.0);
    plan(&mut app, SAM, d(2025, 6, 1), 80.0);
    app.vacation.year = 2025;
    for (viewed, may, june, total) in [(None, 6.56, 4.92, 30.0), (Some(9), 4.1, 6.56, 23.0)] {
        app.impersonating = viewed;
        app.vacation.entries = vec![
            entry(1, "2025-01-10", may, 99, false),
            entry(2, "2025-05-30", may, 99, false),
            entry(3, "2025-06-02", june, 99, false),
        ];
        app.recompute_vacation_summary();
        let summary = app.vacation.summary.clone().unwrap();
        let shown = [
            summary.used_days,
            summary.booked_days,
            summary.days_remaining,
        ];
        for (shown, days) in shown.into_iter().zip([1.0, 2.0, total - 3.0]) {
            assert!((shown - days).abs() < 1e-9, "{viewed:?}: {summary:?}");
        }
    }
}

/// The entries as they are booked; what is left, in the hours of a day off taken now. The card in
/// the settings says the same of the carried days.
#[tokio::test]
async fn the_vacation_page_and_the_settings_show_the_same_hours() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
    app.vacation.year = 2025;
    app.vacation.entries = vec![
        entry(1, "2025-01-02", 6.56, 99, false),
        entry(2, "2025-01-03", 6.56, 99, false),
        entry(3, "2025-01-13", 4.92, 99, false),
        entry(4, "2025-01-20", 6.56, 99, false),
    ];
    app.recompute_vacation_summary();

    app.page = Page::Vacation;
    let page = shown(&app).await;
    let rows: Vec<&str> = page
        .iter()
        .filter_map(|text| text.strip_prefix("1 day  "))
        .collect();
    assert_eq!(rows, ["(6.56h)", "(6.56h)", "(4.92h)"]);
    for (label, hours) in [
        ("Used", "(18.04h)"),
        ("Planned", "(6.56h)"),
        // 30 days less 3 and 1.33, of 4.92 h.
        ("Remaining", "(126.28h)"),
    ] {
        let at = page.iter().position(|text| text == label).unwrap();
        assert_eq!(page[at - 1], hours, "{label}: {page:?}");
    }
    let carried = "25.00d base + 5.00d (24.60h) carried over from 2024 = 30.00 days  (147.60h)";
    let page: Vec<_> = page.iter().map(|t| t.replace('\u{a0}', " ")).collect();
    assert!(page.iter().any(|text| text == carried), "{page:?}");

    app.page = Page::Settings;
    let card = shown(&app).await;
    assert!(card.iter().any(|text| text == "5.00d (24.6h)"), "{card:?}");
}

mod computed_for;
mod delete_question;
mod extra_vacation;
mod folder;
mod form;
mod form_text;
mod gallery;
mod late_history;
mod member_extra_vacation;
mod members;
mod other_computer;
mod removed;
mod unusable;
