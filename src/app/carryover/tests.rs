use super::super::{CurrentUserInfo, HarvestClient, SettingsMsg, StatsMsg, TeamMsg};
use super::*;
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::stats::PeriodStats;

fn auto(overtime_hours: f64) -> YearCarryover {
    YearCarryover {
        overtime_hours,
        ..Default::default()
    }
}

/// A year whose own balance differs from the total with the carryover.
fn year_result() -> (YearBalance, HolidayStats) {
    let balance = YearBalance {
        period: PeriodStats {
            total_hours: 2004.0,
            expected_hours: 2000.0,
            balance_hours: 4.0,
            working_days_expected: 250,
            days_with_entries: 250,
        },
        carryover_hours: 6.0,
        manual_adjustments_hours: 0.0,
        total_balance: 10.0,
    };
    let holidays = HolidayStats {
        days_taken: 20.0,
        days_remaining: 5.0,
        total_days: 25.0,
    };
    (balance, holidays)
}

/// The app in 2025 with a client that reaches nothing, a first work day in
/// `year` and a team member who started then too.
fn app(dir: &std::path::Path, year: i32) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.client = HarvestClient::for_stub(&ApiToken::new("t"), "1", "http://127.0.0.1:9").ok();
    app.settings.team_lead_mode = true;
    app.settings.first_work_day = Date::new(year, 1, 1);
    app.settings.carryover.insert(year, auto(0.0));
    app.team_settings.members.push(TeamMember {
        harvest_user_id: 9,
        display_name: "A".into(),
        work_percentage: 1.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: Vec::new(),
        first_work_day: Date::new(year, 1, 1),
        carryover: BTreeMap::from([(year, auto(0.0))]),
        overtime_adjustments:
            easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore::default(),
    });
    app
}

fn sign_in(app: &mut EasyHarvest) {
    drop(app.update(Message::CurrentUserLoaded(Ok(CurrentUserInfo {
        id: 1,
        is_admin: false,
    }))));
}

#[test]
fn a_failed_request_stores_nothing_and_ends_the_chain() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 2023);
    let task = app.update_settings(SettingsMsg::CarryoverSyncLoaded(
        app.carryover_sync_gen,
        2023,
        Err("timed out".into()),
    ));
    assert_eq!(task.units(), 0, "no loop on a failing request");
    assert_eq!(app.settings.carryover.keys().collect::<Vec<_>>(), [&2023]);
    assert_eq!(
        app.error_banner.as_deref(),
        Some(
            "The carryover into 2024 could not be calculated (timed out), so your balance is not complete. It is tried again at the next start, or now with \"Recalculate All\" in the settings."
        )
    );
    // The next start asks for the year again.
    let again = app.update_settings(SettingsMsg::CarryoverSyncStart);
    assert_eq!(again.units(), 1);
}

#[test]
fn a_failed_request_for_a_team_member_stores_nothing_and_is_said_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 2023);
    for _ in 0..2 {
        let task = app.update_team(TeamMsg::CarryoverSyncLoaded(
            9,
            0,
            2023,
            Err("timed out".into()),
        ));
        assert_eq!(task.units(), 0);
    }
    let member = app.team_settings.member(9).unwrap();
    assert_eq!(member.carryover.keys().collect::<Vec<_>>(), [&2023]);
    assert_eq!(app.error_banner.as_deref(), Some(TEAM_CARRYOVER_FAILED));
    assert_eq!(app.update_team(TeamMsg::CarryoverSyncStart(9)).units(), 1);
}

#[test]
fn stored_zeros_are_calculated_again_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 2021);
    let typed = YearCarryover {
        is_user_defined: true,
        ..Default::default()
    };
    let entries = [
        (2022, auto(3.0)),
        (2023, auto(0.0)),
        (2024, typed),
        (2025, auto(0.0)),
    ];
    app.settings.carryover.extend(entries.clone());
    let member = app.team_settings.member_mut(9).unwrap();
    member.carryover.extend(entries);

    sign_in(&mut app);
    let member = app.team_settings.member(9).unwrap();
    for carryover in [&app.settings.carryover, &member.carryover] {
        assert_eq!(carryover.keys().collect::<Vec<_>>(), [&2021, &2022, &2024]);
    }
    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert_eq!(saved.zero_carryovers_checked, Date::new(2025, 1, 15));

    // A zero calculated from now on is a result.
    app.settings.carryover.insert(2023, auto(0.0));
    sign_in(&mut app);
    assert!(app.settings.carryover.contains_key(&2023));
}

#[test]
fn a_calculated_carryover_keeps_the_earlier_years() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 2023);
    drop(app.update_settings(SettingsMsg::CarryoverSyncLoaded(
        app.carryover_sync_gen,
        2023,
        Ok(year_result()),
    )));
    let expected = YearCarryover {
        overtime_hours: 10.0,
        holiday_hours: 41.0, // 5 days of 8.2 h
        ..Default::default()
    };
    let text = |c: &YearCarryover| format!("{c:?}");
    assert_eq!(text(&app.settings.carryover[&2024]), text(&expected));

    // The page of a past year stores the same total.
    app.overtime_year = 2024;
    let (balance, holidays) = year_result();
    drop(app.update_stats(StatsMsg::Loaded(
        app.stats_gen,
        Ok((balance, holidays, Vec::new())),
    )));
    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert_eq!(
        saved.carryover.keys().collect::<Vec<_>>(),
        [&2023, &2024, &2025]
    );
    assert_eq!(text(&saved.carryover[&2025]), text(&expected));
}

#[test]
fn a_members_carryover_is_stored_with_their_own_pensum() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), 2023);
    app.team_settings.member_mut(9).unwrap().work_percentage = 0.5;
    drop(app.update_team(TeamMsg::CarryoverSyncLoaded(9, 0, 2023, Ok(year_result()))));
    let stored = &app.team_settings.member(9).unwrap().carryover[&2024];
    assert_eq!(stored.overtime_hours, 10.0);
    // 5 days of 4.1 h.
    assert!((stored.holiday_hours - 20.5).abs() < 1e-9, "{stored:?}");
}
