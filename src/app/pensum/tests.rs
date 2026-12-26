use super::super::drawn::shown;
use super::super::harvest_stub::{
    NOBODY, client, entry, overtime_arrives, show_overtime_of, shown_vacation, shown_year,
    type_adjustment,
};
use super::super::setup::tests::{open_work, open_work_fields};
use super::super::tasks::year_balance_and_holidays;
use super::super::{AdjustmentMsg, Clock, SettingsMsg, SetupMsg, TeamMsg, VacationMsg, WorkDayMsg};
use super::*;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::PensumChange;
use easy_harvest_core::stats::balance_end;
use easy_harvest_core::time::{Time, Timestamp, Zone};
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

/// Enters a change of the pensum of `who` in the form and saves it.
pub(in crate::app) fn save_change(app: &mut EasyHarvest, who: Person, percent: &str, date: &str) {
    for msg in [
        PensumMsg::AddOpen(who),
        PensumMsg::DateChanged(date.into()),
        PensumMsg::PercentageChanged(percent.into()),
        PensumMsg::Save,
    ] {
        drop(app.update(Message::Pensum(msg)));
    }
    assert!(app.pensum_form(who).is_none(), "saved");
}

/// Enters extra vacation days of `who` for `year` in the form and saves it.
pub(in crate::app) fn save_extra_days(app: &mut EasyHarvest, who: Person, year: i32, days: &str) {
    app.vacation.year = year;
    let mut messages = vec![ExtraVacationMsg::Open(who)];
    if who != Person::Own {
        messages.push(ExtraVacationMsg::YearChanged(year.to_string()));
    }
    messages.extend([
        ExtraVacationMsg::DaysChanged(days.into()),
        ExtraVacationMsg::NoteChanged("cake".into()),
        ExtraVacationMsg::Save,
    ]);
    for msg in messages {
        drop(app.update(Message::ExtraVacation(msg)));
    }
    assert!(app.extra_vacation_form(who).is_none(), "saved");
}

pub(in crate::app) const FACTS: &str = "employment.json";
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
    let mut app = loaded_on(dir, date);
    app.start_with_loaded_facts();
    app.recompute_expected_hours();
    app
}

/// The app has read the files and not yet taken over anybody.
fn loaded_on(dir: &Path, date: Date) -> EasyHarvest {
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
    app.notices = stores.notices;
    app.client = Some(client(NOBODY));
    app.harvest_user_id = Some(1);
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
    let percentage = pct(percent);
    app.change_facts(who, |known| {
        known
            .pensum
            .changes
            .insert(date, PensumChange { percentage });
    })
    .unwrap();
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
    let end = balance_end(year, app.now.date());
    let (balance, holidays) = year_balance_and_holidays(&BookedHours::of(&entries), end, &inputs);
    [
        balance.total_balance,
        holidays.days_remaining,
        holidays.total_days,
        inputs.start.vacation_days,
    ]
}

// ── First start and adoption ─────────────────────────────────────────────────

/// The expected numbers were printed by v1.13.0 itself for this folder and these entries.
#[test]
fn the_first_start_changes_no_figure_of_v1_13_0() {
    let dir = old_folder();
    for start in ["first", "second"] {
        let app = started(dir.path());
        assert_eq!(app.notices.text(), None, "{start}");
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
        assert!((app.target() - 6.56).abs() < 1e-9, "{start}");
    }
}

#[test]
fn the_first_start_takes_over_everyone_and_only_adds_the_mark_to_the_old_files() {
    let dir = old_folder();
    drop(started(dir.path()));

    let facts = json(dir.path(), FACTS);
    let own = &facts["own"];
    assert_eq!(own["first_work_day"], "2023-03-01");
    assert_eq!(own["pensum"]["initial"], 0.8);
    assert_eq!(own["figures"]["2025"]["origin"], "imported");
    assert_eq!(own["figures"]["2025"]["overtime_hours"], -3.25);
    assert_eq!(own["figures"]["2024"]["origin"], "typed");
    assert_eq!(own["figures"]["2024"]["vacation_hours"], 13.12);
    let sam = &facts["members"]["9"];
    assert_eq!(sam["pensum"]["initial"], 0.5);
    assert_eq!(sam["vacation_days_per_year"]["initial"], 20);
    assert_eq!(sam["figures"]["2025"]["vacation_days"], 3.0);

    for (name, text) in [("settings.json", SETTINGS), ("team_settings.json", TEAM)] {
        let mut expected: serde_json::Value = serde_json::from_str(text).unwrap();
        expected["employment_since"] = "2025-01-15".into();
        let after = json(dir.path(), name);
        for (field, value) in expected.as_object().unwrap() {
            assert_eq!(&after[field], value, "{name} {field}");
        }
    }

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
    assert_eq!(app.known_pensum(Person::Own), Percentage::FULL);
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.0);
}

/// Nobody can be taken over from a file that cannot be read, and what it says may count.
#[test]
fn unreadable_settings_or_team_give_no_balance_and_no_import() {
    for name in ["settings.json", "team_settings.json"] {
        for how in ["corrupt", "unreadable"] {
            for was_used in [false, true] {
                let dir = old_folder();
                if was_used {
                    drop(started(dir.path()));
                }
                let before = std::fs::read(dir.path().join(FACTS)).ok();
                let file = dir.path().join(name);
                std::fs::remove_file(&file).unwrap();
                if how == "corrupt" {
                    std::fs::write(&file, "{").unwrap();
                } else {
                    std::fs::create_dir(&file).unwrap();
                }
                let case = format!("{name} {how} {was_used}");
                let mut app = started(dir.path());
                read_clock_on(&mut app, d(2025, 1, 16));
                assert!(!app.has_usable_facts(), "{case}");
                assert!(app.year_inputs(Person::Own, 2025).is_none(), "{case}");
                assert!(app.facts_problem().unwrap().contains(name), "{case}");
                assert!(!app.can_start_new_facts(), "{case}");
                let told = app.notices.text().unwrap();
                assert!(told.contains("no balance is shown"), "{case}: {told}");
                let after = std::fs::read(dir.path().join(FACTS)).ok();
                assert_eq!(after, before, "{case}");
            }
        }
    }
}

/// Without the settings nobody knows the user, and without a team there is nobody in it.
#[test]
fn nobody_is_taken_over_from_a_file_that_is_missing() {
    let dir = old_folder();
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    let mut app = started(dir.path());
    assert!(app.has_usable_facts());
    assert_eq!(app.facts_of(Person::Own), None);
    read_clock_on(&mut app, d(2025, 1, 16));
    assert!(!dir.path().join(FACTS).exists());

    let dir = old_folder();
    std::fs::remove_file(dir.path().join("team_settings.json")).unwrap();
    let app = started(dir.path());
    assert!(app.facts_of(Person::Own).is_some());
    assert_eq!(json(dir.path(), FACTS)["members"], serde_json::json!({}));
}

/// Repaired by hand or by the sync program.
#[test]
fn a_file_that_can_be_read_again_brings_the_balance_back() {
    for name in ["settings.json", "team_settings.json"] {
        let dir = old_folder();
        drop(started(dir.path()));
        let whole = read(dir.path(), name);
        std::fs::write(dir.path().join(name), "{").unwrap();
        let mut app = started(dir.path());
        assert!(!app.has_usable_facts(), "{name}");
        std::fs::write(dir.path().join(name), whole).unwrap();
        send(&mut app, Message::Pensum(PensumMsg::TryAgain));
        if name == "settings.json" {
            read_clock_on(&mut app, d(2025, 1, 16));
        }
        assert!(app.has_usable_facts(), "{name}: {:?}", app.notices.text());
        assert!(app.year_inputs(Person::Own, 2025).is_some(), "{name}");
        assert_eq!(app.settings.total_weekly_hours, 41.0);
        assert!(app.facts_of(SAM).is_some(), "{name}");
    }
}

/// A profile saved in the place of the settings that are lost finds what is known of the user.
#[test]
fn a_profile_saved_over_damaged_settings_keeps_the_facts() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
    let before = app.facts_of(Person::Own).cloned();
    std::fs::write(dir.path().join("settings.json"), "{").unwrap();
    let mut app = started(dir.path());
    assert_eq!(app.settings_form.first_work_day_input, "01.03.2023");
    app.settings_form.weekly_hours_input = "41".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(app.settings_form.profile_error, None);
    assert_eq!(app.facts_of(Person::Own).cloned(), before);
    let settings = json(dir.path(), "settings.json");
    assert_eq!(settings["total_weekly_hours"], 41.0);
    assert_eq!(settings["work_percentage"], 0.6);
    assert_eq!(settings["employment_since"], "2025-01-15");
    let again = started(dir.path());
    assert_eq!(again.notices.text(), None);
    assert_eq!(again.facts_of(Person::Own).cloned(), before);
}

#[test]
fn facts_beside_missing_settings_are_used_and_not_changed() {
    let dir = old_folder();
    let mut app = started(dir.path());
    // In force by the time the app starts without its settings.
    plan(&mut app, Person::Own, d(2025, 1, 20), 60.0);
    let history = read(dir.path(), FACTS);
    std::fs::remove_file(dir.path().join("settings.json")).unwrap();
    let app = started_on(dir.path(), d(2025, 1, 21));
    assert_eq!(app.known_pensum(Person::Own), pct(60.0));
    assert_eq!(read(dir.path(), FACTS), history);
    assert!(!dir.path().join("settings.json").exists());
}

// ── Older versions beside this one ───────────────────────────────────────────

/// Every save of the facts takes over what another computer wrote.
#[test]
fn a_change_made_on_another_computer_comes_with_the_next_look() {
    let dir = old_folder();
    let [mut here, mut team_page, mut there] = [(); 3].map(|()| started(dir.path()));
    drop(set_in_force(&mut there, Person::Own, "60"));
    drop(set_in_force(&mut there, SAM, "70"));

    send(&mut team_page, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    assert_eq!(team_page.known_pensum(SAM), pct(70.0));

    send(&mut here, Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(here.settings_form.profile_error, None);
    assert_eq!(here.known_pensum(Person::Own), pct(60.0));
}

#[test]
fn a_changed_row_is_there_at_the_next_start_and_not_in_the_old_fields() {
    let dir = old_folder();
    let mut app = started(dir.path());
    drop(set_in_force(&mut app, Person::Own, "60"));
    drop(set_in_force(&mut app, SAM, "70"));

    let told = app.notices.text().unwrap();
    let lines: Vec<_> = told.lines().collect();
    let begins = [
        "Your change in 2023 is not in the carryover into 2025",
        "Your change for Sam in 2024 is not in the carryover into 2025",
    ];
    assert_eq!(lines.len(), 2, "{told}");
    for (line, begin) in lines.iter().zip(begins) {
        assert!(line.starts_with(begin), "{told}");
    }
    for app in [app, started(dir.path())] {
        assert_eq!(app.known_pensum(Person::Own), pct(60.0));
        assert_eq!(app.known_pensum(SAM), pct(70.0));
    }
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.8);
    let team = json(dir.path(), "team_settings.json");
    assert_eq!(team["members"][0]["work_percentage"], 0.5);
}

#[test]
fn the_values_after_a_log_in_create_the_own_facts() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started(dir.path());
    open_work_fields(&mut app);
    for msg in [SetupMsg::PensumChanged("80".into()), SetupMsg::FitsMe] {
        send(&mut app, Message::Setup(msg));
    }
    assert_eq!(app.setup.error, None);
    let facts = json(dir.path(), FACTS);
    assert_eq!(facts["own"]["pensum"]["initial"], 0.8);
    let settings = json(dir.path(), "settings.json");
    assert_eq!(settings["employment_since"], "2025-01-15");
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
        assert_eq!(app.known_pensum(Person::Own), pct(80.0));

        read_clock_on(&mut app, d(2025, 1, 16));
        assert_eq!(app.known_pensum(Person::Own), pct(50.0));
        assert_eq!(app.known_pensum(SAM), pct(100.0));
        app.current_date = app.now.date();
        app.recompute_expected_hours();
        assert!((app.target() - 4.1).abs() < 1e-9);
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
    assert!((app.target() - 4.1).abs() < 1e-9);
}

#[test]
fn days_asleep_over_two_changes_end_with_the_last_one() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 17), 50.0);
    plan(&mut app, Person::Own, d(2025, 1, 20), 90.0);
    read_clock_on(&mut app, d(2025, 1, 23));
    assert_eq!(app.known_pensum(Person::Own), pct(90.0));
}

#[test]
fn a_midnight_without_a_change_writes_no_file() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 6, 1), 50.0);
    let before = state_of(dir.path());
    for day in 16..=20 {
        read_clock_on(&mut app, d(2025, 1, day));
    }
    assert_eq!(state_of(dir.path()), before);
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
    let own = app.facts_of(Person::Own).cloned();
    let own_settings = read(dir.path(), "settings.json");
    app.impersonating = Some(9);
    show_overtime_of(&mut app, 2024);
    overtime_arrives(&mut app, &[entry(1, "2024-08-05", 8.0, 1, false)]);
    drop(set_in_force(&mut app, SAM, "60"));
    assert_eq!(app.facts_of(Person::Own).cloned(), own);
    assert_eq!(read(dir.path(), "settings.json"), own_settings);

    let sam = app.facts_of(SAM).cloned();
    let team = read(dir.path(), "team_settings.json");
    drop(set_in_force(&mut app, Person::Own, "90"));
    assert_eq!(app.known_pensum(Person::Own), pct(90.0));
    assert_eq!(app.facts_of(SAM).cloned(), sam);
    assert_eq!(read(dir.path(), "team_settings.json"), team);
}

#[test]
fn logging_out_keeps_the_facts() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let before = read(dir.path(), FACTS);
    send(&mut app, Message::Settings(SettingsMsg::Disconnect));
    assert_eq!(read(dir.path(), FACTS), before);
    assert_eq!(app.known_pensum(Person::Own), pct(80.0));
}

// ── Carryover ────────────────────────────────────────────────────────────────

/// The other years are calculated, and the old fields keep what they had.
#[test]
fn recalculating_and_deleting_leave_no_figure_in_the_file() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let old = ["settings.json", "team_settings.json"].map(|name| read(dir.path(), name));
    for year in [2024, 2025] {
        let delete = SettingsMsg::CarryoverDelete(year);
        send(&mut app, Message::Settings(delete));
    }
    send(&mut app, Message::Team(TeamMsg::CarryoverReset(9)));
    let facts = json(dir.path(), FACTS);
    for person in [&facts["own"], &facts["members"]["9"]] {
        assert_eq!(person["figures"], serde_json::json!({}));
    }
    let after = ["settings.json", "team_settings.json"].map(|name| read(dir.path(), name));
    assert_eq!(after, old);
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
        let summary = shown_vacation(&app).unwrap();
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
    assert!(card.iter().any(|text| text == "5.00d (24.60h)"), "{card:?}");
}

mod added;
mod arrives;
mod delete_question;
mod extra_vacation;
mod folder;
mod form;
mod form_text;
mod gallery;
mod import;
mod late_facts;
mod member_extra_vacation;
mod members;
mod other_computer;
mod removed;
mod two_files;
mod unusable;
