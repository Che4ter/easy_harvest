//! A change over two files whose second save fails: what the first one wrote is taken back, and
//! what another computer had written meanwhile stays.

use super::form::{act, fill};
use super::other_computer::two_computers;
use super::*;
use crate::app::carryover_form::BroughtAlong;

/// Runs `action` while the file `name` can neither be read nor written.
fn while_locked<T>(dir: &Path, name: &str, action: impl FnOnce() -> T) -> T {
    let file = dir.join(name);
    let contents = read(dir, name);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    let result = action();
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, contents).unwrap();
    result
}

/// 60 % from 1 June 2025, entered on `computer` for `who`.
fn plan_on(computer: &mut EasyHarvest, who: Person) {
    act(computer, PensumMsg::AddOpen(who));
    fill(computer, "01.06.2025", "60");
    act(computer, PensumMsg::Save);
    assert!(computer.pensum.edit.is_none(), "saved");
}

/// The history is as `planned` in the file and here.
fn assert_history(dir: &Path, here: &EasyHarvest, planned: &[u8]) {
    let planned: serde_json::Value = serde_json::from_slice(planned).unwrap();
    assert_eq!(json(dir, HISTORY), planned);
    let known = easy_harvest_store::pensum_history::load(dir).0;
    assert_eq!(here.history_now(), *known);
}

fn save_profile(app: &mut EasyHarvest, first_work_day: &str) {
    app.settings_form.first_work_day_input = first_work_day.into();
    send(app, Message::Settings(SettingsMsg::SaveProfile));
    assert!(app.settings_form.profile_error.is_some());
}

#[test]
fn a_profile_that_was_not_saved_leaves_what_another_computer_planned() {
    let (dir, mut here, mut there) = two_computers();
    plan_on(&mut there, Person::Own);
    let planned = read(dir.path(), HISTORY);
    while_locked(dir.path(), "settings.json", || {
        save_profile(&mut here, "01.06.2024");
    });
    assert_history(dir.path(), &here, &planned);
    assert_eq!(here.settings.first_work_day, Some(d(2023, 3, 1)));
}

/// The year after it was calculated from 1 January and gets the note of the new day at once.
#[test]
fn the_first_start_day_that_was_not_saved_is_in_no_result() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings.as_object_mut().unwrap().remove("first_work_day");
    });
    drop(started(dir.path()));
    edit(dir.path(), HISTORY, |history| {
        let result = &mut history["own"]["carryover"]["2025"];
        result["adopted"] = false.into();
        let of = &result["calculated_with"]["computed_for"];
        assert_eq!(of["first_work_day"], serde_json::Value::Null);
    });
    let mut app = started(dir.path());
    let before = read(dir.path(), HISTORY);
    while_locked(dir.path(), "settings.json", || {
        save_profile(&mut app, "01.06.2024");
    });
    assert_history(dir.path(), &app, &before);
}

/// The years after a typed one are to be calculated again only once the entry is saved.
#[test]
fn a_typed_carryover_that_was_not_saved_leaves_every_figure_of_both_computers() {
    let (dir, mut here, mut there) = two_computers();
    plan_on(&mut there, Person::Own);
    let typed = |vacation_days| BroughtAlong {
        year: 2024,
        vacation_days,
        overtime_hours: 1.0,
    };
    drop(there.save_typed_carryover(&typed(7.0)).unwrap());
    let planned = read(dir.path(), HISTORY);
    while_locked(dir.path(), "settings.json", || {
        here.save_typed_carryover(&typed(4.0)).unwrap_err();
    });
    assert_history(dir.path(), &here, &planned);
}

/// The other computer has added Chell and knows her pensum; its team file is not looked at here.
#[test]
fn a_member_who_was_not_added_keeps_the_pensum_of_another_computer() {
    let (dir, mut here, mut there) = two_computers();
    let add = |app: &mut EasyHarvest| {
        app.team.add_form.id_input = "10".into();
        app.team.add_form.name_input = "Chell".into();
        send(app, Message::Team(TeamMsg::AddMember));
    };
    add(&mut there);
    plan_on(&mut there, Person::Member(10));
    let planned = read(dir.path(), HISTORY);
    while_locked(dir.path(), "team_settings.json", || add(&mut here));
    assert!(here.notices.text().is_some());
    assert!(here.team_settings.member(10).is_none());
    assert_history(dir.path(), &here, &planned);
}

/// The figure into 2025 was taken over: only a saved entry for 2024 has it calculated again.
#[test]
fn a_typed_carryover_that_was_not_saved_leaves_the_year_after_it() {
    let dir = old_folder();
    drop(started(dir.path()));
    let mut app = started(dir.path());
    let before = read(dir.path(), HISTORY);
    while_locked(dir.path(), "settings.json", || {
        let typed = BroughtAlong {
            year: 2024,
            vacation_days: 4.0,
            overtime_hours: 1.0,
        };
        app.save_typed_carryover(&typed).unwrap_err();
    });
    assert_history(dir.path(), &app, &before);
}

/// A calculated year of the user, a typed one and one of a member.
#[test]
fn a_carryover_whose_deletion_was_not_saved_stays_everywhere() {
    for (who, year, name) in [
        (Person::Own, 2025, "settings.json"),
        (Person::Own, 2024, "settings.json"),
        (SAM, 2025, "team_settings.json"),
    ] {
        let (dir, mut here, mut there) = two_computers();
        plan_on(&mut there, who);
        let planned = read(dir.path(), HISTORY);
        let carryover = |app: &EasyHarvest| {
            let (_, old) = old_carryover(who, &app.settings, &app.team_settings).unwrap();
            old.clone()
        };
        let before = carryover(&here);
        assert!(before.contains_key(&year));
        while_locked(dir.path(), name, || {
            drop(here.on_carryover_delete(who, year));
        });
        let told = here.notices.text().unwrap();
        assert!(told.contains("Failed to save "), "{told}");
        assert_eq!(carryover(&here), before, "{who:?} {year}");
        assert_history(dir.path(), &here, &planned);
        assert_eq!(carryover(&started(dir.path())), before, "{who:?} {year}");

        drop(here.on_carryover_delete(who, year));
        let left = carryover(&started(dir.path()));
        assert_ne!(left.get(&year), before.get(&year), "{who:?} {year}");
    }
}

#[test]
fn a_start_day_of_a_member_that_was_not_saved_stays_only_in_its_field() {
    let (dir, mut here, mut there) = two_computers();
    plan_on(&mut there, SAM);
    let planned = read(dir.path(), HISTORY);
    let typed = TeamMsg::FirstWorkDayInputChanged(9, "01.03.2024".into());
    send(&mut here, Message::Team(typed));
    let sam = |app: &EasyHarvest| app.team_settings.member(9).unwrap().clone();
    let before = sam(&here);
    while_locked(dir.path(), "team_settings.json", || {
        send(&mut here, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    });
    let told = here.notices.text().unwrap();
    assert!(told.contains("Failed to save team settings"), "{told}");
    assert_eq!(sam(&here).first_work_day, before.first_work_day);
    assert_eq!(sam(&here).carryover, before.carryover);
    let field = here.team.first_work_day_inputs.get(&9);
    assert_eq!(field.map(String::as_str), Some("01.03.2024"));
    assert_history(dir.path(), &here, &planned);

    send(&mut here, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    assert_eq!(sam(&here).first_work_day, Some(d(2024, 3, 1)));
    assert!(here.team.first_work_day_inputs.is_empty());
    let team = &json(dir.path(), "team_settings.json")["members"][0];
    assert_eq!(team["first_work_day"], "2024-03-01");
    assert_eq!(here.notices.text(), None);
}

/// What Harvest says is known for as long as the app runs, and goes with the next save.
#[test]
fn a_detected_start_day_that_was_not_saved_stays_in_memory() {
    let dir = old_folder();
    edit(dir.path(), "team_settings.json", |team| {
        let sam = team["members"][0].as_object_mut().unwrap();
        sam.remove("first_work_day");
    });
    drop(started(dir.path()));
    let mut app = started(dir.path());
    let typed = TeamMsg::FirstWorkDayInputChanged(9, "01.0".into());
    send(&mut app, Message::Team(typed));
    let day = d(2023, 7, 1);
    while_locked(dir.path(), "team_settings.json", || {
        // `update` would look at the team file first and find nothing.
        drop(app.handle(Message::Team(TeamMsg::FirstWorkDayDetected(
            9,
            Ok(Some(day)),
        ))));
    });
    assert_eq!(app.first_work_day(SAM), Some(day));
    assert_eq!(app.team.first_work_day_inputs[&9], "01.0");
    app.save_team_or_warn();
    let team = &json(dir.path(), "team_settings.json")["members"][0];
    assert_eq!(team["first_work_day"], "2023-07-01");
}

/// Hours of last year have the carryover into this year calculated again, once they are saved. For a
/// member those of last year can only be deleted.
#[test]
fn an_adjustment_that_was_not_saved_leaves_the_year_after_it() {
    const FILE: &str = "overtime_adjustments.json";
    let cake = serde_json::json!({ "next_id": 1, "years": { "2024": [
        { "id": 0, "date": "2024-12-10", "hours": 2.0, "reason": "Cake" }
    ] } });
    let actions = [
        (
            "own save",
            FILE,
            Message::Adjustment(Person::Own, AdjustmentMsg::Save),
        ),
        (
            "own delete",
            FILE,
            Message::Adjustment(Person::Own, AdjustmentMsg::Delete(0)),
        ),
        (
            "member delete",
            "team_settings.json",
            Message::Adjustment(SAM, AdjustmentMsg::Delete(0)),
        ),
    ];
    for (what, name, action) in actions {
        let dir = old_folder();
        std::fs::write(dir.path().join(FILE), cake.to_string()).unwrap();
        edit(dir.path(), "team_settings.json", |team| {
            team["members"][0]["overtime_adjustments"] = cake.clone();
        });
        drop(started(dir.path()));
        let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
        here.overtime_adjustments = easy_harvest_store::Tracked::load(dir.path()).0;
        show_overtime_of(&mut here, 2024);
        let typed = ["11.12.2024", "3", "Turrets"];
        type_adjustment(&mut here, Person::Own, typed);
        plan_on(&mut there, Person::Own);
        let planned = read(dir.path(), HISTORY);
        while_locked(dir.path(), name, || drop(here.handle(action.clone())));
        assert!(here.notices.text().is_some(), "{what}");
        assert!(here.adjustment_forms.contains_key(&Person::Own));
        assert_history(dir.path(), &here, &planned);

        drop(here.handle(action));
        assert_ne!(read(dir.path(), HISTORY), planned, "a saved one counts");
    }
}

/// v1.13.0 removes Sam from the team while the deletion of an own carryover fails halfway. The save
/// of the team in between lets go of him; his entry can be one the first save has changed as well.
#[test]
fn a_member_removed_between_the_two_saves_does_not_come_back() {
    for is_changed in [false, true] {
        let (dir, mut here, _) = two_computers();
        if is_changed {
            edit(dir.path(), HISTORY, |history| {
                history["members"]["9"]["mirrored"] = 0.75.into();
            });
            here.take_over_history().unwrap();
        }
        let before = json(dir.path(), HISTORY);
        edit(dir.path(), "team_settings.json", |team| {
            team["members"] = serde_json::json!([]);
        });
        here.mark_old_fields_unsaved(SAM);
        while_locked(dir.path(), "settings.json", || {
            drop(here.on_carryover_delete(Person::Own, 2025));
        });
        assert!(here.team_settings.members.is_empty());
        let after = json(dir.path(), HISTORY);
        assert_eq!(after["members"], serde_json::json!({}), "{is_changed}");
        assert_eq!(after["own"], before["own"], "{is_changed}");
        assert_eq!(here.person_pensum(SAM), None);
        assert!(here.pensum.gone.is_empty());
    }
}

/// Another computer writes the history before the team file, so here she is in no team yet. The
/// team file is the same as before, or cannot be read.
#[test]
fn a_member_added_on_another_computer_between_the_two_saves_stays() {
    for is_team_locked in [false, true] {
        let (dir, mut here, mut there) = two_computers();
        let before = here
            .by_user()
            .change_history_with_files(|history, _| {
                let own = entry_mut(history, Person::Own).unwrap();
                own.carryover.remove(&2025);
            })
            .unwrap();
        there.team.add_form.id_input = "10".into();
        there.team.add_form.name_input = "Chell".into();
        send(&mut there, Message::Team(TeamMsg::AddMember));
        plan_on(&mut there, Person::Member(10));
        let theirs = json(dir.path(), HISTORY)["members"]["10"].clone();
        assert_eq!(theirs["changes"]["2025-06-01"]["percentage"], 0.6);
        if is_team_locked {
            while_locked(dir.path(), "team_settings.json", || here.take_back(before));
        } else {
            here.take_back(before);
        }
        let after = json(dir.path(), HISTORY);
        assert!(after["own"]["carryover"].get("2025").is_some());
        assert_eq!(after["members"]["10"], theirs, "{is_team_locked}");
    }
}
