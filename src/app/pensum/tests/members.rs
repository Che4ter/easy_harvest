//! Adding and removing team members.

use super::*;
use crate::app::team::TeamMemberStats;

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
fn a_removed_member_leaves_the_facts_and_starts_fresh_when_added_again() {
    let dir = old_folder();
    let mut app = started(dir.path());
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert_eq!(json(dir.path(), FACTS)["members"], serde_json::json!({}));
    add_sam(&mut app);
    let entry = app.facts_of(SAM).unwrap();
    assert_eq!(entry.pensum, Pensum::constant(Percentage::FULL));
    assert!(entry.figures.is_empty());
}

/// The team file is synced later than the facts, and the other computer starts in between: it takes
/// them over from the old fields once more.
#[test]
fn a_member_added_again_starts_fresh_also_after_another_computer_wrote_them_back() {
    let dir = old_folder();
    let mut here = started(dir.path());
    let old_team = read(dir.path(), "team_settings.json");
    send(&mut here, Message::Team(TeamMsg::RemoveMember(9)));
    let new_team = read(dir.path(), "team_settings.json");
    std::fs::write(dir.path().join("team_settings.json"), old_team).unwrap();
    drop(started(dir.path()));
    let back = &json(dir.path(), FACTS)["members"]["9"];
    assert_eq!(back["pensum"]["initial"], 0.5);
    std::fs::write(dir.path().join("team_settings.json"), new_team).unwrap();

    add_sam(&mut here);
    let entry = &json(dir.path(), FACTS)["members"]["9"];
    assert_eq!(entry["pensum"]["initial"], 1.0);
    assert_eq!(entry["figures"], serde_json::json!({}));
    assert_eq!(here.known_pensum(SAM), Percentage::FULL);
    assert_eq!(here.notices.text(), None);
}

/// Nothing that belongs to them is let go before the save has worked.
#[test]
fn a_member_whose_removal_could_not_be_saved_stays_in_the_team() {
    let dir = old_folder();
    let mut app = started(dir.path());
    app.team.stats.insert(9, TeamMemberStats::default());
    let typed = "01.02.2024".to_owned();
    app.team.first_work_day_inputs.insert(9, typed);
    app.impersonating = Some(9);
    let team = block_team_file(dir.path());
    let history = read(dir.path(), FACTS);
    let ask = PensumMsg::DeleteAsk(SAM, ListEntry::Member);
    send(&mut app, Message::Pensum(ask));
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    let told = app.notices.text().unwrap();
    assert!(told.starts_with("Sam was not removed: "), "{told}");
    assert!(app.team_settings.member(9).is_some());
    assert!(app.team.stats.contains_key(&9));
    assert!(app.team.first_work_day_inputs.contains_key(&9));
    assert!(app.facts_of(SAM).is_some());
    assert_eq!(app.impersonating, Some(9));
    assert!(!app.is_asking_to_delete(SAM, ListEntry::Member));
    assert_eq!(read(dir.path(), FACTS), history);

    let file = dir.path().join("team_settings.json");
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, team).unwrap();
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert!(app.team_settings.members.is_empty());
    assert!(!app.team.stats.contains_key(&9));
    assert!(app.team.first_work_day_inputs.is_empty());
    assert_eq!(app.facts_of(SAM), None);
    assert_eq!(app.impersonating, None);
    assert_eq!(app.notices.text(), None);
    let team = &json(dir.path(), "team_settings.json")["members"];
    assert_eq!(*team, serde_json::json!([]));
}

/// The removal writes the whole team, so nothing of an earlier failure is left.
#[test]
fn a_saved_removal_ends_the_line_about_the_team() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let team = block_team_file(dir.path());
    app.save_team_or_warn();
    let told = app.notices.text().unwrap();
    assert!(told.starts_with("Failed to save team settings"), "{told}");
    let file = dir.path().join("team_settings.json");
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, team).unwrap();
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert!(app.team_settings.members.is_empty());
    assert_eq!(app.notices.text(), None);
}

#[test]
fn a_removal_on_another_computer_ends_the_line_about_the_failed_one() {
    let dir = old_folder();
    drop(started(dir.path()));
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    let team = block_team_file(dir.path());
    send(&mut here, Message::Team(TeamMsg::RemoveMember(9)));
    let told = here.notices.text().unwrap();
    assert!(told.starts_with("Sam was not removed: "), "{told}");
    let file = dir.path().join("team_settings.json");
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, team).unwrap();
    send(&mut there, Message::Team(TeamMsg::RemoveMember(9)));
    here.take_over_team().unwrap();
    assert!(here.team_settings.members.is_empty());
    assert_eq!(here.notices.text(), None);
}

#[test]
fn a_member_whose_removal_was_not_saved_comes_back_with_all_changes() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, SAM, d(2025, 1, 10), 80.0);
    let before = figures(&started(dir.path()), SAM, 2025);
    let history = read(dir.path(), FACTS);
    let team = block_team_file(dir.path());
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert!(app.notices.text().is_some());
    assert_eq!(read(dir.path(), FACTS), history);

    let file = dir.path().join("team_settings.json");
    std::fs::remove_dir(&file).unwrap();
    std::fs::write(&file, &team).unwrap();
    assert_eq!(figures(&started(dir.path()), SAM, 2025), before);
}

#[test]
fn a_locked_file_says_what_to_do() {
    for name in ["team_settings.json", "overtime_adjustments.json"] {
        let dir = old_folder();
        let file = dir.path().join(name);
        if file.exists() {
            std::fs::remove_file(&file).unwrap();
        }
        std::fs::create_dir(&file).unwrap();
        let app = started(dir.path());
        let problem = app.facts_problem().unwrap();
        let way_out = ". Once it is available, press \"Try again\" in Settings \u{2192} Pensum.";
        let reads = problem.contains(&format!("The file {name} could not be read: "));
        assert!(reads && problem.ends_with(way_out), "{problem}");
    }
}

/// It is available, so the button would change nothing.
#[test]
fn a_file_of_a_newer_version_does_not_lead_to_try_again() {
    let dir = old_folder();
    std::fs::write(dir.path().join("team_settings.json"), "[1]").unwrap();
    let app = started(dir.path());
    let problem = app.facts_problem().unwrap();
    assert!(problem.contains("Update the app"), "{problem}");
    assert!(!problem.contains("Try again"), "{problem}");
}

#[test]
fn a_member_who_could_not_be_added_has_no_entry() {
    let dir = old_folder();
    std::fs::remove_file(dir.path().join("team_settings.json")).unwrap();
    let mut app = started(dir.path());
    std::fs::create_dir(dir.path().join("team_settings.json")).unwrap();
    add_sam(&mut app);
    assert!(app.team_settings.members.is_empty());
    assert_eq!(app.facts_of(SAM), None);
    let members = &json(dir.path(), FACTS)["members"];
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
        assert_eq!(app.facts_of(SAM), None);
    }
    let typed = TeamMsg::PercentageChanged("62,5".into());
    send(&mut app, Message::Team(typed));
    assert_eq!(app.team.add_form.error, None);
    add_sam(&mut app);
    let sam = &json(dir.path(), FACTS)["members"]["9"];
    assert_eq!(sam["pensum"]["initial"], 0.625);
    let team = json(dir.path(), "team_settings.json");
    assert_eq!(team["members"][0]["work_percentage"], 0.625);
    assert_eq!(
        app.team.add_form.percentage_input, "100",
        "for the next one"
    );
}

#[test]
fn the_cards_show_carried_vacation_in_days_and_hours() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let shown = |app: &EasyHarvest, who, year| {
        let start = app.start_into(who, year).unwrap();
        app.vacation_text(who, start.vacation_days)
    };
    // 3 days of 4.1 h, 5 and typed 2 days of 6.56 h.
    assert_eq!(shown(&app, SAM, 2025), "3.00d (12.30h)");
    assert_eq!(shown(&app, Person::Own, 2025), "5.00d (32.80h)");
    assert_eq!(shown(&app, Person::Own, 2024), "2.00d (13.12h)");
    // The days stay the same with another pensum.
    for who in [SAM, Person::Own] {
        plan(&mut app, who, d(2024, 9, 1), 100.0);
    }
    assert_eq!(shown(&app, SAM, 2025), "3.00d (24.60h)");
    assert_eq!(shown(&app, Person::Own, 2025), "5.00d (41.00h)");
    let typed = |holiday_hours| YearCarryover {
        holiday_hours,
        is_user_defined: true,
        ..Default::default()
    };
    app.put_old_figure(SAM, 2025, typed(12.3));
    assert_eq!(shown(&app, SAM, 2025), "1.50d (12.30h)");
    // All days taken leaves a trace of rounding.
    app.put_old_figure(Person::Own, 2025, typed(-1e-13));
    assert_eq!(shown(&app, Person::Own, 2025), "0.00d (0.00h)");
}

/// Their entry can still be in the file, and counts nowhere.
#[test]
fn nobody_outside_of_the_team_has_facts() {
    let dir = old_folder();
    drop(started(dir.path()));
    edit(dir.path(), FACTS, |file| {
        file["members"]["10"] = file["members"]["9"].clone();
    });
    let mut app = started(dir.path());
    let before = read(dir.path(), FACTS);
    for id in [10, 11] {
        let stranger = Person::Member(id);
        assert_eq!(app.facts_of(stranger), None);
        assert!(app.year_inputs(stranger, 2025).is_none());
        let changed = app.change_facts(stranger, |known| known.first_work_day = None);
        assert!(matches!(changed, Err(FactsSaveError::NobodyKnown)));
    }
    assert_eq!(read(dir.path(), FACTS), before);
}
