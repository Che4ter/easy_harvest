use super::super::{NavMsg, TeamMsg};
use super::*;
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::team::TeamMember;
use std::collections::BTreeMap;

/// The user at 100 % and the member 9 at 50 % of 41 hours a week.
fn app(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.team_settings.members.push(TeamMember {
        harvest_user_id: 9,
        display_name: "Sam".into(),
        work_percentage: 0.5,
        total_holiday_days_per_year: 20,
        holiday_task_ids: vec![99],
        first_work_day: None,
        carryover: BTreeMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    });
    app
}

fn assert_target(app: &EasyHarvest, hours: f64) {
    let shown = app.cached_expected_hours;
    assert!((shown - hours).abs() < 1e-9, "{shown} != {hours}");
}

#[test]
fn the_day_target_follows_the_viewed_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    assert_target(&app, 8.2);

    drop(app.update_team(TeamMsg::ImpersonationStart(9)));
    assert_target(&app, 4.1);
    drop(app.update_navigation(NavMsg::DateNext));
    assert_target(&app, 4.1);
    app.team.work_percentage_inputs.insert(9, "80".into());
    drop(app.update_team(TeamMsg::WorkPercentageSave(9)));
    assert_target(&app, 6.56);

    drop(app.update_team(TeamMsg::ImpersonationExit));
    assert_target(&app, 8.2);
}

#[test]
fn disconnecting_while_viewing_a_member_shows_the_own_day_target() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    drop(app.update_team(TeamMsg::ImpersonationStart(9)));
    drop(app.on_settings_disconnect());
    assert_target(&app, 8.2);
}

#[test]
fn an_old_percentage_that_is_no_pensum_counts_as_full_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    let today = app.now.date();
    for percentage in [0.0, -0.5, 1.5, f64::NAN] {
        app.settings.work_percentage = percentage;
        app.team_settings.members[0].work_percentage = percentage;
        for who in [Person::Own, Person::Member(9)] {
            let daily = app.work_hours(who).daily_hours(today);
            assert!((daily - 8.2).abs() < 1e-9, "{percentage} {who:?}: {daily}");
        }
    }
}

#[test]
fn the_year_inputs_are_those_of_the_person() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.team_settings.members[0].carryover.insert(
        2025,
        YearCarryover {
            holiday_hours: 8.2,
            overtime_hours: 3.0,
            ..Default::default()
        },
    );
    let member = app.year_inputs(Person::Member(9), 2025).unwrap();
    assert_eq!(member.user_id, Some(9));
    assert_eq!(member.holiday_task_ids, [99]);
    assert!((member.carried.vacation_days - 2.0).abs() < 1e-9);
    assert_eq!(member.carried.overtime_hours, 3.0);
    assert!((member.total_holiday_days - 22.0).abs() < 1e-9);

    // Without a loaded profile the own inputs exist, only the id is missing.
    let own = app.year_inputs(Person::Own, 2025).unwrap();
    assert_eq!(own.user_id, None);
    assert_eq!(own.total_holiday_days, 25.0);
    assert!(app.year_inputs(Person::Member(404), 2025).is_none());
}
