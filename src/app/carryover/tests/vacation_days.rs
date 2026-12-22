//! Another number of vacation days per year counts from the current year on.

use super::*;

/// The user and Sam since 2021 with 25 days a year, all of them taken; all years calculated.
async fn all_days_taken(dir: &Path) -> EasyHarvest {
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
fn raise(app: &mut EasyHarvest) {
    app.fill_profile_form();
    app.settings_form.holidays_input = "27".into();
    let task = app.update(Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(task.units(), 0, "nothing is calculated again");
    app.team_settings.members[0].total_holiday_days_per_year = 27;
}

/// The days carried into 2022 to 2025, and the days per year that count for 2021 to 2025.
#[track_caller]
fn assert_days(app: &EasyHarvest, who: Person, carried: [f64; 4], per_year: [u32; 5]) {
    let inputs = |year| app.year_inputs(who, year).unwrap();
    let found = [2022, 2023, 2024, 2025].map(|year| inputs(year).carried.vacation_days);
    let is_right = found
        .iter()
        .zip(&carried)
        .all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(is_right, "{who:?}: {found:?} instead of {carried:?}");
    let days = [2021, 2022, 2023, 2024, 2025].map(|year| inputs(year).holiday_days_per_year);
    assert_eq!(days, per_year, "{who:?}");
    assert_eq!(stored(app, who).recalculate_from, None, "{who:?}");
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

/// Neither says with which number it was calculated.
#[tokio::test]
async fn for_taken_over_and_typed_results_todays_number_counts() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    let typed = YearCarryover {
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2023, typed.clone());
    app.team_settings.members[0].carryover.insert(2023, typed);
    for who in BOTH {
        change(&mut app, who, |person| {
            person.carryover.insert(2025, adopted(0.0, 0.0));
        });
        assert_days(&app, who, [0.0; 4], [25, 27, 25, 27, 27]);
    }
}
