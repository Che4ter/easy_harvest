//! Adding a member: the facts are saved first, then the team. Whoever presses "Add" again saves the
//! rest.

use super::other_computer::two_computers;
use super::two_files::while_locked;
use super::*;
use crate::app::tests::known::facts_in;

const WHEATLEY: Person = Person::Member(7);

/// Presses "Add" for Wheatley with `percent` in the form.
fn add(app: &mut EasyHarvest, percent: &str) {
    app.team.add_form.id_input = "7".into();
    app.team.add_form.name_input = "Wheatley".into();
    app.team.add_form.percentage_input = percent.into();
    send(app, Message::Team(TeamMsg::AddMember));
}

/// They are in both files with `percent`, and nothing is left to do.
#[track_caller]
fn assert_added(dir: &Path, app: &EasyHarvest, percent: f64) {
    let entry = facts_in(dir).members[&7].clone();
    assert_eq!(entry.pensum, Pensum::constant(pct(percent)));
    assert_eq!(app.facts_of(WHEATLEY), Some(&entry));
    let team = json(dir, "team_settings.json");
    let members = team["members"].as_array().unwrap().iter();
    let added: Vec<_> = members.filter(|m| m["harvest_user_id"] == 7).collect();
    assert_eq!(added.len(), 1);
    assert_eq!(added[0]["work_percentage"], percent / 100.0);
    assert_eq!(app.team.add_form.id_input, "");
    assert_eq!(app.notices.text(), None);
}

#[track_caller]
fn assert_waits_in_the_form(app: &EasyHarvest, percent: &str, line: &str) {
    let told = app.notices.text().unwrap();
    assert!(told.starts_with(line), "{told}");
    assert!(app.team_settings.member(7).is_none());
    assert_eq!(app.team.add_form.id_input, "7");
    assert_eq!(app.team.add_form.name_input, "Wheatley");
    assert_eq!(app.team.add_form.percentage_input, percent);
}

#[test]
fn a_member_whose_facts_were_not_saved_waits_in_the_form() {
    let (dir, mut app, _) = two_computers();
    let team = read(dir.path(), "team_settings.json");
    while_locked(dir.path(), FACTS, || add(&mut app, "80"));
    assert_waits_in_the_form(&app, "80", "Failed to save employment.json");
    assert_eq!(read(dir.path(), "team_settings.json"), team);
    add(&mut app, "80");
    assert_added(dir.path(), &app, 80.0);
}

#[test]
fn a_member_who_is_not_in_the_team_yet_is_added_with_the_corrected_pensum() {
    let (dir, mut app, _) = two_computers();
    // It can be read as missing, but a save waits for it.
    let file = dir.path().join("team_settings.json");
    let team = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    add(&mut app, "80");
    assert_waits_in_the_form(&app, "80", "Failed to save team roster");
    let entry = facts_in(dir.path()).members[&7].clone();
    assert_eq!(entry.pensum, Pensum::constant(pct(80.0)));
    std::fs::write(&file, team).unwrap();
    app.follow_other_computers();
    assert_eq!(facts_in(dir.path()).members[&7], entry);

    add(&mut app, "60");
    assert_added(dir.path(), &app, 60.0);
}

/// Only the team of an older version has lost them, so their entry is still there.
#[test]
fn the_earlier_entries_of_a_member_who_is_added_again_are_told() {
    let line = "The earlier entries of Wheatley count again, with a pensum of 100 %. Change it on their card if that is wrong.";
    for (typed, expected) in [("80", Some(line)), ("100", None)] {
        let (dir, mut app, _) = two_computers();
        let team = read(dir.path(), "team_settings.json");
        add(&mut app, "100");
        save_extra_days(&mut app, WHEATLEY, 2025, "2");
        let entry = facts_in(dir.path()).members[&7].clone();
        std::fs::write(dir.path().join("team_settings.json"), team).unwrap();
        for mut app in [app, started(dir.path())] {
            app.follow_other_computers();
            assert!(app.team_settings.member(7).is_none());
            app.notices.clear();
            add(&mut app, typed);
            assert_eq!(app.notices.text().as_deref(), expected);
            assert_eq!(app.facts_of(WHEATLEY), Some(&entry));
            assert_eq!(facts_in(dir.path()).members[&7], entry);
            assert_eq!(app.team.add_form.id_input, "");
            let team = json(dir.path(), "team_settings.json");
            let team = team["members"].as_array().unwrap();
            let team: Vec<_> = team.iter().map(|m| &m["harvest_user_id"]).collect();
            assert_eq!(team, [9, 7]);
            edit(dir.path(), "team_settings.json", |team| {
                team["members"].as_array_mut().unwrap().pop();
            });
        }
    }
}
