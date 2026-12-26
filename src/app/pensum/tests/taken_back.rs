//! A change over two files whose second save fails: what the first one wrote is taken back, and
//! what another computer had written meanwhile stays.

use super::form::{act, fill};
use super::other_computer::two_computers;
use super::*;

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

/// The history is as `planned` in the file. Here it is as it was `before` the action or as in the
/// file, without a trace of what was not saved, and as in the file after the next look at it.
#[track_caller]
fn assert_history(dir: &Path, here: &mut EasyHarvest, planned: &[u8], before: &PensumHistory) {
    let planned: serde_json::Value = serde_json::from_slice(planned).unwrap();
    assert_eq!(json(dir, HISTORY), planned);
    let in_file = easy_harvest_store::pensum_history::load(dir).0;
    let now = here.history_now();
    assert!(now == *before || now == *in_file, "{now:?}");
    here.follow_other_computers();
    assert_eq!(here.history_now(), *in_file);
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
    let before = here.history_now();
    while_locked(dir.path(), "settings.json", || {
        save_profile(&mut here, "01.06.2024");
    });
    assert_history(dir.path(), &mut here, &planned, &before);
    assert_eq!(here.settings.first_work_day, Some(d(2023, 3, 1)));
}

/// Types `days` for 2024 in the form and one hour, the second press on "Save" included.
fn type_days(app: &mut EasyHarvest, days: &str) {
    let form = &mut app.settings_form;
    form.carryover_year_input = "2024".into();
    form.carryover_holiday_input = days.into();
    form.carryover_overtime_input = "1".into();
    form.carryover_overwrite_confirm = Some(2024);
    send(app, Message::Settings(SettingsMsg::CarryoverSave));
}

#[test]
fn a_typed_carryover_that_was_not_saved_leaves_every_figure_of_both_computers() {
    let (dir, mut here, mut there) = two_computers();
    plan_on(&mut there, Person::Own);
    type_days(&mut there, "7");
    let planned = read(dir.path(), HISTORY);
    let before = here.history_now();
    while_locked(dir.path(), "settings.json", || {
        type_days(&mut here, "4");
    });
    assert!(here.settings_form.carryover_error.is_some());
    assert_history(dir.path(), &mut here, &planned, &before);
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
    let before = here.history_now();
    while_locked(dir.path(), "team_settings.json", || add(&mut here));
    assert!(here.notices.text().is_some());
    assert!(here.team_settings.member(10).is_none());
    assert_history(dir.path(), &mut here, &planned, &before);
}

/// One of the user that was taken over, a typed one and one of a member.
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
        let before = here.history_now();
        let carryover = |app: &EasyHarvest| match who {
            Person::Own => app.settings.carryover.clone(),
            Person::Member(id) => app.team_settings.member(id).unwrap().carryover.clone(),
        };
        let old = carryover(&here);
        assert!(old.contains_key(&year));
        while_locked(dir.path(), name, || {
            here.on_carryover_delete(who, year);
        });
        let told = here.notices.text().unwrap();
        assert!(told.contains("Failed to save "), "{told}");
        assert_eq!(carryover(&here), old, "{who:?} {year}");
        assert_history(dir.path(), &mut here, &planned, &before);
        assert_eq!(carryover(&started(dir.path())), old, "{who:?} {year}");

        here.on_carryover_delete(who, year);
        let left = carryover(&started(dir.path()));
        assert_ne!(left.get(&year), old.get(&year), "{who:?} {year}");
    }
}

#[test]
fn a_start_day_of_a_member_that_was_not_saved_stays_only_in_its_field() {
    let (dir, mut here, mut there) = two_computers();
    plan_on(&mut there, SAM);
    let planned = read(dir.path(), HISTORY);
    let before = here.history_now();
    let typed = TeamMsg::FirstWorkDayInputChanged(9, "01.03.2024".into());
    send(&mut here, Message::Team(typed));
    let sam = |app: &EasyHarvest| app.team_settings.member(9).unwrap().clone();
    let old = sam(&here);
    while_locked(dir.path(), "team_settings.json", || {
        send(&mut here, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    });
    let told = here.notices.text().unwrap();
    assert!(told.contains("Failed to save team settings"), "{told}");
    assert_eq!(sam(&here).first_work_day, old.first_work_day);
    assert_eq!(sam(&here).carryover, old.carryover);
    let field = here.team.first_work_day_inputs.get(&9);
    assert_eq!(field.map(String::as_str), Some("01.03.2024"));
    assert_history(dir.path(), &mut here, &planned, &before);

    send(&mut here, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    assert_eq!(sam(&here).first_work_day, Some(d(2024, 3, 1)));
    assert!(here.team.first_work_day_inputs.is_empty());
    let team = &json(dir.path(), "team_settings.json")["members"][0];
    assert_eq!(team["first_work_day"], "2024-03-01");
    let told = here.notices.text().unwrap();
    let line = "Your change for Sam in 2024 is not in the carryover into 2025";
    assert!(told.starts_with(line), "{told}");
}

/// A value counts once it is saved. What Harvest said is in the field then, where "Save" takes it,
/// unless the user is typing there.
#[test]
fn a_detected_start_day_that_was_not_saved_waits_in_its_field() {
    for typed in [None, Some("01.0")] {
        let dir = old_folder();
        edit(dir.path(), "team_settings.json", |team| {
            let sam = team["members"][0].as_object_mut().unwrap();
            sam.remove("first_work_day");
        });
        drop(started(dir.path()));
        let mut app = started(dir.path());
        if let Some(typed) = typed {
            let typed = TeamMsg::FirstWorkDayInputChanged(9, typed.into());
            send(&mut app, Message::Team(typed));
        }
        let day = d(2023, 7, 1);
        while_locked(dir.path(), "team_settings.json", || {
            // `update` would look at the team file first and find nothing.
            drop(app.handle(Message::Team(TeamMsg::FirstWorkDayDetected(
                9,
                Ok(Some(day)),
            ))));
        });
        assert_eq!(app.first_work_day(SAM), None);
        let field = typed.unwrap_or("01.07.2023");
        assert_eq!(app.team.first_work_day_inputs[&9], field);
        if typed.is_none() {
            send(&mut app, Message::Team(TeamMsg::FirstWorkDaySave(9)));
            assert_eq!(app.first_work_day(SAM), Some(day));
            assert_eq!(started(dir.path()).first_work_day(SAM), Some(day));
        }
    }
}

/// Neither a saved adjustment nor one that was not saved writes the history. For a member those of
/// last year can only be deleted.
#[test]
fn an_adjustment_leaves_the_history_alone() {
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
        let before = here.history_now();
        while_locked(dir.path(), name, || drop(here.handle(action.clone())));
        assert!(here.notices.text().is_some(), "{what}");
        assert!(here.adjustment_forms.contains_key(&Person::Own));
        assert_history(dir.path(), &mut here, &planned, &before);

        drop(here.handle(action));
        assert_history(dir.path(), &mut here, &planned, &before);
    }
}

/// v1.13.0 removed Sam from the team, and the save of an own change is the first look at its file.
/// His entry can be one that this computer has changed as well.
#[test]
fn a_member_removed_there_does_not_come_back_with_an_own_change() {
    for is_changed in [false, true] {
        let (dir, mut here, _) = two_computers();
        if is_changed {
            edit(dir.path(), HISTORY, |history| {
                history["members"]["9"]["mirrored"] = 0.75.into();
            });
            here.take_over_history().unwrap();
        }
        edit(dir.path(), "team_settings.json", |team| {
            team["members"] = serde_json::json!([]);
        });
        here.mark_old_fields_unsaved(SAM);
        here.on_carryover_delete(Person::Own, 2025);
        assert!(here.team_settings.members.is_empty());
        let after = json(dir.path(), HISTORY);
        assert_eq!(after["members"], serde_json::json!({}), "{is_changed}");
        assert!(after["own"]["carryover"].get("2025").is_none());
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
            .change_history(|history| {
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

/// The first save has written what is known of Sam, and before the second one another computer
/// removes him from the team. What is taken back must not bring him back.
#[test]
fn a_member_removed_on_another_computer_between_the_two_saves_stays_removed() {
    for is_team_locked in [false, true] {
        let (dir, mut here, mut there) = two_computers();
        let before = here
            .by_user()
            .change_history(|history| {
                let sam = entry_mut(history, SAM).unwrap();
                sam.carryover.remove(&2025);
            })
            .unwrap();
        send(&mut there, Message::Team(TeamMsg::RemoveMember(9)));
        let members = |dir| json(dir, HISTORY)["members"].clone();
        assert_eq!(members(dir.path()), serde_json::json!({}));
        if is_team_locked {
            while_locked(dir.path(), "team_settings.json", || here.take_back(before));
        } else {
            here.take_back(before);
        }
        // The next look finds them in no team and would remove them again.
        assert_eq!(members(dir.path()), serde_json::json!({}));
        here.follow_other_computers();
        assert_eq!(members(dir.path()), serde_json::json!({}));
        assert_eq!(here.person_pensum(SAM), None, "{is_team_locked}");
        assert!(here.team_settings.member(9).is_none(), "{is_team_locked}");
    }
}
