//! What the computed carryovers belong to: the first work day and the full-time week.

use super::super::super::harvest_stub::{Log, asked, entry_json, entry_list};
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

/// What the results of a person in the file belong to, the same for each.
#[track_caller]
fn noted(person: &serde_json::Value) -> serde_json::Value {
    let results = person["carryover"].as_object().unwrap().values();
    let mut notes: Vec<_> = results
        .map(|result| result["calculated_with"]["computed_for"].clone())
        .collect();
    notes.dedup();
    assert_eq!(notes.len(), 1, "{notes:?}");
    notes.remove(0)
}

fn current(first_work_day: &str, weekly_hours: f64) -> serde_json::Value {
    serde_json::json!({ "first_work_day": first_work_day, "weekly_hours": weekly_hours })
}

/// Two running apps with the same first work day.
fn two_computers(dir: &Path, date: Date) -> [EasyHarvest; 2] {
    [(); 2].map(|()| started_on(dir, date))
}

fn correct_first_work_day(app: &mut EasyHarvest) {
    app.settings_form.first_work_day_input = "01.06.2024".into();
    send(app, Message::Settings(SettingsMsg::SaveProfile));
}

#[test]
fn the_first_start_notes_what_the_carryovers_belong_to() {
    let dir = old_folder();
    drop(started(dir.path()));
    let history = json(dir.path(), HISTORY);
    assert_eq!(noted(&history["own"]), current("2023-03-01", 41.0));
    let sam = &history["members"]["9"];
    assert_eq!(noted(sam), current("2024-07-01", 41.0));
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
        noted(&own),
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
fn a_correction_by_an_older_version_is_noticed_when_the_folder_is_taken_over() {
    let (old, new) = (old_folder(), corrected_folder());
    let mut app = started(old.path());
    folder::go(&mut app, new.path());
    let own = &json(new.path(), HISTORY)["own"];
    assert_eq!(own["recalculate_from"], 2023);
    assert_eq!(noted(own), current("2023-03-01", 41.0));
    assert!(app.is_carryover_updating(Person::Own));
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
        let results = history["own"]["carryover"].as_object_mut().unwrap();
        for result in results.values_mut() {
            let note = result["calculated_with"].as_object_mut().unwrap();
            assert!(note.remove("computed_for").is_some());
        }
    });
    drop(started(dir.path()));
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(noted(own), current("2023-03-01", 41.0));
    assert_eq!(own["recalculate_from"], serde_json::Value::Null);
}

/// The old values and the current settings do not fit together, so no single year is added.
#[test]
fn a_correction_by_an_older_version_calculates_all_years_together() {
    let dir = corrected_folder();
    let mut app = started_on(dir.path(), d(2026, 1, 15));
    assert_eq!(app.start_carryover_job(Person::Own).units(), 1);
    assert!(app.is_carryover_updating(Person::Own));
    let years = BTreeMap::from([(2025, COMPUTED), (2026, COMPUTED)]);
    let answer = carryover_answer(&app, Person::Own, years);
    assert_eq!(app.update(answer).units(), 0, "no endless loop");
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["recalculate_from"], serde_json::Value::Null);
    assert_eq!(noted(own), current("2024-06-01", 41.0));
    let years = own["carryover"].as_object().unwrap();
    assert_eq!(years.keys().collect::<Vec<_>>(), ["2025", "2026"]);
}

#[test]
fn recalculating_all_settles_the_mark() {
    let dir = corrected_folder();
    let mut app = started(dir.path());
    let task = app.update_settings(SettingsMsg::CarryoverReset);
    assert_eq!(task.units(), 1);
    calculate(&mut app, Person::Own, &[2025]);
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["recalculate_from"], serde_json::Value::Null);
    assert_eq!(noted(own), current("2024-06-01", 41.0));
    let old = json(dir.path(), "settings.json");
    assert_eq!(old["carryover"]["2025"]["overtime_hours"], 10.0);
}

#[test]
fn a_first_work_day_changed_here_needs_no_mark() {
    let dir = old_folder();
    let mut app = started(dir.path());
    correct_first_work_day(&mut app);
    calculate(&mut app, Person::Own, &[2025]);
    app.team
        .first_work_day_inputs
        .insert(9, "01.08.2024".into());
    send(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    calculate(&mut app, SAM, &[2025]);
    for app in [app, started(dir.path())] {
        for (who, day) in [(Person::Own, d(2024, 6, 1)), (SAM, d(2024, 8, 1))] {
            let person = app.person_pensum(who).unwrap();
            assert_eq!(outdated_from(&app, who), None, "{who:?}");
            for result in person.carryover.values() {
                let note = result.calculated_with.as_ref().unwrap();
                assert_eq!(note.computed_for.unwrap().first_work_day, Some(day));
            }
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
fn a_first_work_day_changed_by_this_version_on_another_computer_changes_nothing_here() {
    for is_calculated in [false, true] {
        let dir = old_folder();
        let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
        correct_first_work_day(&mut there);
        if is_calculated {
            calculate(&mut there, Person::Own, &[2025]);
        }
        let own = json(dir.path(), HISTORY)["own"].clone();
        send(
            &mut here,
            Message::Settings(SettingsMsg::TeamLeadModeToggle),
        );
        assert_eq!(here.settings.first_work_day, Some(d(2024, 6, 1)));
        read_clock_on(&mut here, d(2025, 1, 16));
        assert_eq!(json(dir.path(), HISTORY)["own"], own, "{is_calculated}");
    }
}

#[test]
fn adding_a_member_with_old_settings_marks_nobody() {
    let dir = old_folder();
    let [mut here, mut there] = two_computers(dir.path(), d(2025, 1, 15));
    correct_first_work_day(&mut there);
    calculate(&mut there, Person::Own, &[2025]);
    let calculated = json(dir.path(), HISTORY)["own"].clone();
    here.team.add_form.id_input = "10".into();
    here.team.add_form.name_input = "Kim".into();
    send(&mut here, Message::Team(TeamMsg::AddMember));
    assert_eq!(json(dir.path(), HISTORY)["own"], calculated);
    drop(started(dir.path()));
    assert_eq!(json(dir.path(), HISTORY)["own"], calculated);
}

/// The other computer calculates the same values again, so this app has no reason to save, and
/// with that to read, its settings. Midnight and a job compare, so they read them first.
#[test]
fn midnight_after_a_member_was_saved_with_old_settings_marks_nobody() {
    let midnight: fn(&mut EasyHarvest) = |app| read_clock_on(app, d(2025, 1, 16));
    let job: fn(&mut EasyHarvest) = |app| {
        assert_eq!(app.start_carryover_job(Person::Own).units(), 0);
    };
    for compare in [midnight, job] {
        let dir = old_folder();
        let [mut here, mut there] = two_computers(dir.path(), d(2025, 1, 15));
        let mut years = here.person_pensum(Person::Own).unwrap().carryover.clone();
        for result in years.values_mut() {
            let note = result.calculated_with.as_mut().unwrap();
            note.computed_for.as_mut().unwrap().first_work_day = Some(d(2024, 6, 1));
        }
        correct_first_work_day(&mut there);
        there
            .change_history(|history| {
                let own = history.own.as_mut().unwrap();
                own.carryover = years;
                own.recalculate_from = None;
            })
            .unwrap();
        there.copy_pensum_to_old_fields();
        let calculated = json(dir.path(), HISTORY)["own"].clone();

        assert!(here.mark_adjusted_year(SAM, 2024));
        assert_eq!(here.settings.first_work_day, Some(d(2023, 3, 1)));
        compare(&mut here);
        assert_eq!(here.settings.first_work_day, Some(d(2024, 6, 1)));
        assert_eq!(json(dir.path(), HISTORY)["own"], calculated);
    }
}

#[test]
fn without_a_computed_year_nothing_is_noted() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings["carryover"] = serde_json::json!({});
    });
    edit(dir.path(), "team_settings.json", |team| {
        team["members"][0]["first_work_day"] = serde_json::Value::Null;
        team["members"][0]["carryover"] = serde_json::json!({});
    });
    let [mut here, mut there] = two_computers(dir.path(), d(2025, 1, 15));
    correct_first_work_day(&mut there);
    drop(set_in_force(&mut here, SAM, "70"));
    read_clock_on(&mut here, d(2025, 1, 16));
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["carryover"], serde_json::json!({}));

    let sam = &json(dir.path(), HISTORY)["members"]["9"];
    assert_eq!(sam["carryover"], serde_json::json!({}));

    calculate(&mut there, Person::Own, &[2025]);
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(noted(own), current("2024-06-01", 41.0));
}

/// Its settings may be older than what it finds in the history now.
#[test]
fn try_again_does_not_compare() {
    let dir = old_folder();
    drop(started(dir.path()));
    let history = read(dir.path(), HISTORY);
    std::fs::write(dir.path().join(HISTORY), "{").unwrap();
    let mut here = started(dir.path());
    std::fs::write(dir.path().join(HISTORY), history).unwrap();
    let mut there = started(dir.path());
    correct_first_work_day(&mut there);
    calculate(&mut there, Person::Own, &[2025]);
    let calculated = json(dir.path(), HISTORY)["own"].clone();
    send(&mut here, Message::Pensum(PensumMsg::TryAgain));
    assert!(here.has_usable_history());
    assert_eq!(json(dir.path(), HISTORY)["own"], calculated);
}

/// The settings and the team of the other computer are read when its values are found.
#[tokio::test]
async fn an_app_with_old_settings_calculates_with_those_of_another_computer() {
    for (who, somebody_else) in [(Person::Own, SAM), (SAM, Person::Own)] {
        let dir = old_folder();
        let (url, _) = one_hour_a_year();
        let [mut here, mut there] = two_computers(dir.path(), d(2026, 1, 15));
        here.client = Some(client(&url));
        there.client = Some(client(&url));
        if who == Person::Own {
            correct_first_work_day(&mut there);
        } else {
            let inputs = &mut there.team.first_work_day_inputs;
            inputs.insert(9, "01.06.2024".into());
            send(&mut there, Message::Team(TeamMsg::FirstWorkDaySave(9)));
        }
        let job = there.start_carryover_job(who);
        finish(&mut there, job).await;
        let first_work_day = |app: &EasyHarvest| {
            let (current, _) = old_carryover(who, &app.settings, &app.team_settings).unwrap();
            current.first_work_day
        };
        let corrected = Some(d(2024, 6, 1));
        // This save takes over the values of `who`, but not what they were calculated with.
        assert!(here.mark_adjusted_year(somebody_else, 2024));
        assert_ne!(first_work_day(&here), corrected, "{who:?}");
        let job = here.start_carryover_job(who);
        assert_eq!(first_work_day(&here), corrected, "{who:?}");
        let mark = outdated_from(&here, who);
        assert_eq!(mark, None, "{who:?}: they are right already");
        finish(&mut here, job).await;
        assert_settled(dir.path(), &url, who).await;
    }
}

// ── Two computers at the same time ───────────────────────────────────────────

/// A stub with one hour of work in each year, so a result tells with which settings it was
/// calculated.
fn one_hour_a_year() -> (String, Log) {
    stub(|request, _| {
        let day = format!("{}-06-03", asked(request).1);
        entry_list(&[entry_json(1, &day, 1.0, 1, false)])
    })
}

/// No mark of `who` is left, and the carryovers are the ones a calculation from scratch gives.
async fn assert_settled(dir: &Path, url: &str, who: Person) {
    let mut app = started_on(dir, d(2026, 1, 15));
    app.client = Some(client(url));
    let mark = outdated_from(&app, who);
    assert_eq!(mark, None, "{who:?}");
    let carried = |app: &EasyHarvest| {
        [2025, 2026].map(|year| {
            let carried = app.year_inputs(who, year).unwrap().carried;
            (carried.vacation_days, carried.overtime_hours)
        })
    };
    let found = carried(&app);
    let task = app.on_carryover_reset(who);
    finish(&mut app, task).await;
    let right = carried(&app);
    let is_right = found
        .iter()
        .zip(&right)
        .all(|(a, b)| is_same(a.0, b.0) && is_same(a.1, b.1));
    assert!(is_right, "{who:?}: {found:?} {right:?}");
}

type Edit = fn(&mut EasyHarvest);

/// Both have their jobs on the way when something changes on one or both of them.
#[tokio::test]
async fn two_computers_settle_and_never_mark_each_other_in_turn() {
    let nothing: Edit = |_| {};
    let first_work_day: Edit = correct_first_work_day;
    let weekly_hours: Edit = |app| {
        app.settings_form.weekly_hours_input = "40".into();
        send(app, Message::Settings(SettingsMsg::SaveProfile));
    };
    let pensums: Edit = |app| {
        drop(set_in_force(app, Person::Own, "60"));
        drop(set_in_force(app, SAM, "70"));
    };
    let carryover: Edit = |app| {
        app.settings_form.carryover_year_input = "2025".into();
        app.settings_form.carryover_holiday_input = "1".into();
        app.settings_form.carryover_overtime_input = "77".into();
        app.settings_form.carryover_overwrite_confirm = Some(2025);
        send(app, Message::Settings(SettingsMsg::CarryoverSave));
        send(app, Message::Team(TeamMsg::CarryoverDelete(9, 2025)));
    };
    for (n, (change_here, change_there)) in [
        (nothing, first_work_day),
        (nothing, weekly_hours),
        (nothing, pensums),
        (first_work_day, weekly_hours),
        (weekly_hours, pensums),
        (pensums, first_work_day),
        (nothing, carryover),
        (carryover, weekly_hours),
        (pensums, carryover),
    ]
    .into_iter()
    .enumerate()
    {
        let dir = old_folder();
        let (url, _) = one_hour_a_year();
        let mut apps = two_computers(dir.path(), d(2026, 1, 15));
        for app in &mut apps {
            app.client = Some(client(&url));
        }
        let [here, there] = &mut apps;
        // Not the values of the older version, which nothing calculates.
        for who in [Person::Own, SAM] {
            let task = here.on_carryover_reset(who);
            finish(here, task).await;
        }
        // The first jobs are asked with the old values, their answers come after the changes.
        let first = here.start_carryover_jobs();
        change_there(there);
        change_here(here);
        let jobs = there.start_carryover_jobs();
        finish(here, first).await;
        finish(there, jobs).await;
        let again = here.start_carryover_jobs();
        finish(here, again).await;
        for app in &mut apps {
            let start = app.start_carryover_jobs();
            finish(app, start).await;
        }
        let settled = state_of(dir.path());
        for _ in 0..2 {
            for app in &mut apps {
                let start = app.start_carryover_jobs();
                finish(app, start).await;
                assert_eq!(app.error_banner, None, "{n}");
                assert!(state_of(dir.path()) == settled, "{n}: written again");
            }
        }
        for who in [Person::Own, SAM] {
            assert_settled(dir.path(), &url, who).await;
        }
    }
}

/// The answer of a job finds what another computer changed meanwhile, once.
#[tokio::test]
async fn an_answer_is_repeated_at_most_once() {
    let dir = old_folder();
    let [mut here, mut there] = two_computers(dir.path(), d(2026, 1, 15));
    let years = BTreeMap::from([(2026, COMPUTED)]);
    assert_eq!(here.start_carryover_job(Person::Own).units(), 1);
    plan(&mut there, Person::Own, d(2024, 7, 1), 60.0);
    let answer = carryover_answer(&here, Person::Own, years.clone());
    assert_eq!(here.update(answer).units(), 1, "calculated again");
    assert!(here.is_carryover_updating(Person::Own));

    plan(&mut there, Person::Own, d(2024, 8, 1), 70.0);
    let answer = carryover_answer(&here, Person::Own, years);
    assert_eq!(here.update(answer).units(), 0, "left for the next start");
    let own = &json(dir.path(), HISTORY)["own"];
    assert_eq!(own["recalculate_from"], 2024);
}

/// v1.13.0 sets no mark, and the calculation gave the same values as before.
#[test]
fn a_value_typed_on_another_computer_during_the_job_is_noticed() {
    let dir = old_folder();
    let mut here = started_on(dir.path(), d(2026, 1, 15));
    calculate(&mut here, Person::Own, &[2026]);
    calculate(&mut here, SAM, &[2026]);
    let typed = serde_json::json!({ "holiday_hours": 0.0, "overtime_hours": 77.0, "is_user_defined": true });
    for (who, file) in [(Person::Own, "settings.json"), (SAM, "team_settings.json")] {
        assert_eq!(here.start_carryover_job(who).units(), 1);
        edit(dir.path(), file, |file| {
            let person = match who {
                Person::Own => file,
                Person::Member(_) => &mut file["members"][0],
            };
            person["carryover"]["2025"] = typed.clone();
        });
        let years = BTreeMap::from([(2026, COMPUTED)]);
        let answer = carryover_answer(&here, who, years);
        assert_eq!(here.update(answer).units(), 1, "calculated again: {who:?}");
        assert_eq!(outdated_from(&here, who), Some(2025), "{who:?}");
        assert_eq!(
            here.year_inputs(who, 2025).unwrap().carried.overtime_hours,
            77.0
        );
    }
}
