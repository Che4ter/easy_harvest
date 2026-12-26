//! The form in Settings → Carryover: what it takes, what it refuses and when it asks.

use super::*;
use crate::app::drawn::{Drawn, draw, drawn_on, place, shown};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::pensum::entry_mut;
use crate::app::{Clock, Page, SettingsMsg};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::{Date, Time, Zone};
use iced::Rectangle;
use std::path::Path;

/// Wheatley in his settings on 23 December 2026. He works 41 hours a week since 2024.
fn wheatley(dir: &Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    let zone = Zone::utc();
    let date = Date::new(2026, 12, 23).unwrap();
    let at = zone.instant(date, Time::new(12, 0, 0).unwrap(), None);
    app.clock = Clock::Fixed(at.unwrap());
    app.now = zone.local(at.unwrap());
    app.own_mut().first_work_day = Date::new(2024, 1, 1);
    app.page = Page::Settings;
    let calculated = Figure {
        origin: FigureOrigin::Imported,
        vacation: CarriedVacation::Days(2.0),
        overtime_hours: 7.25,
    };
    app.write_facts_with(|history| {
        let own = entry_mut(history, Person::Own).unwrap();
        own.figures.insert(2025, calculated);
        own.figures.insert(2026, calculated);
    })
    .unwrap();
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
    assert_eq!(parse_overtime("\u{2212}1'000"), Some(-1000.0));
    assert_eq!(parse_vacation_days("2.5"), Some(2.5));
    assert_eq!(parse_vacation_days("0"), Some(0.0));
    assert_eq!(parse_vacation_days("100"), Some(100.0));
    assert_eq!(parse_vacation_days("-2,5"), Some(-2.5));
    assert_eq!(parse_vacation_days("-100"), Some(-100.0));
    for text in ["", " ", "cake", "NaN", "inf", "-inf", "1001", "-1000,5"] {
        assert_eq!(parse_overtime(text), None, "{text}");
    }
    for text in ["", " ", "cake", "NaN", "inf", "101", "-100.5"] {
        assert_eq!(parse_vacation_days(text), None, "{text}");
    }
}

#[test]
fn a_wrong_field_is_named_and_nothing_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let before = app.facts_of(Person::Own).cloned();
    let year = "Enter a year from 2000 to 2027.";
    let (days, hours) = ("Enter the days, or 0.", "Enter the hours, or 0.");
    let (days_range, hours_range) = ("Enter -100 to 100 days.", "Enter -1000 to 1000 hours.");
    for (typed, text) in [
        (["1999", "0", "0"], year),
        (["2028", "0", "0"], year),
        (["", "0", "0"], year),
        (["cake", "", ""], year),
        (["2024", "", "0"], days),
        (["2024", "cake", "0"], days),
        (["2024", "101", "0"], days_range),
        (["2024", "-101", "0"], days_range),
        (["2024", "0", ""], hours),
        (["2024", "0", "1001"], hours_range),
        (["2024", "0", "-1000,5"], hours_range),
    ] {
        assert_eq!(save(&mut app, typed).as_deref(), Some(text), "{typed:?}");
        assert_eq!(fields(&app), typed, "to correct it");
        assert_eq!(app.facts_of(Person::Own).cloned(), before);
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

/// Enter pressed twice: the second time the saved form is empty.
#[test]
fn an_empty_form_says_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    assert_eq!(save(&mut app, ["2027", "2,5", "-4,5"]), None);
    assert_eq!(press_save(&mut app), None);
    assert_eq!(typed(&app, 2027), Some((2.5, -4.5)));
}

/// v1.13.0 took negative vacation, in hours.
#[test]
fn days_owed_in_an_entry_of_an_older_version_can_be_edited() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let entry = YearCarryover {
        holiday_hours: -16.4,
        overtime_hours: 7.25,
        is_user_defined: true,
        ..Default::default()
    };
    app.put_old_figure(Person::Own, 2026, entry);
    app.save_settings().unwrap();
    send(&mut app, SettingsMsg::CarryoverEdit(2026));
    assert_eq!(fields(&app), ["2026", "-2", "7.25"]);
    let hours = SettingsMsg::CarryoverOvertimeChanged("8".into());
    send(&mut app, hours);
    assert_eq!(press_save(&mut app), None);
    assert_eq!(typed(&app, 2026), Some((-2.0, 8.0)));
}

#[tokio::test]
async fn days_owed_are_red() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let sam: TeamMember = serde_json::from_value(serde_json::json!({
        "harvest_user_id": 9,
        "display_name": "GLaDOS",
        "total_holiday_days_per_year": 25,
        "carryover": {
            "2025": { "holiday_hours": 8.2, "overtime_hours": 1.0, "is_user_defined": true },
            "2026": { "holiday_hours": -24.6, "overtime_hours": 1.0, "is_user_defined": true },
        },
    }))
    .unwrap();
    app.settings.team_lead_mode = true;
    app.team_settings.members.push(sam);
    app.write_facts();
    for (year, vacation_days) in [(2026, -2.0), (2025, 4.0)] {
        let brought = BroughtAlong {
            year,
            vacation_days,
            overtime_hours: 0.0,
        };
        app.save_typed_carryover(&brought).unwrap();
    }
    let page = app.view(iced::window::Id::unique());
    let (texts, picture) = drawn_on(page, iced::Size::new(520.0, 3000.0)).await;
    for (text, is_red) in [
        ("-2.00d (-16.40h)", true),
        ("4.00d (32.80h)", false),
        ("-3.00d (-24.60h) vac", true),
        ("1.00d (8.20h) vac", false),
    ] {
        let at = place(&texts, text).snap().unwrap();
        let [x, y, width, height] =
            [at.x, at.y, at.width, at.height].map(|n| usize::try_from(n).unwrap());
        let rows = picture.iter().skip(y).take(height);
        let mut pixels = rows.flat_map(|row| row.iter().skip(x).take(width));
        let found = pixels.any(|[red, green, _]| *red > 180 && *green < 120);
        assert_eq!(found, is_red, "{text}");
    }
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
    app.save_typed_carryover(&brought).unwrap();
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
    app.save_typed_carryover(&brought).unwrap();
    let texts = shown(&app).await;
    assert_eq!(count(&texts, "entered by you"), 1);
    assert_eq!(count(&texts, "Edit"), edits + 1);
    for wanted in [
        "What a year leaves goes into the next one. The app calculates it. \
         Do you have an official figure? Enter it here, then it counts.",
        "Year",
        "Vacation days",
        "Overtime (hours)",
        "3.00d (24.60h)",
    ] {
        assert!(count(&texts, wanted) >= 1, "{wanted}: {texts:?}");
    }
}

/// The card at `width`, with years that are typed, large and calculated.
async fn card_at(width: f32) -> (EasyHarvest, tempfile::TempDir, Drawn) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    for (year, vacation_days, overtime_hours) in [
        (2026, -12.5, -104.5),
        (2025, -100.0, -1000.0),
        (2022, 3.0, 12.5),
    ] {
        let brought = BroughtAlong {
            year,
            vacation_days,
            overtime_hours,
        };
        app.save_typed_carryover(&brought).unwrap();
    }
    let view = app.view(iced::window::Id::unique());
    let drawn = draw(view, iced::Size::new(width, 720.0)).await;
    (app, dir, drawn)
}

/// What stands beside the year of a row, which is `year` with the one before it.
fn row_of(texts: &[(String, Rectangle)], year: i32) -> Vec<(String, Rectangle)> {
    let chip = format!("{} → {year}", year - 1);
    let middle = texts.iter().find(|(text, _)| *text == chip).unwrap().1;
    let near = |at: &Rectangle| (at.center_y() - middle.center_y()).abs() < 28.0;
    texts.iter().filter(|(_, at)| near(at)).cloned().collect()
}

/// Whether large figures have room beside each other depends on the font: both ways are right.
#[tokio::test]
async fn the_rows_of_the_card_have_the_same_columns() {
    for width in [520.0, 480.0] {
        let (_, _dir, drawn) = card_at(width).await;
        let rows = [2026, 2025, 2024, 2022].map(|year| row_of(&drawn.texts, year));
        let chips = ["2025 → 2026", "2024 → 2025", "2023 → 2024", "2021 → 2022"];
        let first_value = place(&rows[0], "Vacation");
        let same = |a: f32, b: f32| (a - b).abs() < 0.5;
        let (first_edit, first_delete) = (place(&rows[0], "Edit"), place(&rows[0], "\u{d7}"));
        let first_overtime = place(&rows[2], "Overtime");
        // The page has other buttons with this label.
        let is_first = |button: &Rectangle| button.contains(first_edit.center());
        let edit_button = drawn.buttons("Edit").into_iter().find(is_first).unwrap();
        for ((row, chip), is_typed) in rows.iter().zip(chips).zip([true, true, false, true]) {
            let chip = place(row, chip);
            for button in ["Edit", "\u{d7}"] {
                let has_button = row.iter().any(|(text, _)| text == button);
                assert_eq!(has_button, is_typed, "{width}: {row:?}");
            }
            if is_typed {
                let delete = place(row, "\u{d7}");
                assert!(same(delete.x, first_delete.x), "{width}: {row:?}");
                assert!(same(delete.center_y(), chip.center_y()), "{width}: {row:?}");
                let edit = place(row, "Edit");
                assert!(same(edit.x, first_edit.x), "{width}: {row:?}");
                assert!(same(edit.center_y(), delete.center_y()), "{width}");
                assert!(same(edit.height, delete.height), "the same size of text");
                let note = place(row, "entered by you");
                assert!(same(note.x, place(row, "Vacation").x), "{width}: {row:?}");
            }
            let (vacation, overtime) = (place(row, "Vacation"), place(row, "Overtime"));
            assert!(same(vacation.x, first_value.x), "{width}: {row:?}");
            let is_beside = same(vacation.y, overtime.y);
            // At 520 px the hundred hours of 2026 take the second line too.
            let large = [
                ["-100.00d (-820.00h)", "-1000.00h"],
                ["-12.50d (-102.50h)", "-104.50h"],
            ];
            let large = large
                .into_iter()
                .find(|[_, hours]| row.iter().any(|(text, _)| text == hours));
            let has_large_figures = large.is_some();
            assert!(is_beside || same(vacation.x, overtime.x), "{row:?}");
            if !has_large_figures {
                assert_eq!(is_beside, width > 500.0, "{width}: {row:?}");
                assert!(same(overtime.x, first_overtime.x), "{width}: {row:?}");
            }
            if let Some(figures) = large
                && !is_beside
            {
                let [days, hours] = figures.map(|text| place(row, text));
                assert!(same(days.x, hours.x), "{width}: {row:?}");
            }
            for (n, (text, at)) in row.iter().enumerate() {
                assert!(at.height < 20.0, "{width}: {text} is on two lines");
                for (other, there) in &row[n + 1..] {
                    assert!(!at.intersects(there), "{width}: {text} and {other}");
                }
                let is_value = at.x > chip.x + chip.width && text != "Edit" && text != "\u{d7}";
                assert!(
                    !is_value || at.x + at.width <= edit_button.x,
                    "{width}: {text} reaches the button"
                );
            }
        }
    }
}

#[test]
fn a_change_of_the_data_folder_empties_the_form_and_the_new_folder_keeps_its_figures() {
    let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut theirs = wheatley(new.path());
    theirs.save_settings_or_warn();
    // Over a calculated year the second press saves.
    save(&mut theirs, ["2025", "7", "8"]);
    assert_eq!(press_save(&mut theirs), None);
    let mut app = wheatley(old.path());
    save(&mut app, ["2025", "3", "1"]);
    assert_eq!(press_save(&mut app), None);
    send(&mut app, SettingsMsg::CarryoverEdit(2025));
    let new = new.path().display().to_string();
    send(&mut app, SettingsMsg::DataDirChanged(new.clone()));
    send(&mut app, SettingsMsg::SaveDataDir);
    assert_eq!(typed(&app, 2025), Some((7.0, 8.0)));
    assert_eq!(press_save(&mut app), None);
    assert_eq!(typed(&app, 2025), Some((7.0, 8.0)));
    assert_eq!(fields(&app), ["", "", ""]);

    // Nothing that the form said or asked about the old folder stays.
    assert!(save(&mut app, ["2025", "cake", "1"]).is_some());
    let old = old.path().display().to_string();
    send(&mut app, SettingsMsg::DataDirChanged(old));
    send(&mut app, SettingsMsg::SaveDataDir);
    assert_eq!(app.settings_form.carryover_error, None);
    assert!(save(&mut app, ["2025", "4", "2"]).is_some());
    assert!(app.settings_form.carryover_overwrite_confirm.is_some());
    send(&mut app, SettingsMsg::DataDirChanged(new));
    send(&mut app, SettingsMsg::SaveDataDir);
    assert_eq!(app.settings_form.carryover_overwrite_confirm, None);
}

/// An older version has left hours. What the user types is in days.
#[test]
fn a_figure_typed_over_one_in_hours_is_kept_in_days() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = wheatley(dir.path());
    let in_hours = Figure {
        origin: FigureOrigin::Typed,
        vacation: CarriedVacation::Hours(16.4),
        overtime_hours: 3.0,
    };
    let entered = app.change_facts(Person::Own, |own| {
        own.figures.insert(2025, in_hours);
    });
    entered.unwrap();
    assert_eq!(typed(&app, 2025), Some((2.0, 3.0)));
    save(&mut app, ["2025", "2,5", "3"]);
    // It asks first, because there is one.
    assert_eq!(press_save(&mut app), None);
    let file = std::fs::read(dir.path().join("employment.json")).unwrap();
    let file: serde_json::Value = serde_json::from_slice(&file).unwrap();
    let figure = &file["own"]["figures"]["2025"];
    let expected = serde_json::json!({
        "origin": "typed", "vacation_days": 2.5, "overtime_hours": 3.0
    });
    assert_eq!(*figure, expected);
}
