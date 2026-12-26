//! A change over two files whose second save fails: what the first one holds counts, the page says
//! what is missing, and what another computer had written meanwhile stays.

use super::form::{act, fill};
use super::other_computer::two_computers;
use super::*;
use crate::app::tests::known::{facts_in, own_in};

/// Runs `action` while the file `name` can neither be read nor written.
pub(super) fn while_locked<T>(dir: &Path, name: &str, action: impl FnOnce() -> T) -> T {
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

/// The facts in the file are as `planned`, and here after the next look too.
#[track_caller]
fn assert_facts(dir: &Path, here: &mut EasyHarvest, planned: &[u8]) {
    assert_eq!(read(dir, FACTS), planned);
    here.follow_other_computers();
    assert_eq!(here.facts_now(), facts_in(dir));
}

/// The start day is in the first file and counts, the hours of the week are not saved. "Save"
/// again saves them alone.
#[test]
fn the_second_file_that_fails_is_saved_by_pressing_save_again() {
    let (dir, mut here, mut there) = two_computers();
    plan_on(&mut there, Person::Own);
    here.settings_form.first_work_day_input = "01.06.2024".into();
    here.settings_form.holidays_input = "27".into();
    here.settings_form.weekly_hours_input = "42".into();
    while_locked(dir.path(), "settings.json", || {
        send(&mut here, Message::Settings(SettingsMsg::SaveProfile));
    });
    let error = here.settings_form.profile_error.clone().unwrap();
    assert!(error.starts_with("Save failed: "), "{error}");
    let form = &here.settings_form;
    assert_eq!(form.first_work_day_input, "01.06.2024");
    assert_eq!(form.holidays_input, "27");
    assert_eq!(form.weekly_hours_input, "42");
    let saved = own_in(dir.path());
    assert_eq!(saved.first_work_day, Some(d(2024, 6, 1)));
    let days = [2024, 2025].map(|year| saved.vacation_days_per_year.of_year(year));
    assert_eq!(days, [25, 27]);
    assert_eq!(saved.pensum.changes.len(), 1, "planned there");
    assert_eq!(here.facts_of(Person::Own), Some(&saved));
    assert_eq!(here.settings.total_weekly_hours, 41.0);
    assert_eq!(
        json(dir.path(), "settings.json")["total_weekly_hours"],
        41.0
    );

    let facts = read(dir.path(), FACTS);
    send(&mut here, Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(here.settings_form.profile_error, None);
    assert_eq!(
        json(dir.path(), "settings.json")["total_weekly_hours"],
        42.0
    );
    assert_eq!(read(dir.path(), FACTS), facts);
}

/// The other computer has added Chell and knows her pensum.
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
    let planned = read(dir.path(), FACTS);
    while_locked(dir.path(), "team_settings.json", || add(&mut here));
    let told = here.notices.text().unwrap();
    assert!(told.starts_with("Failed to save team roster"), "{told}");
    assert!(here.team_settings.member(10).is_none());
    assert_facts(dir.path(), &mut here, &planned);

    // Known by now, so the form says so and changes nothing.
    add(&mut here);
    let error = here.team.add_form.error.as_deref();
    assert!(error.unwrap().contains("already exists"), "{error:?}");
    assert_facts(dir.path(), &mut here, &planned);
}

/// Neither a saved adjustment nor one that was not saved writes the facts. For a member those of
/// last year can only be deleted.
#[test]
fn an_adjustment_leaves_the_facts_alone() {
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
        let planned = read(dir.path(), FACTS);
        while_locked(dir.path(), name, || drop(here.handle(action.clone())));
        assert!(here.notices.text().is_some(), "{what}");
        assert!(here.adjustment_forms.contains_key(&Person::Own));
        assert_facts(dir.path(), &mut here, &planned);

        drop(here.handle(action));
        assert_facts(dir.path(), &mut here, &planned);
    }
}

/// The day typed for Sam counts once it is saved, and stays in its field until then.
#[test]
fn a_start_day_of_a_member_that_was_not_saved_stays_only_in_its_field() {
    let (dir, mut here, mut there) = two_computers();
    plan_on(&mut there, SAM);
    let planned = read(dir.path(), FACTS);
    let before = here.facts_of(SAM).cloned();
    let typed = TeamMsg::FirstWorkDayInputChanged(9, "01.03.2024".into());
    send(&mut here, Message::Team(typed));
    while_locked(dir.path(), FACTS, || {
        send(&mut here, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    });
    let told = here.notices.text().unwrap();
    assert!(told.contains("Failed to save employment.json"), "{told}");
    assert_eq!(here.facts_of(SAM).cloned(), before);
    let field = here.team.first_work_day_inputs.get(&9);
    assert_eq!(field.map(String::as_str), Some("01.03.2024"));
    assert_facts(dir.path(), &mut here, &planned);

    send(&mut here, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    assert_eq!(here.first_work_day(SAM), Some(d(2024, 3, 1)));
    assert!(here.team.first_work_day_inputs.is_empty());
    let sam = &facts_in(dir.path()).members[&9];
    assert_eq!(sam.first_work_day, Some(d(2024, 3, 1)));
    assert_eq!(sam.pensum.changes.len(), 1, "planned there");
}

/// What Harvest said is in the field then, where "Save" takes it, unless the user is typing there.
#[test]
fn a_detected_start_day_that_was_not_saved_waits_in_its_field() {
    for typed in [None, Some("01.0")] {
        let dir = old_folder();
        edit(dir.path(), "team_settings.json", |team| {
            let sam = team["members"][0].as_object_mut().unwrap();
            sam.remove("first_work_day");
        });
        let mut app = started(dir.path());
        if let Some(typed) = typed {
            let typed = TeamMsg::FirstWorkDayInputChanged(9, typed.into());
            send(&mut app, Message::Team(typed));
        }
        let day = d(2023, 7, 1);
        while_locked(dir.path(), FACTS, || {
            let detected = TeamMsg::FirstWorkDayDetected(9, Ok(Some(day)));
            send(&mut app, Message::Team(detected));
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
