//! A carryover typed in days: the days stay, whatever the pensum and an older version do.

use super::extra_vacation::give;
use super::two_computers::two_computers;
use super::typed::{delete, type_in_form};
use super::*;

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

/// What Chell brings along from the enrichment center: 3 days and 12.5 hours.
fn with_three_days(dir: &Path) -> EasyHarvest {
    let mut app = chell(dir);
    type_in_form(&mut app, 2026, "3", "12.5");
    app
}

#[track_caller]
fn assert_entitlement(app: &EasyHarvest, days: f64) {
    let found = app.vacation_entitlement(Person::Own, 2026).unwrap();
    assert!((found - days).abs() < 1e-9, "{found} instead of {days}");
}

/// v1.13.0 types `hours` of vacation for `year`: it knows only the old field.
fn type_in_v1_13_0(dir: &Path, year: &str, hours: f64) {
    edit_file(dir, "settings.json", |settings| {
        settings["carryover"][year]["holiday_hours"] = hours.into();
        settings["carryover"][year]["is_user_defined"] = true.into();
    });
}

fn look_at_files(app: &mut EasyHarvest) {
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
    look_at_files(&mut app);
    assert_entitlement(&app, 28.0);
    type_in_v1_13_0(dir.path(), "2026", 25.2);
    look_at_files(&mut app);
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
    let line = "Carryover 2025 \u{2192} 2026: 3.00d (25.20h) vacation, +12.50h overtime";
    assert_eq!(listed, [line]);
    app.fill_profile_form();
    app.settings_form.weekly_hours_input = "41".into();
    drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    assert_eq!(app.settings.total_weekly_hours, 41.0);
    assert_entitlement(&app, 28.0);
    app.on_carryover_reset(Person::Own);
    assert_carried(&app, Person::Own, 2026, 3.0, 12.5);
    assert_entitlement(&app, 28.0);
    // The days are worth more hours now.
    assert_eq!(app.vacation_text(Person::Own, 3.0), "3.00d (24.60h)");
}

#[test]
fn deleting_removes_the_days_and_the_hours() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    delete(&mut app, Person::Own, 2026);
    let own = &file(dir.path(), "pensum_history.json")["own"];
    assert_eq!(own.get("typed_vacation"), None);
    let carryover = &file(dir.path(), "settings.json")["carryover"];
    assert_eq!(carryover.get("2026"), None);
    assert_entitlement(&app, 25.0);
}

/// A folder in place of the file: nothing can be saved there.
fn block(dir: &Path, name: &str) -> Vec<u8> {
    let before = std::fs::read(dir.join(name)).unwrap();
    std::fs::remove_file(dir.join(name)).unwrap();
    std::fs::create_dir(dir.join(name)).unwrap();
    before
}

/// Types 4 days in the form, which cannot be saved.
fn fail_to_type(app: &mut EasyHarvest) {
    let form = &mut app.settings_form;
    form.carryover_year_input = "2026".into();
    form.carryover_holiday_input = "4".into();
    form.carryover_overtime_input = "0".into();
    form.carryover_overwrite_confirm = Some(2026);
    drop(app.update(Message::Settings(SettingsMsg::CarryoverSave)));
    let error = app.settings_form.carryover_error.as_ref().unwrap();
    assert!(error.starts_with("Save failed: "), "{error}");
    assert_eq!(app.settings_form.carryover_holiday_input, "4");
}

#[test]
fn a_history_that_cannot_be_saved_leaves_the_settings_alone() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    let settings = std::fs::read(dir.path().join("settings.json")).unwrap();
    block(dir.path(), "pensum_history.json");
    fail_to_type(&mut app);
    assert_eq!(
        std::fs::read(dir.path().join("settings.json")).unwrap(),
        settings
    );
}

/// 3 days are typed at 60 % already, the pensum was corrected to 100 %, and now 4 days are typed.
#[test]
fn settings_that_cannot_be_saved_leave_every_figure_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    drop(set_in_force(&mut app, Person::Own, "100"));
    let settings = block(dir.path(), "settings.json");
    fail_to_type(&mut app);
    assert_carried(&app, Person::Own, 2026, 3.0, 12.5);
    // The next start reads the same.
    std::fs::remove_dir(dir.path().join("settings.json")).unwrap();
    std::fs::write(dir.path().join("settings.json"), settings).unwrap();
    app.reload_history();
    assert_carried(&app, Person::Own, 2026, 3.0, 12.5);
}

/// The app closes before the settings can be saved, and the entry is still there at the next start.
#[test]
fn an_entry_that_could_not_be_deleted_keeps_its_days() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    drop(set_in_force(&mut app, Person::Own, "100"));
    block(dir.path(), "settings.json");
    delete(&mut app, Person::Own, 2026);
    let banner = app.notices.text().unwrap();
    assert!(banner.contains("Failed to save settings"), "{banner}");
    assert_carried(&app, Person::Own, 2026, 3.0, 12.5);
    app.reload_history();
    assert_carried(&app, Person::Own, 2026, 3.0, 12.5);
}

/// The entitlement with its extra and its carried days, as the vacation page has them.
fn parts(app: &EasyHarvest) -> (f64, f64, f64) {
    let inputs = app.year_inputs(Person::Own, 2026).unwrap();
    (
        inputs.entitlement,
        inputs.extra_days,
        inputs.start.vacation_days,
    )
}

#[test]
fn days_owed_are_taken_off_the_entitlement() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    type_in_form(&mut app, 2026, "-2", "12.5");
    drop(set_in_force(&mut app, Person::Own, "100"));
    assert_eq!(parts(&app), (23.0, 0.0, -2.0));
}

#[test]
fn extra_days_come_on_top_of_the_typed_ones() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_three_days(dir.path());
    give(&mut app, Person::Own, 2026, 5.0);
    drop(set_in_force(&mut app, Person::Own, "100"));
    assert_eq!(parts(&app), (33.0, 5.0, 3.0));
}

// ── The years after it ───────────────────────────────────────────────────────

/// Everyone takes all 25 days a year, so what is typed for 2023 is what every later year starts
/// with.
fn after(days: f64) -> [(f64, f64); 4] {
    [(0.0, 1.0), (days, 9.0), (days, 10.0), (days, 11.0)]
}

/// v1.13.0 keeps the file of the settings, and never the days.
#[tokio::test]
async fn the_years_after_typed_days_follow_on_both_computers() {
    let dir = tempfile::tempdir().unwrap();
    let mut apps = two_computers(dir.path(), &one_hour_more(25).0).await;
    for days in ["3", "4.5"] {
        type_in_form(&mut apps[0], 2023, days, "9");
        look(&mut apps[1]).await;
        for app in &apps {
            assert_carried_into_all(app, Person::Own, after(days.parse().unwrap()));
        }
    }
    // The same hours, typed as other days at another pensum.
    let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
    let own = there.own.as_mut().unwrap();
    own.typed_vacation.get_mut(&2023).unwrap().vacation_days = 6.0;
    there.save(dir.path()).unwrap();
    look(&mut apps[0]).await;
    assert_carried_into_all(&apps[0], Person::Own, after(6.0));
    // 16.4 h are 2 days.
    type_in_v1_13_0(dir.path(), "2023", 16.4);
    for app in &mut apps {
        look(app).await;
        assert_carried_into_all(app, Person::Own, after(2.0));
    }
}

#[tokio::test]
async fn a_corrected_pensum_changes_the_hours_and_not_the_days_of_the_years_after() {
    let dir = tempfile::tempdir().unwrap();
    // All 25 days are taken, each with the hours of 60 %.
    let part_time = Pensum::constant(pct(60.0));
    let (url, _) = stub({
        let part_time = part_time.clone();
        move |request, _| by_year(request, |year| worked(&part_time, year, 1.0, 25))
    });
    let mut app = app(dir.path(), &url, 2021);
    load_years(&mut app).await;
    type_in_form(&mut app, 2023, "3", "9");
    drop(set_in_force(&mut app, Person::Own, "60"));
    assert_eq!(app.work_hours(Person::Own).pensum, part_time);
    assert_carried_into_all(&app, Person::Own, after(3.0));
    app.on_carryover_reset(Person::Own);
    assert_carried_into_all(&app, Person::Own, after(3.0));
}

/// An older version has typed other hours meanwhile, which only this computer has seen. What is
/// changed here is something else, and the days typed there after that count.
#[tokio::test]
async fn days_typed_over_the_hours_of_an_older_version_stay() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &one_hour_more(25).0).await;
    type_in_form(&mut here, 2022, "1", "9");
    type_in_v1_13_0(dir.path(), "2022", 20.0);
    for app in [&mut here, &mut there] {
        look_at_files(app);
    }
    type_in_form(&mut there, 2022, "1", "9");
    give(&mut here, Person::Own, 2023, 5.0);
    here.fill_profile_form();
    here.settings_form.weekly_hours_input = "40".into();
    drop(here.update(Message::Settings(SettingsMsg::SaveProfile)));
    for app in [&mut here, &mut there] {
        look_at_files(app);
        assert_eq!(into(app, Person::Own, 2022), (1.0, 9.0));
    }
}

/// Another week or another pensum entered here changes no figure, so it is no newer figure either.
#[tokio::test]
async fn another_week_here_leaves_what_was_typed_or_deleted_there() {
    for typed in [Some(["1", "7"]), None] {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &one_hour_more(25).0).await;
        type_in_form(&mut here, 2022, "4", "9");
        look_at_files(&mut there);
        match typed {
            Some([days, hours]) => type_in_form(&mut there, 2022, days, hours),
            None => delete(&mut there, Person::Own, 2022),
        }
        here.fill_profile_form();
        here.settings_form.weekly_hours_input = "40".into();
        drop(here.update(Message::Settings(SettingsMsg::SaveProfile)));
        for app in [&mut here, &mut there] {
            look(app).await;
            assert!(is_same(app.settings.total_weekly_hours, 40.0));
            let known = app.employment_of(Person::Own).unwrap();
            assert_eq!(known.figures.contains_key(&2022), typed.is_some());
            if typed.is_some() {
                assert_eq!(into(app, Person::Own, 2022), (1.0, 7.0));
            }
        }
    }
}

/// The screen still shows the 3 days of before, and the user enters them once more.
#[tokio::test]
async fn the_same_days_typed_again_replace_what_came_in_between() {
    let other_days = |_: &Path, there: &mut EasyHarvest| type_in_form(there, 2023, "6", "9");
    let other_hours = |dir: &Path, _: &mut EasyHarvest| type_in_v1_13_0(dir, "2023", 16.4);
    let deleted = |_: &Path, there: &mut EasyHarvest| delete(there, Person::Own, 2023);
    let changes: [fn(&Path, &mut EasyHarvest); 3] = [other_days, other_hours, deleted];
    for (n, change) in changes.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &one_hour_more(25).0).await;
        type_in_form(&mut here, 2023, "3", "9");
        look(&mut there).await;
        change(dir.path(), &mut there);
        type_in_form(&mut here, 2023, "3", "9");
        look(&mut there).await;
        for app in [&here, &there] {
            assert_carried_into_all(app, Person::Own, after(3.0));
        }
        let history = file(dir.path(), "pensum_history.json");
        let days = &history["own"]["typed_vacation"]["2023"]["vacation_days"];
        assert_eq!(days, 3.0, "{n}");
    }
}

/// Vacation days and overtime as typed over what v1.13.0 has as 3 days and 9 hours.
#[tokio::test]
async fn another_figure_leaves_those_taken_over_after_it() {
    for (days, hours) in [("3", "9"), ("3", "8"), ("-2", "9")] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = app(dir.path(), &one_hour_more(25).0, 2021);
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

        drop(app.on_carryover_edit(2023));
        app.settings_form.carryover_holiday_input = days.into();
        app.settings_form.carryover_overtime_input = hours.into();
        run(&mut app, Message::Settings(SettingsMsg::CarryoverSave)).await;
        assert_eq!(app.settings_form.carryover_error, None);
        let typed = (days.parse().unwrap(), hours.parse().unwrap());
        let expected = [(0.0, 1.0), typed, (7.0, 70.0), (8.0, 80.0)];
        assert_carried_into_all(&app, Person::Own, expected);
        let is_other = (days, hours) != ("3", "9");
        assert_eq!(app.notices.text().is_some(), is_other, "{days} {hours}");
        let history = file(dir.path(), "pensum_history.json");
        let kept = &history["own"]["typed_vacation"]["2023"]["vacation_days"];
        assert_eq!(kept, typed.0, "kept in days now");
    }
}
