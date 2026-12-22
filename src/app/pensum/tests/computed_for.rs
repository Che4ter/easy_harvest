//! What the computed carryovers belong to: the first work day and the full-time week.

use super::*;

/// v1.13.0 moves the first work day of a folder this version used, and calculates again.
fn corrected_folder() -> tempfile::TempDir {
    let dir = old_folder();
    drop(started(dir.path()));
    edit(dir.path(), "settings.json", |settings| {
        settings["first_work_day"] = "2024-06-01".into();
        settings["carryover"] = serde_json::json!({
            "2024": { "holiday_hours": 0.0, "overtime_hours": 0.0, "is_user_defined": false },
            "2025": { "holiday_hours": 6.56, "overtime_hours": 40.0, "is_user_defined": false }
        });
    });
    dir
}

fn current(first_work_day: &str, weekly_hours: f64) -> serde_json::Value {
    serde_json::json!({ "first_work_day": first_work_day, "weekly_hours": weekly_hours })
}

#[test]
fn the_first_start_notes_what_the_carryovers_belong_to() {
    let dir = old_folder();
    drop(started(dir.path()));
    let history = json(dir.path(), HISTORY);
    assert_eq!(history["own"]["computed_for"], current("2023-03-01", 41.0));
    let sam = &history["members"]["9"];
    assert_eq!(sam["computed_for"], current("2024-07-01", 41.0));
    assert_eq!(sam["recalculate_from"], serde_json::Value::Null);
}

#[test]
fn a_first_work_day_corrected_by_an_older_version_is_not_undone() {
    let dir = corrected_folder();
    let corrected = json(dir.path(), "settings.json")["carryover"].clone();
    drop(started(dir.path()));
    let own = json(dir.path(), HISTORY)["own"].clone();
    assert_eq!(own["recalculate_from"], 2023);
    assert_eq!(
        own["computed_for"],
        current("2023-03-01", 41.0),
        "until calculated again"
    );
    assert_eq!(json(dir.path(), "settings.json")["carryover"], corrected);

    let before = state_of(dir.path());
    let mut app = started(dir.path());
    read_clock_on(&mut app, d(2025, 1, 16));
    assert_eq!(state_of(dir.path()), before, "and nothing more is written");
}

#[test]
fn other_weekly_hours_mark_the_user_and_the_members() {
    let dir = old_folder();
    drop(started(dir.path()));
    edit(dir.path(), "settings.json", |settings| {
        settings["total_weekly_hours"] = 42.0.into();
    });
    edit(dir.path(), "team_settings.json", |team| {
        team["members"][0]["carryover"]["2025"] = serde_json::json!({ "holiday_hours": 1.0, "overtime_hours": 9.0, "is_user_defined": false });
    });
    let team = read(dir.path(), "team_settings.json");
    drop(started(dir.path()));
    let history = json(dir.path(), HISTORY);
    assert_eq!(history["own"]["recalculate_from"], 2023);
    assert_eq!(history["members"]["9"]["recalculate_from"], 2024);
    assert_eq!(read(dir.path(), "team_settings.json"), team);
}

/// The first year that can be calculated again starts with a typed value or with nothing.
#[test]
fn the_mark_reaches_back_to_the_first_known_carryover() {
    let marked = |first_work_day: serde_json::Value, earlier: serde_json::Value| {
        let dir = old_folder();
        edit(dir.path(), "settings.json", |settings| {
            settings["first_work_day"] = first_work_day;
        });
        drop(started(dir.path()));
        edit(dir.path(), HISTORY, |history| {
            let own = &mut history["own"];
            own["carryover"].as_object_mut().unwrap().remove("2023");
            own["recalculate_from"] = earlier;
        });
        edit(dir.path(), "settings.json", |settings| {
            settings["total_weekly_hours"] = 42.0.into();
        });
        drop(started(dir.path()));
        json(dir.path(), HISTORY)["own"]["recalculate_from"].clone()
    };
    let none = serde_json::Value::Null;
    assert_eq!(marked(none.clone(), none.clone()), 2024, "typed");
    assert_eq!(marked("2023-03-01".into(), none.clone()), 2023, "nothing");
    assert_eq!(marked(none, 2022.into()), 2022, "an earlier mark stays");
}

#[test]
fn a_file_without_the_note_gets_the_current_values_and_no_mark() {
    let dir = old_folder();
    drop(started(dir.path()));
    edit(dir.path(), HISTORY, |history| {
        history["own"]
            .as_object_mut()
            .unwrap()
            .remove("computed_for");
    });
    drop(started(dir.path()));
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["computed_for"], current("2023-03-01", 41.0));
    assert_eq!(own["recalculate_from"], serde_json::Value::Null);
}

/// The old values and the current settings do not fit together, so no single year is added.
#[test]
fn while_the_mark_stands_no_single_year_is_calculated() {
    let dir = corrected_folder();
    let mut app = started_on(dir.path(), d(2026, 1, 15));
    let start = app.update_settings(SettingsMsg::CarryoverSyncStart);
    assert_eq!(start.units(), 0);
    let r#gen = app.carryover_sync_gen;
    let loaded = SettingsMsg::CarryoverSyncLoaded(r#gen, 2025, Ok(year_result()));
    assert_eq!(app.update_settings(loaded).units(), 0, "no endless loop");
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["carryover"].get("2026"), None);
}

#[test]
fn recalculating_all_settles_the_mark() {
    let dir = corrected_folder();
    let mut app = started(dir.path());
    let task = app.update_settings(SettingsMsg::CarryoverReset);
    assert_eq!(task.units(), 1);
    let r#gen = app.carryover_sync_gen;
    let loaded = SettingsMsg::CarryoverSyncLoaded(r#gen, 2024, Ok(year_result()));
    send(&mut app, Message::Settings(loaded));
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["recalculate_from"], serde_json::Value::Null);
    assert_eq!(own["computed_for"], current("2024-06-01", 41.0));
    let old = json(dir.path(), "settings.json");
    assert_eq!(old["carryover"]["2025"]["overtime_hours"], 10.0);
}

#[test]
fn a_first_work_day_changed_here_needs_no_mark() {
    let dir = old_folder();
    let mut app = started(dir.path());
    app.settings_form.first_work_day_input = "01.06.2024".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    app.team
        .first_work_day_inputs
        .insert(9, "01.08.2024".into());
    send(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    let sam =
        TeamMsg::CarryoverSyncLoaded(9, app.team.carryover_sync_gen[&9], 2024, Ok(year_result()));
    send(&mut app, Message::Team(sam));
    for app in [app, started(dir.path())] {
        for (who, day) in [(Person::Own, d(2024, 6, 1)), (SAM, d(2024, 8, 1))] {
            let person = app.person_pensum(who).unwrap();
            assert_eq!(person.recalculate_from, None, "{who:?}");
            assert_eq!(person.computed_for.unwrap().first_work_day, Some(day));
        }
    }
    let team = json(dir.path(), "team_settings.json");
    assert_eq!(
        team["members"][0]["carryover"]["2025"]["overtime_hours"],
        10.0
    );
}

/// The settings and the history of the other computer arrive one after the other.
#[test]
fn a_first_work_day_changed_by_this_version_on_another_computer_needs_no_mark() {
    let dir = old_folder();
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    there.settings_form.first_work_day_input = "01.06.2024".into();
    send(&mut there, Message::Settings(SettingsMsg::SaveProfile));
    send(
        &mut here,
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
    );
    assert_eq!(here.settings.first_work_day, Some(d(2024, 6, 1)));
    read_clock_on(&mut here, d(2025, 1, 16));
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["recalculate_from"], serde_json::Value::Null);
    assert_eq!(own["computed_for"], current("2024-06-01", 41.0));
    assert_eq!(own["carryover"], serde_json::json!({}));
}
