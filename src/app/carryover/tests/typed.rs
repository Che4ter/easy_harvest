//! A carryover the user typed, changed or deleted, and the years that build on it.

use super::*;

/// The user and Sam since 2020 with one hour of overtime a year and their bookings loaded.
pub(super) async fn one_hour_a_year(dir: &Path) -> EasyHarvest {
    let (url, _) = one_hour_more(25);
    let mut app = app(dir, &url, 2020);
    load_years(&mut app).await;
    for who in BOTH {
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
    app
}

/// Types `days` and `hours` for `year` in the form, the second press on "Save" included.
pub(super) fn type_in_form(app: &mut EasyHarvest, year: i32, days: &str, hours: &str) {
    let form = &mut app.settings_form;
    form.carryover_year_input = year.to_string();
    form.carryover_holiday_input = days.into();
    form.carryover_overtime_input = hours.into();
    form.carryover_overwrite_confirm = Some(year);
    drop(app.update(Message::Settings(SettingsMsg::CarryoverSave)));
    assert_eq!(app.settings_form.carryover_error, None);
}

pub(super) fn delete(app: &mut EasyHarvest, who: Person, year: i32) {
    drop(app.update(match who {
        Person::Own => Message::Settings(SettingsMsg::CarryoverDelete(year)),
        Person::Member(id) => Message::Team(TeamMsg::CarryoverDelete(id, year)),
    }));
}

/// The overtime carried into 2021 to 2025.
#[track_caller]
pub(super) fn assert_years(app: &EasyHarvest, who: Person, hours: [f64; 5]) {
    let found = [2021, 2022, 2023, 2024, 2025].map(|year| into(app, who, year).1);
    let is_right = found.iter().zip(&hours).all(|(a, b)| is_same(*a, *b));
    assert!(is_right, "{who:?}: {found:?} instead of {hours:?}");
}

#[tokio::test]
async fn later_years_build_on_a_value_typed_or_changed_in_the_middle() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    for (hours, expected) in [
        ("100", [1.0, 100.0, 101.0, 102.0, 103.0]),
        ("50", [1.0, 50.0, 51.0, 52.0, 53.0]),
    ] {
        type_in_form(&mut app, 2022, "0", hours);
        assert_years(&app, Person::Own, expected);
    }
    assert_years(&app, SAM, [1.0, 2.0, 3.0, 4.0, 5.0]);
}

#[tokio::test]
async fn a_later_typed_value_stays_and_is_the_base_of_the_years_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    for (year, hours) in [(2024, "200"), (2022, "100")] {
        type_in_form(&mut app, year, "0", hours);
    }
    assert_years(&app, Person::Own, [1.0, 100.0, 101.0, 200.0, 201.0]);
}

#[tokio::test]
async fn a_deleted_value_and_the_years_after_it_are_calculated() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    type_for_both(&mut app, 2022, &typed_entry(0.0, 100.0));
    assert!(app.save_settings_or_warn() && app.save_team_or_warn());
    for who in BOTH {
        assert_years(&app, who, [1.0, 100.0, 101.0, 102.0, 103.0]);
        delete(&mut app, who, 2022);
        assert_years(&app, who, [1.0, 2.0, 3.0, 4.0, 5.0]);
    }
}

/// "Save" asks before it replaces a year of the list.
#[tokio::test]
async fn the_form_asks_before_it_replaces_a_year() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = one_hour_a_year(dir.path()).await;
    type_in_form(&mut app, 2022, "0", "100");
    for (year, question) in [
        (2022, Some("You have already entered 2022.")),
        (2023, Some("The app has calculated 2023.")),
        (2026, None),
    ] {
        let form = &mut app.settings_form;
        form.carryover_year_input = year.to_string();
        form.carryover_holiday_input = "1".into();
        form.carryover_overtime_input = "7".into();
        drop(app.update(Message::Settings(SettingsMsg::CarryoverSave)));
        let error = app.settings_form.carryover_error.take();
        let said = error
            .as_ref()
            .map(|error| error.split(" Press").next().unwrap());
        assert_eq!(said, question);
    }
}
