use super::super::harvest_stub::{client, entry, entry_json, entry_list, run, stub};
use super::super::pensum::tests::set_in_force;
use super::super::{Message, NavMsg, TeamMsg};
use super::*;
use easy_harvest_core::state::overtime_adjustments::{OvertimeAdjustment, OvertimeAdjustmentStore};
use easy_harvest_core::state::team::TeamMember;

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

fn adjustment(hours: f64) -> OvertimeAdjustment {
    OvertimeAdjustment {
        id: 1,
        date: "2025-01-10".into(),
        hours,
        reason: "Payout".into(),
    }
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
    drop(set_in_force(&mut app, Person::Member(9), "80"));
    assert_target(&app, 6.56);

    drop(app.update_team(TeamMsg::ImpersonationExit));
    assert_target(&app, 8.2);
}

#[test]
fn disconnecting_while_viewing_a_member_shows_the_own_day_target() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    drop(app.update_team(TeamMsg::ImpersonationStart(9)));
    drop(app.update(Message::Settings(crate::app::SettingsMsg::Disconnect)));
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
    let member = &mut app.team_settings.members[0];
    let theirs = member.overtime_adjustments.adjustments_for_mut(2025);
    theirs.push(adjustment(2.0));
    let own = app.overtime_adjustments.adjustments_for_mut(2025);
    own.push(adjustment(-7.0));

    let member = app.year_inputs(Person::Member(9), 2025).unwrap();
    assert_eq!(member.adjustments, 2.0);
    assert_eq!(member.user_id, Some(9));
    assert_eq!(member.holiday_task_ids, [99]);
    assert!((member.carried.vacation_days - 2.0).abs() < 1e-9);
    assert_eq!(member.carried.overtime_hours, 3.0);
    assert!((member.total_holiday_days() - 22.0).abs() < 1e-9);

    // Without a loaded profile the own inputs exist, only the id is missing.
    let own = app.year_inputs(Person::Own, 2025).unwrap();
    assert_eq!(own.user_id, None);
    assert_eq!(own.adjustments, -7.0);
    assert_eq!(own.total_holiday_days(), 25.0);
    assert!(app.year_inputs(Person::Member(404), 2025).is_none());
}

#[test]
fn the_vacation_summary_follows_the_viewed_member() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.settings.holiday_task_ids = vec![99];
    app.impersonating = Some(9);
    app.vacation.year = 2025;
    // Half a day of the user's, a whole one of the member's.
    app.vacation.entries = vec![entry(1, "2025-01-10", 4.1, 99, false)];
    app.recompute_vacation_summary();
    let summary = app.vacation.summary.unwrap();
    assert!((summary.used_days - 1.0).abs() < 1e-9, "{summary:?}");
    assert!((summary.total_days - 20.0).abs() < 1e-9, "{summary:?}");
}

#[tokio::test]
async fn a_team_card_shows_the_members_balance() {
    let dir = tempfile::tempdir().unwrap();
    // Today, one hour more than half a full-time day.
    let (url, log) = stub(|_, _| entry_list(&[entry_json(1, "2025-01-15", 5.1, 1, false)]));
    let mut app = app(dir.path());
    app.client = Some(client(&url));
    app.harvest_user_id = Some(1);
    app.team_settings.members[0].first_work_day = Date::new(2025, 1, 15);
    run(&mut app, Message::Team(TeamMsg::Refresh)).await;

    let requests: Vec<String> = log.all().into_iter().map(|r| r.path).collect();
    let mut entries = requests.iter().filter(|p| p.starts_with("/time_entries"));
    let query = entries.next().unwrap();
    assert!(
        query.split(['?', '&']).any(|part| part == "user_id=9"),
        "{query}"
    );
    assert_eq!(entries.next(), None);
    let balance = app.team.stats[&9].year_balance.as_ref().unwrap();
    assert!((balance.total_balance - 1.0).abs() < 1e-9, "{balance:?}");
}

/// A clock that was wrong for a while can leave a result into next year.
#[test]
fn only_a_past_year_keeps_the_vacation_days_it_was_calculated_with() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.settings.total_holiday_days_per_year = 27;
    app.team_settings.members[0].total_holiday_days_per_year = 27;
    let result = ComputedCarryover {
        vacation_days: 0.0,
        overtime_hours: 0.0,
        adopted: false,
        vacation_days_per_year: Some(25),
        stale: false,
        calculated_with: None,
    };
    app.change_history(|history| {
        let own = history.own.as_mut().unwrap();
        for person in [own, history.members.get_mut(&9).unwrap()] {
            person.carryover = [2025, 2026, 2027].map(|year| (year, result.clone())).into();
        }
    })
    .unwrap();
    for who in [Person::Own, Person::Member(9)] {
        let days = [2024, 2025, 2026]
            .map(|year| app.year_inputs(who, year).unwrap().holiday_days_per_year);
        assert_eq!(days, [25, 27, 27], "{who:?}");
    }
}

fn give(app: &mut EasyHarvest, who: Person, year: i32, days: f64) {
    app.change_history(|history| {
        let person = match who {
            Person::Own => history.own.as_mut(),
            Person::Member(id) => history.members.get_mut(&id),
        };
        let extra = &mut person.unwrap().extra_vacation;
        extra.add(year, days, "gift".into());
    })
    .unwrap();
}

/// The first year has 184 of 365 days; only the days per year are fewer for it.
#[test]
fn extra_days_count_whole_and_only_from_the_first_work_year_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    app.settings.first_work_day = Date::new(2025, 7, 1);
    for (year, total, extra) in [
        (2024, 0.0, 0.0),
        (2025, 17.602_739_726, 5.0),
        (2026, 30.0, 5.0),
    ] {
        give(&mut app, Person::Own, year, 5.0);
        app.vacation.year = year;
        app.recompute_vacation_summary();
        let summary = app.vacation.summary.clone().unwrap();
        assert!((summary.total_days - total).abs() < 1e-6, "{summary:?}");
        assert!((summary.extra_days - extra).abs() < 1e-9, "{summary:?}");
        assert!((summary.days_remaining - total).abs() < 1e-6, "{summary:?}");
    }
}

#[test]
fn a_cut_lowers_the_entitlement_of_its_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    give(&mut app, Person::Own, 2025, -3.0);
    let total = |year| app.vacation_entitlement(Person::Own, year);
    assert_eq!((total(2025), total(2026)), (Some(22.0), Some(25.0)));
}

#[test]
fn a_members_extra_days_are_not_the_users() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path());
    give(&mut app, Person::Member(9), 2025, 5.0);
    let total = |who| app.vacation_entitlement(who, 2025);
    assert_eq!(total(Person::Member(9)), Some(25.0));
    assert_eq!(total(Person::Own), Some(25.0), "25 without any");
    give(&mut app, Person::Own, 2025, 1.0);
    let total = |who| app.vacation_entitlement(who, 2025);
    assert_eq!(total(Person::Member(9)), Some(25.0));
    assert_eq!(total(Person::Own), Some(26.0));
}
