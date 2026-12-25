//! Another number of vacation days per year counts from the current year on.

use super::*;

/// The user and Sam since 2021 with 25 days a year, all of them taken; all years calculated.
pub(super) async fn all_days_taken(dir: &Path) -> EasyHarvest {
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    let mut app = app(dir, &url, 2021);
    for who in BOTH {
        calculate(&mut app, who).await;
        assert_days(&app, who, [0.0; 4], [25; 5]);
    }
    app
}

/// The user and Sam get 27 days.
pub(super) fn raise(app: &mut EasyHarvest) {
    app.fill_profile_form();
    app.settings_form.holidays_input = "27".into();
    let task = app.update(Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(task.units(), 0, "nothing is calculated again");
    app.team_settings.members[0].total_holiday_days_per_year = 27;
}

/// The days carried into 2022 to 2025, and the days per year that count for 2021 to 2025.
#[track_caller]
pub(super) fn assert_days(app: &EasyHarvest, who: Person, carried: [f64; 4], per_year: [u32; 5]) {
    let inputs = |year| app.year_inputs(who, year).unwrap();
    let found = [2022, 2023, 2024, 2025].map(|year| inputs(year).carried.vacation_days);
    let is_right = found
        .iter()
        .zip(&carried)
        .all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(is_right, "{who:?}: {found:?} instead of {carried:?}");
    let days = [2021, 2022, 2023, 2024, 2025].map(|year| inputs(year).holiday_days_per_year);
    assert_eq!(days, per_year, "{who:?}");
    assert_eq!(outdated_from(app, who), None, "{who:?}");
}

#[tokio::test]
async fn a_raise_gives_no_days_for_past_years() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    let past_at_25 = [25, 25, 25, 25, 27];
    for who in BOTH {
        assert_days(&app, who, [0.0; 4], past_at_25);
    }
    // The next start takes last year again.
    let jobs = app.start_carryover_jobs();
    assert_eq!(jobs.units(), 2);
    finish(&mut app, jobs).await;
    for who in BOTH {
        assert_days(&app, who, [0.0; 4], past_at_25);
    }
}

#[tokio::test]
async fn a_pensum_change_in_the_past_keeps_the_days_of_each_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    for who in BOTH {
        let before = stored(&app, who).carryover[&2025].overtime_hours;
        change(&mut app, who, |person| {
            let percentage = pct(80.0);
            let change = PensumChange { percentage };
            person.pensum.changes.insert(d(2023, 7, 1), change);
        });
        calculate(&mut app, who).await;
        let after = stored(&app, who).carryover[&2025].overtime_hours;
        assert!(after > before + 100.0, "{who:?} was calculated again");
        // The days of 2024 were booked at 100 %: each counts as 1.25 days.
        assert_days(&app, who, [0.0, 0.0, 0.0, -6.25], [25, 25, 25, 25, 27]);
    }
}

#[tokio::test]
async fn recalculating_all_uses_todays_number_and_the_vacation_page_follows() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    app.vacation.year = 2024;
    for who in BOTH {
        app.impersonating = match who {
            Person::Own => None,
            Person::Member(id) => Some(id),
        };
        app.recompute_vacation_summary();
        let total = |app: &EasyHarvest| app.vacation.summary.as_ref().unwrap().total_days;
        assert!(
            (total(&app) - 25.0).abs() < 1e-6,
            "{who:?}: {}",
            total(&app)
        );

        let job = app.on_carryover_reset(who);
        finish(&mut app, job).await;
        assert_days(&app, who, [2.0, 4.0, 6.0, 8.0], [27; 5]);
        assert!(
            (total(&app) - 33.0).abs() < 1e-6,
            "{who:?}: {}",
            total(&app)
        );
    }
}

/// The result with the number is gone; the years after it keep theirs.
#[tokio::test]
async fn a_deleted_year_uses_todays_number() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    for who in BOTH {
        let job = app.on_carryover_delete(who, 2023);
        finish(&mut app, job).await;
        assert_days(&app, who, [0.0, 2.0, 2.0, 2.0], [25, 27, 25, 25, 27]);
    }
}

/// It does not say with which number it was calculated.
#[tokio::test]
async fn for_a_typed_result_todays_number_counts() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    let typed = YearCarryover {
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2023, typed.clone());
    app.team_settings.members[0].carryover.insert(2023, typed);
    app.save_settings().unwrap();
    app.team_settings.save(dir.path()).unwrap();
    for who in BOTH {
        calculate(&mut app, who).await;
        assert_days(&app, who, [0.0; 4], [25, 27, 25, 25, 27]);
    }
}

/// Everyone since 2024 with all of last year's 25 days left, as v1.13.0 stored it: 25 days of
/// 8.2 hours.
fn taken_over(dir: &Path, url: &str) -> EasyHarvest {
    let mut app = app(dir, url, 2024);
    let into = |holiday_hours| YearCarryover {
        holiday_hours,
        ..Default::default()
    };
    let old = BTreeMap::from([(2024, into(0.0)), (2025, into(205.0))]);
    app.settings.carryover = old.clone();
    app.team_settings.members[0].carryover = old;
    app
}

/// The number is known only while it is taken over. A raise and a pensum change entered late are
/// an ordinary January.
#[tokio::test]
async fn a_year_taken_over_keeps_the_number_of_that_moment() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[]));
    let mut app = taken_over(dir.path(), &url);
    app.change_history(|_| {}).unwrap();
    raise(&mut app);
    for who in BOTH {
        assert_eq!(
            app.year_inputs(who, 2024).unwrap().holiday_days_per_year,
            25
        );
        change(&mut app, who, |person| {
            let change = PensumChange {
                percentage: pct(80.0),
            };
            person.pensum.changes.insert(d(2024, 7, 1), change);
        });
        calculate(&mut app, who).await;
        let this_year = app.year_inputs(who, 2025).unwrap();
        let (carried, all) = (
            this_year.carried.vacation_days,
            this_year.total_holiday_days(),
        );
        assert!((carried - 25.0).abs() < 1e-6, "{who:?}: {carried}");
        assert!((all - 52.0).abs() < 1e-6, "{who:?}: {all}");
    }
}

/// v1.13.0 runs on another computer and adds Kim there, whose last year it calculated.
#[tokio::test]
async fn a_person_who_arrives_later_is_taken_over_with_the_number_of_that_moment() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = taken_over(dir.path(), NOBODY);
    app.change_history(|_| {}).unwrap();
    let mut kim = app.team_settings.members[0].clone();
    kim.harvest_user_id = 10;
    kim.total_holiday_days_per_year = 30;
    app.team_settings.members.push(kim);
    app.change_history(|_| {}).unwrap();
    app.team_settings
        .member_mut(10)
        .unwrap()
        .total_holiday_days_per_year = 20;
    let last_year = app.year_inputs(Person::Member(10), 2024).unwrap();
    assert_eq!(last_year.holiday_days_per_year, 30);
}
