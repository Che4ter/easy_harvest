//! A carryover the user typed, changed or deleted, and the years that build on it.

use super::*;

/// The user and Sam since 2020 with one hour of overtime a year, all years calculated.
pub(super) async fn one_hour_a_year(dir: &Path) -> EasyHarvest {
    let full_time = Pensum::constant(pct(100.0));
    let (url, _) =
        stub(move |request, _| entry_list(&worked(&full_time, asked(request).1, 1.0, 25)));
    let mut app = app(dir, &url, 2020);
    for who in BOTH {
        calculate(&mut app, who).await;
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
    app
}

/// What the form for a carryover does, the second press on "Save" included.
fn type_own(app: &mut EasyHarvest, year: i32, hours: &str) -> Task<Message> {
    let form = &mut app.settings_form;
    form.carryover_year_input = year.to_string();
    form.carryover_holiday_input = "0".into();
    form.carryover_overtime_input = hours.into();
    form.carryover_overwrite_confirm = Some(year);
    let task = app.update(Message::Settings(SettingsMsg::CarryoverSave));
    assert_eq!(app.settings_form.carryover_error, None);
    task
}

fn delete(app: &mut EasyHarvest, who: Person, year: i32) -> Task<Message> {
    app.update(match who {
        Person::Own => Message::Settings(SettingsMsg::CarryoverDelete(year)),
        Person::Member(id) => Message::Team(TeamMsg::CarryoverDelete(id, year)),
    })
}

/// The overtime carried into 2021 to 2025, and nothing is outdated.
#[track_caller]
pub(super) fn assert_years(app: &EasyHarvest, who: Person, hours: [f64; 5]) {
    let found = [2021, 2022, 2023, 2024, 2025]
        .map(|year| app.year_inputs(who, year).unwrap().carried.overtime_hours);
    let is_right = found.iter().zip(&hours).all(|(a, b)| (a - b).abs() < 1e-6);
    assert!(is_right, "{who:?}: {found:?} instead of {hours:?}");
    assert_eq!(outdated_from(app, who), None, "{who:?}");
}

#[tokio::test]
async fn later_years_build_on_a_value_typed_or_changed_in_the_middle() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    for (hours, expected) in [
        ("100", [1.0, 100.0, 101.0, 102.0, 103.0]),
        ("50", [1.0, 50.0, 51.0, 52.0, 53.0]),
    ] {
        let job = type_own(&mut app, 2022, hours);
        assert!(app.is_carryover_updating(Person::Own));
        finish(&mut app, job).await;
        assert_years(&app, Person::Own, expected);
    }
    assert_years(&app, SAM, [1.0, 2.0, 3.0, 4.0, 5.0]);
}

#[tokio::test]
async fn a_later_typed_value_stays_and_is_the_base_of_the_years_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    for (year, hours) in [(2024, "200"), (2022, "100")] {
        let job = type_own(&mut app, year, hours);
        finish(&mut app, job).await;
    }
    assert_years(&app, Person::Own, [1.0, 100.0, 101.0, 200.0, 201.0]);
}

/// The answer on its way was calculated without the typed value.
#[tokio::test]
async fn a_value_typed_while_a_job_runs_replaces_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    change(&mut app, Person::Own, |person| person.carryover.clear());
    let first = app.start_carryover_job(Person::Own);
    let second = type_own(&mut app, 2022, "100");
    assert!(messages(first).await.is_empty(), "its requests are stopped");
    finish(&mut app, second).await;
    assert_years(&app, Person::Own, [1.0, 100.0, 101.0, 102.0, 103.0]);
}

#[tokio::test]
async fn a_deleted_value_and_the_years_after_it_are_calculated_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    let job = type_own(&mut app, 2022, "100");
    finish(&mut app, job).await;
    let sam = &mut app.team_settings.members[0].carryover;
    let typed = YearCarryover {
        overtime_hours: 100.0,
        is_user_defined: true,
        ..Default::default()
    };
    sam.insert(2022, typed);
    let job = app.on_carryover_reset(SAM);
    finish(&mut app, job).await;
    for who in BOTH {
        assert_years(&app, who, [1.0, 100.0, 101.0, 102.0, 103.0]);
        let job = delete(&mut app, who, 2022);
        finish(&mut app, job).await;
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);

        // A computed one the same way.
        change(&mut app, who, |person| {
            for (year, hours) in [(2023, 500.0), (2024, 501.0), (2025, 502.0)] {
                person.carryover.insert(year, adopted(0.0, hours));
            }
        });
        let job = delete(&mut app, who, 2023);
        finish(&mut app, job).await;
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
}
