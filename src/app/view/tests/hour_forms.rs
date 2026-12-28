//! What each field for hours takes. No field takes less than it did.

use crate::app::budget_form::BudgetForm;
use crate::app::carryover_form::typed_overtime;
use crate::app::entries::entry_hours;
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::settings::SavedFigures;
use crate::app::setup::WorkFields;
use crate::app::{ExtraVacationMsg, Message, OvertimeAdjustmentForm, Person, SettingsFormState};
use easy_harvest_core::time::Date;

/// A field for hours: what it takes with which value, and what it refuses.
struct Field {
    name: &'static str,
    read: fn(&str) -> Option<f64>,
    takes: &'static [(&'static str, f64)],
    refuses: &'static [&'static str],
}

fn entry_field(text: &str) -> Option<f64> {
    entry_hours(text, false).ok().flatten()
}

fn budget_field(text: &str) -> Option<f64> {
    let form = BudgetForm {
        name_input: "Cake".into(),
        budget_hours_input: text.into(),
        selected_projects: vec![(10, "Alpha".into(), "C".into())],
        ..BudgetForm::default()
    };
    form.validate().ok().map(|budget| budget.budget_hours)
}

fn week_field(text: &str) -> Option<f64> {
    let form = SettingsFormState {
        weekly_hours_input: text.into(),
        holidays_input: "25".into(),
        ..SettingsFormState::default()
    };
    form.validate_profile(SavedFigures::default())
        .ok()
        .map(|profile| profile.weekly_hours)
}

fn adjustment_field(text: &str) -> Option<f64> {
    let form = OvertimeAdjustmentForm {
        date_input: "15.01.2025".into(),
        hours_input: text.into(),
        reason_input: "Cake break".into(),
        error: None,
    };
    form.validate(2025).ok().map(|adjustment| adjustment.hours)
}

fn overtime_field(text: &str) -> Option<f64> {
    typed_overtime(text).ok()
}

fn setup_week_field(text: &str) -> Option<f64> {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.setup.work_fields = WorkFields::Open;
    app.setup.week_input = text.into();
    app.setup.pensum_input = "100".into();
    app.setup.days_input = "25".into();
    app.work().ok().map(|work| work.week)
}

/// What every field takes.
const PLAIN: [(&str, f64); 4] = [("8", 8.0), ("2.5", 2.5), ("2,5", 2.5), ("1e1", 10.0)];
/// What every field refuses.
const NONE: [&str; 5] = ["", "cake", "nan", "inf", "8h"];

/// Every entry of `takes` and `refuses` is how the field reads it today. A change may only move
/// an entry from `refuses` to `takes`, unless a plan sets a limit: 2026-12-28-booking-faults.md.
const FIELDS: [Field; 6] = [
    Field {
        name: "hours of an entry, and of a template when it is booked",
        read: entry_field,
        takes: &[
            (" 2.5 ", 2.5),
            ("2:30", 2.5),
            (" 1:30 ", 1.5),
            ("0:45", 0.75),
            ("1,5:30", 2.0),
            ("1'000", 1000.0),
            ("1\u{a0}000,5", 1000.5),
        ],
        refuses: &["0", "0:00", "-2", "1:60", "1 :30", "\u{2212}4.5"],
    },
    Field {
        name: "hours of a budget",
        read: budget_field,
        takes: &[(" 2.5 ", 2.5), ("1'000", 1000.0), ("1\u{a0}000,5", 1000.5)],
        refuses: &["0", "-2", "2:30", "\u{2212}4.5"],
    },
    Field {
        name: "weekly hours in the settings",
        read: week_field,
        takes: &[(" 2.5 ", 2.5), ("60", 60.0)],
        refuses: &["0", "0.5", "-2", "61", "2:30", "1'000", "\u{2212}4.5"],
    },
    Field {
        name: "hours of an adjustment, own and of a member",
        read: adjustment_field,
        takes: &[
            ("-2", -2.0),
            (" 2.5 ", 2.5),
            ("1'000", 1000.0),
            ("\u{2212}4.5", -4.5),
            ("\u{2013}4,5", -4.5),
        ],
        refuses: &["0", "2:30", "1001", "-1001"],
    },
    Field {
        name: "overtime of a carryover, and on the page of the start day",
        read: overtime_field,
        takes: &[
            ("0", 0.0),
            ("-2", -2.0),
            (" 2.5 ", 2.5),
            ("1'000", 1000.0),
            ("\u{2212}4.5", -4.5),
        ],
        refuses: &["2:30", "1001"],
    },
    Field {
        name: "weekly hours in the setup",
        read: setup_week_field,
        takes: &[(" 2.5 ", 2.5), ("60", 60.0)],
        refuses: &["0", "0.5", "-2", "61", "2:30", "1'000", "\u{2212}4.5"],
    },
];

#[test]
fn each_field_for_hours_takes_what_it_took() {
    let mut wrong = Vec::new();
    for field in &FIELDS {
        for &(text, value) in PLAIN.iter().chain(field.takes) {
            let read = (field.read)(text);
            if read.is_none_or(|read| (read - value).abs() > 1e-9) {
                wrong.push(format!("{}: {text:?} is {read:?}, not {value}", field.name));
            }
        }
        for &text in NONE.iter().chain(field.refuses) {
            if let Some(read) = (field.read)(text) {
                wrong.push(format!("{}: {text:?} is taken as {read}", field.name));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Days are typed like hours: with spaces around, and as Excel writes them.
#[test]
fn days_are_taken_with_spaces_and_from_excel() {
    let profile = SettingsFormState {
        weekly_hours_input: "41".into(),
        holidays_input: " 25 ".into(),
        ..SettingsFormState::default()
    };
    let days = profile
        .validate_profile(SavedFigures::default())
        .map(|profile| profile.holidays);
    assert_eq!(days.ok(), Some(25));

    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.own_mut().first_work_day = Date::new(2025, 1, 1);
    for (typed, saved) in [("\u{2212}2,5", Some(-2.5)), ("1'000", None)] {
        for msg in [
            ExtraVacationMsg::Open(Person::Own),
            ExtraVacationMsg::DaysChanged(typed.into()),
            ExtraVacationMsg::NoteChanged("Cake".into()),
            ExtraVacationMsg::Save,
        ] {
            drop(app.update(Message::ExtraVacation(msg)));
        }
        let list = app.extra_vacation(Person::Own).unwrap().of_year(2025);
        assert_eq!(list.last().map(|entry| entry.days), Some(-2.5), "{typed}");
        let form = app.extra_vacation_form(Person::Own);
        let error = form.and_then(|form| form.error.clone());
        let is_too_many = error
            .as_ref()
            .is_some_and(|e| e.contains("between -100 and 100"));
        assert_eq!(is_too_many, saved.is_none(), "{typed}: {error:?}");
    }
}
