//! The form in Settings → Carryover: what it takes, what it refuses and when it asks.

use super::*;
use crate::app::drawn::{shown, texts_in};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::{Clock, Page, SettingsMsg};
use easy_harvest_core::state::pensum_history::ComputedCarryover;
use easy_harvest_core::time::{Date, Time, Zone};
use std::path::Path;

/// Wheatley in his settings on 23 December 2026. He works 41 hours a week since 2024.
fn wheatley(dir: &Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    let zone = Zone::utc();
    let date = Date::new(2026, 12, 23).unwrap();
    let at = zone.instant(date, Time::new(12, 0, 0).unwrap(), None);
    app.clock = Clock::Fixed(at.unwrap());
    app.now = zone.local(at.unwrap());
    app.settings.first_work_day = Date::new(2024, 1, 1);
    app.page = Page::Settings;
    let calculated = ComputedCarryover {
        vacation_days: 2.0,
        overtime_hours: 7.25,
        adopted: true,
        vacation_days_per_year: Some(25),
        calculated_with: None,
    };
    app.change_history(|history| {
        let own = entry_mut(history, Person::Own).unwrap();
        own.carryover.insert(2025, calculated.clone());
        own.carryover.insert(2026, calculated);
    })
    .unwrap();
    app.copy_pensum_to_old_fields();
    app
}

fn send(app: &mut EasyHarvest, message: SettingsMsg) {
    drop(app.update(Message::Settings(message)));
}

/// Types the three fields and presses "Save"; returns what the form says then.
fn save(app: &mut EasyHarvest, [year, vacation, overtime]: [&str; 3]) -> Option<String> {
    send(app, SettingsMsg::CarryoverYearChanged(year.into()));
    send(app, SettingsMsg::CarryoverHolidayChanged(vacation.into()));
    send(app, SettingsMsg::CarryoverOvertimeChanged(overtime.into()));
    press_save(app)
}

fn press_save(app: &mut EasyHarvest) -> Option<String> {
    send(app, SettingsMsg::CarryoverSave);
    app.settings_form.carryover_error.clone()
}

fn fields(app: &EasyHarvest) -> [&str; 3] {
    let form = &app.settings_form;
    [
        &form.carryover_year_input,
        &form.carryover_holiday_input,
        &form.carryover_overtime_input,
    ]
}

/// What the user typed for `year`: vacation days and hours of overtime.
fn typed(app: &EasyHarvest, year: i32) -> Option<(f64, f64)> {
    let typed = app.typed_before(year)?;
    Some((typed.vacation_days, typed.overtime_hours))
}

#[test]
fn days_and_hours_take_a_comma_a_point_and_a_minus() {
    assert_eq!(parse_overtime(" -4,5 "), Some(-4.5));
    assert_eq!(parse_overtime("12.5"), Some(12.5));
    assert_eq!(parse_overtime("-1000"), Some(-1000.0));
    assert_eq!(parse_vacation_days("2.5"), Some(2.5));
    assert_eq!(parse_vacation_days("0"), Some(0.0));
    assert_eq!(parse_vacation_days("100"), Some(100.0));
    for text in ["", " ", "cake", "NaN", "inf", "-inf", "1001", "-1000,5"] {
        assert_eq!(parse_overtime(text), None, "{text}");
    }
    for text in ["", " ", "cake", "NaN", "inf", "101", "-1"] {
        assert_eq!(parse_vacation_days(text), None, "{text}");
    }
}

#[test]
fn a_wrong_field_is_named_and_nothing_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let before = app.settings.carryover.clone();
    let year = "Enter a year from 2000 to 2027.";
    let (days, hours) = ("Enter the days, or 0.", "Enter the hours, or 0.");
    for (typed, text) in [
        (["1999", "0", "0"], year),
        (["2028", "0", "0"], year),
        (["", "0", "0"], year),
        (["cake", "", ""], year),
        (["2024", "", "0"], days),
        (["2024", "101", "0"], days),
        (["2024", "-1", "0"], days),
        (["2024", "0", ""], hours),
        (["2024", "0", "1001"], hours),
    ] {
        assert_eq!(save(&mut app, typed).as_deref(), Some(text), "{typed:?}");
        assert_eq!(fields(&app), typed, "to correct it");
        assert_eq!(app.settings.carryover, before);
    }
}

#[test]
fn a_new_year_is_saved_at_once_and_the_fields_are_empty_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    assert_eq!(save(&mut app, ["2027", "2,5", "-4,5"]), None);
    assert_eq!(typed(&app, 2027), Some((2.5, -4.5)));
    assert_eq!(fields(&app), [""; 3]);
}

#[test]
fn a_calculated_year_asks_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let question = "The app has calculated 2026. Press Save again to use your numbers.";
    let asked = save(&mut app, ["2026", "3", "12.5"]);
    assert_eq!(asked.as_deref(), Some(question));
    assert_eq!(typed(&app, 2026), None);
    // Another year asks for itself.
    let asked = save(&mut app, ["2025", "3", "12.5"]);
    assert_eq!(asked.as_deref(), Some(&*question.replace("2026", "2025")));
    assert_eq!(press_save(&mut app), None);
    assert_eq!(typed(&app, 2025), Some((3.0, 12.5)));
}

#[test]
fn edit_fills_the_form_and_saves_without_a_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let third = 1.0 / 3.0;
    let brought = BroughtAlong {
        year: 2026,
        vacation_days: third,
        overtime_hours: -4.5,
    };
    drop(app.save_typed_carryover(&brought).unwrap());
    app.settings_form.carryover_error = Some("Enter the days, or 0.".into());
    send(&mut app, SettingsMsg::CarryoverEdit(2026));
    assert_eq!(fields(&app), ["2026", "0.3333", "-4.5"]);
    assert_eq!(app.settings_form.carryover_error, None);
    send(
        &mut app,
        SettingsMsg::CarryoverOvertimeChanged("12.5".into()),
    );
    assert_eq!(press_save(&mut app), None);
    assert_eq!(typed(&app, 2026), Some((third, 12.5)), "all digits stay");

    // Typed by hand, the year may be a slip.
    let asked = save(&mut app, ["2026", "4", "0"]);
    let question = "You have already entered 2026. Press Save again to replace it.";
    assert_eq!(asked.as_deref(), Some(question));
    assert_eq!(typed(&app, 2026), Some((third, 12.5)));
    assert_eq!(press_save(&mut app), None);
    assert_eq!(typed(&app, 2026), Some((4.0, 0.0)));
}

#[tokio::test]
async fn the_card_marks_typed_rows_and_only_they_have_an_edit_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let count = |texts: &[String], wanted: &str| texts.iter().filter(|t| *t == wanted).count();
    let edits = count(&shown(&app).await, "Edit");
    assert_eq!(count(&shown(&app).await, "entered by you"), 0);
    let brought = BroughtAlong {
        year: 2026,
        vacation_days: 3.0,
        overtime_hours: 12.5,
    };
    drop(app.save_typed_carryover(&brought).unwrap());
    let texts = shown(&app).await;
    assert_eq!(count(&texts, "entered by you"), 1);
    assert_eq!(count(&texts, "Edit"), edits + 1);
    for wanted in [
        "What a year leaves goes into the next one. The app calculates it. \
         Do you have an official figure? Enter it here, then it counts.",
        "Year",
        "Vacation days",
        "Overtime (hours)",
        "3.00d (24.6h)",
    ] {
        assert!(count(&texts, wanted) >= 1, "{wanted}: {texts:?}");
    }
}

/// Long figures in the narrowest window, beside "Edit" and "×".
#[tokio::test]
async fn no_text_of_a_typed_row_covers_another_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let brought = BroughtAlong {
        year: 2026,
        vacation_days: 12.5,
        overtime_hours: -104.5,
    };
    drop(app.save_typed_carryover(&brought).unwrap());
    let texts = texts_in(app.view(iced::window::Id::unique()), 480.0).await;
    let row = texts
        .iter()
        .find(|(text, _)| text == "2025 → 2026")
        .unwrap();
    let in_row: Vec<_> = texts
        .iter()
        .filter(|(_, at)| (at.center_y() - row.1.center_y()).abs() < 20.0)
        .collect();
    let named = |wanted: &str| in_row.iter().any(|(text, _)| text == wanted);
    for wanted in [
        "12.50d (102.5h)",
        "-104.5h",
        "entered by you",
        "Edit",
        "\u{d7}",
    ] {
        assert!(named(wanted), "{wanted}: {in_row:?}");
    }
    for (n, (text, at)) in in_row.iter().enumerate() {
        for (other, there) in &in_row[n + 1..] {
            assert!(!at.intersects(there), "{text} and {other}");
        }
    }
}
