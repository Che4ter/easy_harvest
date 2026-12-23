//! Adding and removing team members.

use super::*;
use easy_harvest_core::pensum::Pensum;

fn add_sam(app: &mut EasyHarvest) {
    app.team.add_form.id_input = "9".into();
    app.team.add_form.name_input = "Sam".into();
    send(app, Message::Team(TeamMsg::AddMember));
}

/// Puts a folder in the place of the team file, so it is neither read nor written.
fn block_team_file(dir: &Path) -> Vec<u8> {
    let file = dir.join("team_settings.json");
    let team = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    team
}

#[test]
fn a_removed_member_leaves_the_history_and_starts_fresh_when_added_again() {
    let dir = old_folder();
    let mut app = started(dir.path());
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert_eq!(json(dir.path(), HISTORY)["members"], serde_json::json!({}));
    add_sam(&mut app);
    let entry = app.person_pensum(SAM).unwrap();
    assert_eq!(entry.pensum, Pensum::constant(Percentage::FULL));
    assert!(entry.carryover.is_empty());
}

/// The other computer still lists the member at midnight and writes their entry back.
#[test]
fn a_member_added_again_starts_fresh_also_after_another_computer_wrote_them_back() {
    let dir = old_folder();
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    send(&mut here, Message::Team(TeamMsg::RemoveMember(9)));
    drop(set_in_force(&mut there, Person::Own, "60"));
    read_clock_on(&mut there, d(2025, 1, 16));
    let back = &json(dir.path(), HISTORY)["members"]["9"];
    assert_eq!(back["initial"], 0.5);

    add_sam(&mut here);
    let entry = &json(dir.path(), HISTORY)["members"]["9"];
    assert_eq!(entry["initial"], 1.0);
    assert_eq!(entry["carryover"], serde_json::json!({}));
    assert_eq!(here.pensum_today(SAM), Percentage::FULL);
    assert_eq!(here.pensum_changed_outside(SAM), None);
}

#[test]
fn a_member_whose_removal_was_not_saved_comes_back_with_all_changes() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, SAM, d(2025, 1, 10), 80.0);
    let before = figures(&started(dir.path()), SAM, 2025);
    let history = read(dir.path(), HISTORY);
    let team = block_team_file(dir.path());
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert!(app.error_banner.is_some());
    assert_eq!(read(dir.path(), HISTORY), history);

    let file = dir.path().join("team_settings.json");
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, &team).unwrap();
    assert_eq!(figures(&started(dir.path()), SAM, 2025), before);
}

#[test]
fn a_member_who_could_not_be_added_has_no_history() {
    let dir = old_folder();
    std::fs::remove_file(dir.path().join("team_settings.json")).unwrap();
    let mut app = started(dir.path());
    std::fs::create_dir(dir.path().join("team_settings.json")).unwrap();
    add_sam(&mut app);
    assert!(app.team_settings.members.is_empty());
    assert_eq!(app.person_pensum(SAM), None);
    let members = &json(dir.path(), HISTORY)["members"];
    assert_eq!(*members, serde_json::json!({}));
}

#[test]
fn a_new_member_starts_with_the_pensum_of_the_form() {
    let dir = old_folder();
    let mut app = started(dir.path());
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert_eq!(app.team.add_form.percentage_input, "100");
    for wrong in ["", "0.5", "101"] {
        let typed = TeamMsg::PercentageChanged(wrong.into());
        send(&mut app, Message::Team(typed));
        add_sam(&mut app);
        assert_eq!(
            app.team.add_form.error.as_deref(),
            Some("Invalid pensum (1\u{2013}100)"),
            "{wrong}"
        );
        assert!(app.team_settings.members.is_empty());
        assert_eq!(app.person_pensum(SAM), None);
    }
    let typed = TeamMsg::PercentageChanged("62,5".into());
    send(&mut app, Message::Team(typed));
    assert_eq!(app.team.add_form.error, None);
    add_sam(&mut app);
    let sam = &json(dir.path(), HISTORY)["members"]["9"];
    assert_eq!(
        (&sam["initial"], &sam["mirrored"]),
        (&0.625.into(), &0.625.into())
    );
    let team = json(dir.path(), "team_settings.json");
    assert_eq!(team["members"][0]["work_percentage"], 0.625);
    assert_eq!(
        app.team.add_form.percentage_input, "100",
        "for the next one"
    );
}

#[test]
fn the_card_shows_carried_vacation_in_days_and_hours() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let shown = |app: &EasyHarvest| {
        let sam = app.team_settings.member(9).unwrap();
        app.carried_vacation_text(sam, 2025, &sam.carryover[&2025])
    };
    // 3 days of 4.1 h.
    assert_eq!(shown(&app), "3.00d (12.3h) vac");
    // Days that were calculated stay the same while a new pensum waits for its calculation.
    plan(&mut app, SAM, d(2024, 9, 1), 100.0);
    assert_eq!(shown(&app), "3.00d (24.6h) vac");
    let mut typed = app.team_settings.member(9).unwrap().clone();
    let entry = typed.carryover.get_mut(&2025).unwrap();
    entry.is_user_defined = true;
    entry.holiday_hours = 12.3;
    let entry = entry.clone();
    assert_eq!(
        app.carried_vacation_text(&typed, 2025, &entry),
        "1.50d (12.3h) vac"
    );
}
