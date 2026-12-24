//! A carryover typed in days: the days stay, whatever the pensum and an older version do.

use super::any_order::edit_file;
use super::two_computers::{assert_carried_into_all, carried, give, harvest, two_computers};
use super::*;
use crate::app::carryover_form::BroughtAlong;

/// What Chell brings along from the enrichment center.
const CHELL: BroughtAlong = BroughtAlong {
    year: 2026,
    vacation_days: 3.0,
    overtime_hours: 12.5,
};

fn file(dir: &Path, name: &str) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
}

/// Chell on 23 December 2026: 60 % of 42 hours since 1 January, 25 days a year.
fn chell(dir: &Path) -> EasyHarvest {
    let mut app = app(dir, NOBODY, 2026);
    let (noon, zone) = (Time::new(12, 0, 0).unwrap(), Zone::utc());
    let at = zone.instant(d(2026, 12, 23), noon, None).unwrap();
    app.clock = Clock::Fixed(at);
    app.now = zone.local(at);
    app.settings.total_weekly_hours = 42.0;
    change(&mut app, Person::Own, |own| own.pensum.initial = pct(60.0));
    app.save_settings().unwrap();
    app
}

fn with_three_days(dir: &Path) -> EasyHarvest {
    let mut app = chell(dir);
    drop(app.save_typed_carryover(&CHELL).unwrap());
    app
}

fn entitlement(app: &EasyHarvest) -> f64 {
    app.vacation_entitlement(Person::Own, 2026).unwrap()
}

#[track_caller]
fn assert_entitlement(app: &EasyHarvest, days: f64) {
    let found = entitlement(app);
    assert!((found - days).abs() < 1e-9, "{found} instead of {days}");
}

/// v1.13.0 types `hours` of vacation for `year`: it knows only the old field.
fn type_in_v1_13_0(dir: &Path, year: &str, hours: f64) {
    edit_file(dir, "settings.json", |settings| {
        settings["carryover"][year]["holiday_hours"] = hours.into();
        settings["carryover"][year]["is_user_defined"] = true.into();
    });
}

fn look(app: &mut EasyHarvest) {
    drop(app.follow_other_computers_on_page());
}

#[test]
fn typed_days_are_kept_beside_the_hours_older_versions_read() {
    let dir = tempfile::tempdir().unwrap();
    let app = with_three_days(dir.path());
    let entry = &file(dir.path(), "settings.json")["carryover"]["2026"];
    let hours = entry["holiday_hours"].as_f64().unwrap();
    assert!((hours - 15.12).abs() < 1e-9, "{hours}");
    assert_eq!(entry["overtime_hours"], 12.5);
    assert_eq!(entry["is_user_defined"], true);
    assert_eq!(entry.as_object().unwrap().len(), 3, "no new field");
    let history = file(dir.path(), "pensum_history.json");
    assert_eq!(
        history["own"]["typed_vacation"],
        serde_json::json!({"2026": {"vacation_days": 3.0, "holiday_hours": hours, "overtime_hours": 12.5}})
    );
    assert_entitlement(&app, 28.0);
}

#[test]
fn an_older_version_keeps_the_days_until_it_types_other_hours() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    // It writes the same numbers, perhaps with fewer digits.
    type_in_v1_13_0(dir.path(), "2026", 15.12);
    look(&mut app);
    assert_entitlement(&app, 28.0);
    type_in_v1_13_0(dir.path(), "2026", 25.2);
    look(&mut app);
    assert_entitlement(&app, 30.0);
}

#[test]
fn typed_days_stay_when_the_pensum_the_week_and_all_years_are_corrected() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    drop(set_in_force(&mut app, Person::Own, "100"));
    assert_eq!(app.pensum_today(Person::Own), pct(100.0));
    assert_entitlement(&app, 28.0);
    let listed = app.pensum_follow_up(Person::Own).unwrap().by_hand;
    let line = "Carryover 2025 \u{2192} 2026: 3.00d (25.2h) vacation, +12.5h overtime";
    assert_eq!(listed, [line]);
    app.fill_profile_form();
    app.settings_form.weekly_hours_input = "41".into();
    drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    assert_eq!(app.settings.total_weekly_hours, 41.0);
    assert_entitlement(&app, 28.0);
    drop(app.on_carryover_reset(Person::Own));
    assert_carried(&app, Person::Own, 2026, 3.0, 12.5);
    assert_entitlement(&app, 28.0);
    // The days are worth more hours now.
    let entry = app.settings.carryover[&2026].clone();
    let text = app.carried_vacation_text(Person::Own, 2026, &entry);
    assert_eq!(text, "3.00d (24.6h)");
}

#[test]
fn deleting_removes_the_days_and_the_hours() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    drop(app.on_carryover_delete(Person::Own, 2026));
    let own = &file(dir.path(), "pensum_history.json")["own"];
    assert_eq!(own.get("typed_vacation"), None);
    // The zero of the first work year is a copy of the calculated one.
    let entry = &file(dir.path(), "settings.json")["carryover"]["2026"];
    assert_eq!(entry["is_user_defined"], false);
    assert_eq!(entry["holiday_hours"], 0.0);
    assert_entitlement(&app, 25.0);
}

/// A folder in place of the file: nothing can be saved there.
fn block(dir: &Path, name: &str) -> Vec<u8> {
    let before = std::fs::read(dir.join(name)).unwrap();
    std::fs::remove_file(dir.join(name)).unwrap();
    std::fs::create_dir(dir.join(name)).unwrap();
    before
}

#[test]
fn a_history_that_cannot_be_saved_leaves_the_settings_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    let settings = std::fs::read(dir.path().join("settings.json")).unwrap();
    block(dir.path(), "pensum_history.json");
    app.save_typed_carryover(&CHELL).unwrap_err();
    assert_eq!(
        std::fs::read(dir.path().join("settings.json")).unwrap(),
        settings
    );
    assert_entitlement(&app, 25.0);
}

/// 3 days are typed at 60 % already, the pensum was corrected to 100 %, and now 4 days are typed.
#[test]
fn settings_that_cannot_be_saved_leave_every_figure_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    drop(set_in_force(&mut app, Person::Own, "100"));
    let settings = block(dir.path(), "settings.json");
    let four = BroughtAlong {
        vacation_days: 4.0,
        overtime_hours: 0.0,
        ..CHELL
    };
    app.save_typed_carryover(&four).unwrap_err();
    assert_carried(&app, Person::Own, 2026, 3.0, 12.5);
    // The next start reads the same.
    std::fs::remove_dir(dir.path().join("settings.json")).unwrap();
    std::fs::write(dir.path().join("settings.json"), settings).unwrap();
    let own = easy_harvest_store::pensum_history::load(dir.path()).0;
    let own = own.own.clone().unwrap();
    let hours = app.work_hours(Person::Own);
    let days = own.vacation_days_into(2026, &app.settings.carryover[&2026], &hours);
    assert_eq!(days, 3.0);
}

/// The app closes before the settings can be saved, and the entry is still there at the next start.
#[test]
fn an_entry_that_could_not_be_deleted_keeps_its_days() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    drop(set_in_force(&mut app, Person::Own, "100"));
    let entry = app.settings.carryover[&2026].clone();
    block(dir.path(), "settings.json");
    drop(app.on_carryover_delete(Person::Own, 2026));
    let banner = app.error_banner.as_deref().unwrap();
    assert!(banner.contains("Failed to save settings"), "{banner}");
    let own = easy_harvest_store::pensum_history::load(dir.path()).0;
    let own = own.own.clone().unwrap();
    let hours = app.work_hours(Person::Own);
    assert_eq!(own.vacation_days_into(2026, &entry, &hours), 3.0);
}

#[test]
fn days_owed_are_taken_off_the_entitlement() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    app.vacation.year = 2026;
    let owed = BroughtAlong {
        vacation_days: -2.0,
        ..CHELL
    };
    drop(app.save_typed_carryover(&owed).unwrap());
    drop(set_in_force(&mut app, Person::Own, "100"));
    app.recompute_vacation_summary();
    assert_entitlement(&app, 23.0);
    let summary = app.vacation.summary.as_ref().unwrap();
    assert_eq!((summary.total_days, summary.carryover_days), (23.0, -2.0));
}

#[test]
fn extra_days_come_on_top_of_the_typed_ones() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    app.vacation.year = 2026;
    give(&mut app, Person::Own, 2026, 5.0);
    drop(set_in_force(&mut app, Person::Own, "100"));
    app.recompute_vacation_summary();
    assert_entitlement(&app, 33.0);
    let summary = app.vacation.summary.as_ref().unwrap();
    let parts = (
        summary.total_days,
        summary.extra_days,
        summary.carryover_days,
    );
    assert_eq!(parts, (33.0, 5.0, 3.0));
}

/// Types `days` for `year` and nine hours in the form, the second press on "Save" included.
pub(super) fn save_in_form(app: &mut EasyHarvest, year: i32, days: f64) -> Task<Message> {
    let form = &mut app.settings_form;
    form.carryover_year_input = year.to_string();
    form.carryover_holiday_input = days.to_string();
    form.carryover_overtime_input = "9".into();
    form.carryover_overwrite_confirm = Some(year);
    let task = app.update(Message::Settings(SettingsMsg::CarryoverSave));
    assert_eq!(app.settings_form.carryover_error, None);
    task
}

// ── The years after it ───────────────────────────────────────────────────────

fn typed(year: i32, vacation_days: f64) -> BroughtAlong {
    BroughtAlong {
        year,
        vacation_days,
        overtime_hours: 9.0,
    }
}

/// The jobs of the user so far.
fn jobs(app: &EasyHarvest) -> u64 {
    app.carryover_jobs.last_number
}

async fn look_and_finish(app: &mut EasyHarvest) {
    let look = app.follow_other_computers_on_page();
    finish(app, look).await;
}

/// Everyone takes all 25 days a year, so what is typed for 2023 is what every later year starts
/// with.
fn after(days: f64) -> [(f64, f64); 4] {
    [(0.0, 1.0), (days, 9.0), (days, 10.0), (days, 11.0)]
}

#[tokio::test]
async fn the_years_after_typed_days_are_calculated_once_on_each_change() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
    for days in [3.0, 4.5] {
        let before = jobs(&here);
        let job = here.save_typed_carryover(&typed(2023, days)).unwrap();
        finish(&mut here, job).await;
        assert_carried_into_all(&here, Person::Own, after(days));
        assert_eq!(jobs(&here), before + 1);
        let before = [jobs(&here), jobs(&there)];
        for _ in 0..2 {
            look_and_finish(&mut there).await;
            look_and_finish(&mut here).await;
        }
        assert_carried_into_all(&there, Person::Own, after(days));
        assert_eq!([jobs(&here), jobs(&there)], before, "nothing is left");
    }
}

/// The results of the other computer are here before the entry they were calculated with.
#[tokio::test]
async fn results_after_typed_days_stay_while_the_settings_are_still_syncing() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
    let job = there.save_typed_carryover(&typed(2023, 3.0)).unwrap();
    finish(&mut there, job).await;
    let path = dir.path().join("settings.json");
    let synced = std::fs::read(&path).unwrap();
    let number = here.carryover_jobs.last_number;
    for bytes in [&synced[..synced.len() / 2], &*synced] {
        std::fs::write(&path, bytes).unwrap();
        let look = here.follow_other_computers_on_page();
        finish(&mut here, look).await;
        assert_eq!(here.carryover_jobs.last_number, number);
        let results = |app| stored(app, Person::Own).carryover;
        assert_eq!(results(&here), results(&there));
    }
}

/// The other computer has the new days and closes before it calculates the years after them.
#[tokio::test]
async fn other_days_that_were_not_calculated_there_are_found_once() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = two_computers(dir.path(), &harvest()).await;
    let job = here.save_typed_carryover(&typed(2023, 3.0)).unwrap();
    finish(&mut here, job).await;
    // The same hours, typed as other days at another pensum.
    let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
    let own = there.own.as_mut().unwrap();
    own.typed_vacation.get_mut(&2023).unwrap().vacation_days = 6.0;
    there.save(dir.path()).unwrap();
    let before = jobs(&here);
    for _ in 0..3 {
        look_and_finish(&mut here).await;
    }
    assert_carried_into_all(&here, Person::Own, after(6.0));
    assert_eq!(jobs(&here), before + 1);
}

/// v1.13.0 keeps the file of the settings, and never the days or what the years were calculated
/// with.
#[tokio::test]
async fn hours_typed_in_an_older_version_are_followed_once_and_no_loop_comes_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut apps = two_computers(dir.path(), &harvest()).await;
    let job = apps[0].save_typed_carryover(&typed(2023, 3.0)).unwrap();
    finish(&mut apps[0], job).await;
    look_and_finish(&mut apps[1]).await;
    // 16.4 h are 2 days, and 24.6 h the 3 days typed before.
    for (hours, days) in [(16.4, 2.0), (24.6, 3.0)] {
        type_in_v1_13_0(dir.path(), "2023", hours);
        let before = jobs(&apps[0]) + jobs(&apps[1]);
        for _ in 0..3 {
            for app in &mut apps {
                look_and_finish(app).await;
            }
            // It saves its settings again without another number.
            type_in_v1_13_0(dir.path(), "2023", hours);
        }
        for app in &apps {
            assert_carried_into_all(app, Person::Own, after(days));
        }
        assert_eq!(jobs(&apps[0]) + jobs(&apps[1]), before + 1, "{hours} h");
    }
}

#[tokio::test]
async fn a_corrected_pensum_changes_the_hours_and_not_the_days_of_the_years_after() {
    let dir = tempfile::tempdir().unwrap();
    // All 25 days are taken, each with the hours of 60 %.
    let part_time = Pensum::constant(pct(60.0));
    let (url, _) = stub({
        let part_time = part_time.clone();
        move |request, _| entry_list(&worked(&part_time, asked(request).1, 1.0, 25))
    });
    let mut app = app(dir.path(), &url, 2021);
    calculate(&mut app, Person::Own).await;
    let job = app.save_typed_carryover(&typed(2023, 3.0)).unwrap();
    finish(&mut app, job).await;
    let job = set_in_force(&mut app, Person::Own, "60");
    finish(&mut app, job).await;
    assert_eq!(stored(&app, Person::Own).pensum, part_time);
    assert_carried_into_all(&app, Person::Own, after(3.0));
    let job = app.on_carryover_reset(Person::Own);
    finish(&mut app, job).await;
    assert_carried_into_all(&app, Person::Own, after(3.0));
}

/// The screen still shows the 3 days of before, and the user enters them once more.
#[tokio::test]
async fn the_same_days_typed_again_replace_what_came_in_between() {
    let other_days = |_: &Path, there: &mut EasyHarvest| {
        assert!(there.take_over_settings());
        there.follow_other_computers();
        drop(there.save_typed_carryover(&typed(2023, 6.0)).unwrap());
    };
    let other_hours = |dir: &Path, _: &mut EasyHarvest| type_in_v1_13_0(dir, "2023", 16.4);
    let deleted = |_: &Path, there: &mut EasyHarvest| {
        assert!(there.take_over_settings());
        there.follow_other_computers();
        drop(there.on_carryover_delete(Person::Own, 2023));
    };
    let changes: [fn(&Path, &mut EasyHarvest); 3] = [other_days, other_hours, deleted];
    for (n, change) in changes.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
        let job = save_in_form(&mut here, 2023, 3.0);
        finish(&mut here, job).await;
        change(dir.path(), &mut there);
        // Its job has no answer yet.
        there.carryover_jobs.stop_all();
        let job = save_in_form(&mut here, 2023, 3.0);
        finish(&mut here, job).await;
        look_and_finish(&mut there).await;
        for app in [&here, &there] {
            assert_carried_into_all(app, Person::Own, after(3.0));
        }
        let history = file(dir.path(), "pensum_history.json");
        let days = &history["own"]["typed_vacation"]["2023"]["vacation_days"];
        assert_eq!(days, 3.0, "{n}");
    }
}

/// This computer still shows 2023 as calculated when the user deletes it.
#[tokio::test]
async fn deleting_a_calculated_year_keeps_the_days_just_typed_on_the_other_computer() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
    drop(there.save_typed_carryover(&typed(2023, 3.0)).unwrap());
    there.carryover_jobs.stop_all();
    assert!(!here.settings.carryover[&2023].is_user_defined);
    let job = here.on_carryover_delete(Person::Own, 2023);
    finish(&mut here, job).await;
    assert_carried_into_all(&here, Person::Own, after(3.0));
    drop(set_in_force(&mut here, Person::Own, "60"));
    look(&mut there);
    for app in [&here, &there] {
        assert_carried(app, Person::Own, 2023, 3.0, 9.0);
    }
}

/// Vacation days and overtime as typed, and what they carry into 2022 to 2025 when that changes.
type Edit = (&'static str, &'static str, Option<[(f64, f64); 4]>);

/// v1.13.0 typed 2023 and calculated the years after it with bookings that are gone.
#[tokio::test]
async fn only_another_figure_replaces_the_years_taken_over_after_it() {
    let edits: [Edit; 3] = [
        ("3", "9", None),
        (
            "3",
            "8",
            Some([(0.0, 1.0), (3.0, 8.0), (3.0, 9.0), (3.0, 10.0)]),
        ),
        ("-2", "9", Some(after(-2.0))),
    ];
    for (days, hours, expected) in edits {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &harvest(), 2021);
        let into = |days: f64, overtime_hours, is_user_defined| YearCarryover {
            holiday_hours: days * 8.2,
            overtime_hours,
            is_user_defined,
            ..Default::default()
        };
        app.settings.carryover = BTreeMap::from([
            (2022, into(0.0, 1.0, false)),
            (2023, into(3.0, 9.0, true)),
            (2024, into(7.0, 70.0, false)),
            (2025, into(8.0, 80.0, false)),
        ]);
        app.change_history(|_| {}).unwrap();
        app.save_settings().unwrap();
        let before = carried(&app, Person::Own);
        assert!(stored(&app, Person::Own).carryover[&2025].adopted);

        drop(app.on_carryover_edit(2023));
        app.settings_form.carryover_holiday_input = days.into();
        app.settings_form.carryover_overtime_input = hours.into();
        let job = app.update(Message::Settings(SettingsMsg::CarryoverSave));
        finish(&mut app, job).await;
        assert_eq!(app.settings_form.carryover_error, None);
        if let Some(expected) = expected {
            assert_carried_into_all(&app, Person::Own, expected);
        } else {
            assert_eq!(carried(&app, Person::Own), before);
        }
        let typed = &stored(&app, Person::Own).typed_vacation[&2023];
        assert_eq!(typed.vacation_days.to_string(), days, "kept in days now");
    }
}
