//! v1.13.0 on another computer with the same data folder.

use super::*;
use crate::app::banner::Notice;
use crate::app::pensum::tests::{FACTS, d, json, old_folder, read, save_change, started_on};
use crate::app::person::Person;
use crate::app::setup::tests::{self as setup, Computer, finish_from};
use crate::app::tests::known::{facts_in, own_in};
use crate::app::{Message, SettingsMsg, SetupMsg, TeamMsg};
use easy_harvest_core::carryover::YearStart;
use std::path::Path;
use v1_13_0::{OldVersion, typed};

pub(in crate::app) mod v1_13_0;

const SAM: Person = Person::Member(9);
const FILES: [&str; 2] = ["settings.json", "team_settings.json"];

fn started(dir: &Path) -> EasyHarvest {
    started_on(dir, d(2025, 1, 15))
}

fn look(app: &mut EasyHarvest) {
    drop(app.follow_other_computers_on_page());
}

/// How often the banner says that an older version is used.
fn told(app: &EasyHarvest) -> usize {
    let text = app.notices.text().unwrap_or_default();
    text.lines().filter(|line| *line == STILL_USED).count()
}

fn marks(dir: &Path) -> [serde_json::Value; 2] {
    FILES.map(|file| json(dir, file)["employment_since"].clone())
}

/// What everybody starts 2025 with.
fn into_2025(app: &EasyHarvest) -> [Option<YearStart>; 2] {
    [Person::Own, SAM].map(|who| app.start_into(who, 2025))
}

fn save(app: &mut EasyHarvest, msgs: impl IntoIterator<Item = SettingsMsg>) {
    for msg in msgs {
        drop(app.update(Message::Settings(msg)));
    }
    assert_eq!(app.settings_form.profile_error, None);
}

/// Another start day, pensum and figure than v1.13.0 has.
fn change_facts(app: &mut EasyHarvest) {
    save_change(app, Person::Own, "50", "01.02.2025");
    save_change(app, SAM, "100", "01.02.2025");
    app.fill_profile_form();
    save(
        app,
        [
            SettingsMsg::FirstWorkDayChanged("01.04.2023".into()),
            SettingsMsg::HolidaysChanged("27".into()),
            SettingsMsg::SaveProfile,
        ],
    );
    save(
        app,
        [
            SettingsMsg::CarryoverEdit(2025),
            SettingsMsg::CarryoverHolidayChanged("6".into()),
            SettingsMsg::CarryoverOvertimeChanged("12".into()),
            SettingsMsg::CarryoverSave,
        ],
    );
    drop(app.update(Message::Settings(SettingsMsg::CarryoverSave)));
}

#[test]
fn v1_13_0_that_still_saves_is_told_once_per_save() {
    type Save = fn(&OldVersion);
    let saves: [(usize, Save); 2] = [(0, OldVersion::save_settings), (1, OldVersion::save_team)];
    for (file, save_old) in saves {
        let dir = old_folder();
        let mut app = started(dir.path());
        assert_eq!(app.notices.text(), None);
        for _ in 0..2 {
            save_old(&OldVersion::start(dir.path()));
            assert!(marks(dir.path())[file].is_null());
            for _ in 0..2 {
                look(&mut app);
                assert_eq!(told(&app), 1, "{file}");
            }
            drop(app.update(Message::NoticeClosed(Notice::Errors)));
            assert_eq!(told(&app), 0);
            assert!(marks(dir.path()).iter().all(|mark| !mark.is_null()));
            look(&mut app);
            assert_eq!(told(&app), 0, "it has not saved again");
        }
        // Also when it was not there meanwhile.
        save_old(&OldVersion::start(dir.path()));
        assert_eq!(told(&started(dir.path())), 1);
    }
}

#[test]
fn v1_13_0_saves_what_it_had_in_memory_and_no_fact_changes() {
    let dir = old_folder();
    let mut old = OldVersion::start(dir.path());
    let mut app = started(dir.path());
    change_facts(&mut app);
    let (facts, figures) = (read(dir.path(), FACTS), into_2025(&app));
    assert!(figures.iter().all(Option::is_some));
    old.save_settings();
    old.save_team();
    old.save_adjustments();
    look(&mut app);
    let is_as_before = |app: &EasyHarvest| {
        assert_eq!(read(dir.path(), FACTS), facts);
        assert_eq!(into_2025(app), figures);
        assert_eq!(app.first_work_day(Person::Own), Some(d(2023, 4, 1)));
        assert_eq!(told(app), 1);
    };
    is_as_before(&app);
    is_as_before(&started(dir.path()));

    // What its user enters after that is told, and counts only there.
    old.settings["work_percentage"] = 0.2.into();
    old.settings["first_work_day"].take();
    old.settings["total_holiday_days_per_year"] = 40.into();
    old.settings["carryover"]["2025"] = typed(80.0, 99.0);
    old.members[0]["work_percentage"] = 0.2.into();
    old.members[0]["carryover"] = serde_json::json!({});
    old.save_settings();
    old.save_team();
    look(&mut app);
    is_as_before(&app);
    is_as_before(&started(dir.path()));

    // A correction is no fact of this file: it counts, whoever has entered it.
    old.adjustments = serde_json::json!({ "next_id": 1, "years": { "2025": [
        { "id": 0, "date": "2025-01-10", "hours": 2.0, "reason": "Cake" } ] } });
    old.save_adjustments();
    look(&mut app);
    assert_eq!(app.overtime_adjustments.adjustments_total(2025), 2.0);
    is_as_before(&app);
}

/// What it does not know inside of a field is gone after its save.
#[test]
fn the_model_of_v1_13_0_writes_only_what_the_original_knows() {
    let dir = old_folder();
    let mut settings = json(dir.path(), "settings.json");
    settings["carryover"] = serde_json::json!({
        "2024": { "holiday_days": 3.5, "overtime_hours": 1.5, "cake": true }
    });
    std::fs::write(dir.path().join("settings.json"), settings.to_string()).unwrap();
    let mut team = json(dir.path(), "team_settings.json");
    team["members"][0]["overtime_adjustments"] = serde_json::json!({ "next_id": 1, "cake": true,
        "years": { "2024": [
            { "id": 0, "date": "2024-05-01", "hours": 1.0, "reason": "Cake", "lie": true } ] } });
    std::fs::write(dir.path().join("team_settings.json"), team.to_string()).unwrap();
    let old = OldVersion::start(dir.path());
    old.save_settings();
    old.save_team();
    assert_eq!(
        json(dir.path(), "settings.json")["carryover"]["2024"],
        serde_json::json!({
            "holiday_hours": 0.0, "overtime_hours": 1.5, "is_user_defined": false
        })
    );
    assert_eq!(
        json(dir.path(), "team_settings.json")["members"][0]["overtime_adjustments"],
        serde_json::json!({ "next_id": 1, "years": { "2024": [
            { "id": 0, "date": "2024-05-01", "hours": 1.0, "reason": "Cake" } ] } })
    );
}

/// Its team is older than the member.
#[test]
fn a_member_v1_13_0_does_not_know_keeps_their_entry() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let old = OldVersion::start(dir.path());
    let add = |app: &mut EasyHarvest| {
        app.team.add_form.name_input = "Wheatley".into();
        app.team.add_form.id_input = "7".into();
        drop(app.update(Message::Team(TeamMsg::AddMember)));
        assert_eq!(app.team.add_form.error, None);
    };
    add(&mut app);
    for msg in [
        TeamMsg::FirstWorkDayInputChanged(7, "01.01.2024".into()),
        TeamMsg::FirstWorkDaySave(7),
    ] {
        drop(app.update(Message::Team(msg)));
    }
    let entry = facts_in(dir.path()).members[&7].clone();
    let with_them = read(dir.path(), "team_settings.json");
    let is_back = |app: &EasyHarvest| {
        let known = app.facts_of(Person::Member(7));
        assert_eq!(known, Some(&entry));
        assert_eq!(entry.first_work_day, Some(d(2024, 1, 1)));
    };
    old.save_team();
    look(&mut app);
    assert!(app.team_settings.member(7).is_none());
    assert_eq!(facts_in(dir.path()).members[&7], entry);
    // The file comes back, or somebody adds them again.
    std::fs::write(dir.path().join("team_settings.json"), with_them).unwrap();
    look(&mut app);
    is_back(&app);
    old.save_team();
    look(&mut app);
    add(&mut app);
    is_back(&app);
    let member = &OldVersion::start(dir.path()).members[1];
    assert_eq!(member["first_work_day"], "2024-01-01");
}

/// Byte for byte, whatever is changed here.
#[test]
fn the_old_fields_stay_as_they_were_at_the_import() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let before = FILES.map(|file| read(dir.path(), file));
    let old = json(dir.path(), FILES[0]);
    let of_v1_13_0 = json(old_folder().path(), FILES[0]);
    for field in ["work_percentage", "first_work_day", "carryover"] {
        assert_eq!(old[field], of_v1_13_0[field], "{field}");
    }
    change_facts(&mut app);
    drop(app.update(Message::Team(TeamMsg::FirstWorkDayInputChanged(
        9,
        "01.08.2024".into(),
    ))));
    drop(app.update(Message::Team(TeamMsg::FirstWorkDaySave(9))));
    assert_eq!(app.first_work_day(SAM), Some(d(2024, 8, 1)));
    drop(started(dir.path()));
    assert_eq!(FILES.map(|file| read(dir.path(), file)), before);
}

/// It takes a file without these fields for a damaged one, or for 100 % and 25 days.
#[tokio::test]
async fn v1_13_0_reads_a_new_folder_and_a_new_member() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    for msg in [SetupMsg::Change, SetupMsg::PensumChanged("80".into())] {
        setup::send(&mut app, msg).await;
    }
    finish_from(&mut app, "01.07.2026").await;
    assert_eq!(app.setup.error, None);
    app.team.add_form.name_input = "Wheatley".into();
    app.team.add_form.id_input = "7".into();
    app.team.add_form.percentage_input = "60".into();
    drop(app.update(Message::Team(TeamMsg::AddMember)));

    let old = OldVersion::start(&dir);
    assert_eq!(old.settings["work_percentage"], 0.8);
    assert_eq!(old.settings["first_work_day"], "2026-07-01");
    let days = own_in(&dir).vacation_days_per_year.of_year(2026);
    assert_eq!(old.settings["total_holiday_days_per_year"], days);
    let [member] = &*old.members else {
        panic!("{:?}", old.members);
    };
    assert_eq!(member["harvest_user_id"], 7);
    assert_eq!(member["work_percentage"], 0.6);
    assert_eq!(member["total_holiday_days_per_year"], days);
    // Its next save changes nothing here.
    let facts = facts_in(&dir);
    old.save_settings();
    old.save_team();
    look(&mut app);
    assert_eq!(facts_in(&dir), facts);
}
