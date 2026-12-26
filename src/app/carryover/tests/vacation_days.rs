//! Another number of vacation days per year counts from the current year on.

use super::two_computers::reduce;
use super::*;

/// The user and Sam since 2021 with 25 days a year, all of them taken.
pub(super) async fn all_days_taken(dir: &Path) -> EasyHarvest {
    let (url, _) = one_hour_more(25);
    let mut app = app(dir, &url, 2021);
    app.write_facts();
    load_years(&mut app).await;
    for who in BOTH {
        assert_days(&app, who, [0.0; 4], [25; 5]);
    }
    app
}

/// The user and Sam get 27 days.
pub(super) fn raise(app: &mut EasyHarvest) {
    app.fill_profile_form();
    app.settings_form.holidays_input = "27".into();
    drop(app.update(Message::Settings(SettingsMsg::SaveProfile)));
    assert_eq!(app.settings_form.profile_error, None);
    change(app, SAM, |sam| {
        sam.vacation_days_per_year.enter(2025, 27, Some(2021));
    });
}

/// The days carried into 2022 to 2025, and the days per year that count for 2021 to 2025.
#[track_caller]
pub(super) fn assert_days(app: &EasyHarvest, who: Person, expected: [f64; 4], per_year: [u32; 5]) {
    let found = carried(app, who).map(|(days, _)| days);
    let is_right = found
        .iter()
        .zip(&expected)
        .all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(is_right, "{who:?}: {found:?} instead of {expected:?}");
    let known = app.facts_of(who).unwrap().clone().vacation_days_per_year;
    let days = [2021, 2022, 2023, 2024, 2025].map(|year| known.of_year(year));
    assert_eq!(days, per_year, "{who:?}");
}

#[tokio::test]
async fn a_raise_gives_no_days_for_past_years() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    for who in BOTH {
        assert_days(&app, who, [0.0; 4], [25, 25, 25, 25, 27]);
        let this_year = app.vacation_entitlement(who, 2025).unwrap();
        assert!((this_year - 27.0).abs() < 1e-6, "{who:?}: {this_year}");
    }
}

#[tokio::test]
async fn a_pensum_change_in_the_past_keeps_the_days_of_each_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    for who in BOTH {
        change(&mut app, who, |person| reduce(person, 2023));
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
    app.vacation.is_loaded = true;
    for who in BOTH {
        app.impersonating = match who {
            Person::Own => None,
            Person::Member(id) => Some(id),
        };
        let total = |app: &EasyHarvest| match app.vacation_summary() {
            Load::Loaded(summary) => summary.total_days,
            other => panic!("{other:?}"),
        };
        assert!((total(&app) - 25.0).abs() < 1e-6, "{who:?}");
        app.on_carryover_reset(who);
        assert_days(&app, who, [2.0, 4.0, 6.0, 8.0], [27; 5]);
        assert!((total(&app) - 33.0).abs() < 1e-6, "{who:?}");
    }
}

/// A deleted figure, and one that is typed, say nothing about the days of a year.
#[tokio::test]
async fn a_figure_changes_the_days_of_no_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = all_days_taken(dir.path()).await;
    raise(&mut app);
    type_for_both(&mut app, 2023, &typed_entry(0.0, 0.0));
    assert!(app.save_settings_or_warn() && app.save_team_or_warn());
    for who in BOTH {
        assert_days(&app, who, [0.0; 4], [25, 25, 25, 25, 27]);
        app.on_carryover_delete(who, 2023);
        assert_days(&app, who, [0.0; 4], [25, 25, 25, 25, 27]);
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
    app.settings.old_first_work_day = Date::new(2024, 1, 1);
    app.settings.old_carryover = old.clone();
    app.team_settings.members[0].old_carryover = old;
    app.import_again();
    app.write_facts();
    app
}

/// A raise and a pensum change entered late are an ordinary January.
#[tokio::test]
async fn a_year_taken_over_keeps_the_number_of_that_moment() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[]));
    let mut app = taken_over(dir.path(), &url);
    load_years(&mut app).await;
    raise(&mut app);
    for who in BOTH {
        change(&mut app, who, |person| reduce(person, 2024));
        for is_calculated in [false, true] {
            if is_calculated {
                app.on_carryover_delete(who, 2025);
            }
            let this_year = app.year_inputs(who, 2025).unwrap();
            let (into, all) = (this_year.start.vacation_days, this_year.entitlement);
            assert!((into - 25.0).abs() < 1e-6, "{who:?}: {into}");
            assert!((all - 52.0).abs() < 1e-6, "{who:?}: {all}");
        }
    }
}

/// v1.13.0 runs on another computer and adds Kim there, whose last year it calculated.
#[tokio::test]
async fn a_person_who_arrives_later_is_taken_over_with_the_number_of_that_moment() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = taken_over(dir.path(), NOBODY);
    let mut kim = app.team_settings.members[0].clone();
    kim.harvest_user_id = 10;
    kim.old_vacation_days_per_year = 30;
    app.team_settings.members.push(kim);
    app.write_facts();
    let kim = app.team_settings.member_mut(10).unwrap();
    kim.old_vacation_days_per_year = 20;
    app.write_facts();
    let last_year = app.year_inputs(Person::Member(10), 2024).unwrap();
    assert_eq!(last_year.entitlement, 30.0);
}
