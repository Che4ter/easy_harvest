//! The form in which each place shows hours, and what each field for hours takes. People compare
//! the figures with a report outside of the app, which shows both forms, so no place changes its
//! form, and no field takes less than it did.

use super::projects::{budget, manual_budget};
use crate::app::budget_form::BudgetForm;
use crate::app::carryover_form::typed_overtime;
use crate::app::drawn::shown;
use crate::app::entries::entry_hours;
use crate::app::harvest_stub::{
    NOBODY, answer_to, connected, entry, entry_json, entry_list, run, stub,
};
use crate::app::setup::{Balance, Work};
use crate::app::team::TeamMemberStats;
use crate::app::tests::{team_member, zero_holiday_stats};
use crate::app::{
    AccountRequest, BillableMsg, BookingsMsg, EasyHarvest, EntryMsg, ExtraVacationMsg, Message,
    NavMsg, OvertimeAdjustmentForm, Page, PensumMsg, Person, SettingsFormState, StatsMsg,
    VacationMsg, WorkDayMsg,
};
use easy_harvest_core::budget_split::{PersonSplit, Segment};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::state::templates::EntryTemplate;
use easy_harvest_core::stats::{MonthSummary, PeriodStats, YearBalance};
use easy_harvest_core::time::Date;
use easy_harvest_core::unsubmitted::UnsubmittedWeek;

/// 7:45, or 7.75 in decimals.
const BOOKED: f64 = 7.75;

/// What `app` shows lacks of `wanted`; a wanted text is a part of one that is shown.
async fn missing(app: &EasyHarvest, place: &str, wanted: &[&str]) -> Vec<String> {
    let texts = shown(app).await;
    lacking(place, &texts, wanted)
}

fn lacking(place: &str, texts: &[String], wanted: &[&str]) -> Vec<String> {
    let absent = |part: &&&str| !texts.iter().any(|text| text.contains(**part));
    let absent = wanted.iter().filter(absent);
    absent
        .map(|part| format!("{place}: no {part:?} in {texts:?}"))
        .collect()
}

fn open(app: &mut EasyHarvest, page: Page) {
    drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
}

fn booked() -> Vec<crate::app::TimeEntry> {
    vec![entry(1, "2025-01-15", BOOKED, 1, false)]
}

async fn day_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.settings.total_weekly_hours = 41.0;
    app.project_tracking.managed = vec![budget(10, 10.25, false)];
    open(&mut app, Page::Day);
    let answer = crate::app::harvest_stub::entry_msg(EntryMsg::Loaded(Ok(booked())));
    let answer = answer_to(&app, AccountRequest::Day, answer);
    drop(app.update(answer));
    let mut wrong = missing(&app, "day", &["7:45", "7:45 booked"]).await;
    for msg in [
        WorkDayMsg::Start,
        WorkDayMsg::EditStart,
        WorkDayMsg::StartInputChanged("03:00".into()),
        WorkDayMsg::EditSave,
    ] {
        drop(app.update(Message::WorkDay(msg)));
    }
    let wanted = ["9:00 worked", "1:15 to book"];
    wrong.extend(missing(&app, "day, working", &wanted).await);
    for msg in [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged("2".into()),
    ] {
        drop(app.update(crate::app::harvest_stub::entry_msg(msg)));
    }
    let wanted = ["29:45 left of 40:00", "Fill 1:15"];
    wrong.extend(missing(&app, "day, entry form", &wanted).await);
    drop(app.update(crate::app::harvest_stub::entry_msg(EntryMsg::Edit(1))));
    let field = app.entry_form.as_ref().map(|form| form.hours_input.clone());
    if field.as_deref() != Some("7:45") {
        wrong.push(format!("the field of an entry that is edited: {field:?}"));
    }
    wrong
}

async fn bookings_page(dir: &std::path::Path) -> Vec<String> {
    let json = entry_json(1, "2025-01-15", BOOKED, 1, false);
    let (url, _) = stub(move |_, _| entry_list(std::slice::from_ref(&json)));
    let mut app = connected(dir, &url);
    app.page = Page::Bookings;
    run(&mut app, Message::Bookings(BookingsMsg::ProjectChosen(10))).await;
    missing(&app, "bookings", &["7:45"]).await
}

async fn projects_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.project_tracking.managed = vec![budget(17, 10.25, false)];
    manual_budget(&mut app);
    open(&mut app, Page::ProjectTracking);
    let entries = crate::app::ProjectTrackingMsg::EntriesLoaded(Ok(booked()));
    let answer = Message::ProjectTracking(entries);
    let answer = answer_to(&app, AccountRequest::Projects, answer);
    drop(app.update(answer));
    app.project_tracking.managed = vec![budget(17, 10.25, false)];
    let segments = vec![Segment {
        user_id: Some(11),
        label: "Chell".into(),
        hours: 6.0,
    }];
    let split = PersonSplit {
        segments,
        approximate: false,
    };
    let answer = crate::app::ProjectTrackingMsg::SplitLoaded(17, Ok(split));
    drop(app.update(Message::ProjectTracking(answer)));
    let wanted = [
        "Chell 6:00",
        "7:45 of 50:00 used",
        "42:15 remaining",
        "10:15 / 40:00",
        "29:45 remaining",
    ];
    missing(&app, "projects", &wanted).await
}

async fn billable_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    open(&mut app, Page::Billable);
    let mut entries = booked();
    entries[0].billable = true;
    let answer = Message::Billable(BillableMsg::EntriesLoaded(Ok(entries)));
    let answer = answer_to(&app, AccountRequest::Billable, answer);
    drop(app.update(answer));
    let wanted = ["7:45", "(7.8h)", "7:45 / 7:45"];
    missing(&app, "billable", &wanted).await
}

async fn overtime_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    let day = Date::new(2025, 1, 2).unwrap();
    app.overtime_adjustments
        .add(day, -3.25, "Cake break".into());
    open(&mut app, Page::Stats);
    let balance = YearBalance {
        period: PeriodStats {
            total_hours: BOOKED,
            expected_hours: 8.2,
            balance_hours: -0.45,
            working_days_expected: 1,
            days_with_entries: 1,
        },
        carryover_hours: 12.5,
        manual_adjustments_hours: -3.25,
        total_balance: 8.8,
    };
    let month = MonthSummary {
        month: 1,
        total_hours: 90.5,
        expected_hours: 82.0,
        balance_hours: 8.5,
    };
    let answer = Message::Stats(StatsMsg::Loaded(Ok((balance, vec![month]))));
    let answer = answer_to(&app, AccountRequest::Overtime, answer);
    drop(app.update(answer));
    let wanted = [
        "7.75h", "8.20h", "-0.45h", "+12.50h", "-3.25h", "+8.80h", "90.50h", "82.00h", "+8.50h",
        "+17.75h",
    ];
    missing(&app, "overtime", &wanted).await
}

async fn vacation_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.settings.total_weekly_hours = 41.0;
    app.settings.total_holiday_days_per_year = 25;
    app.settings.holiday_task_ids = vec![1];
    open(&mut app, Page::Vacation);
    let entries = vec![entry(1, "2025-01-02", BOOKED, 1, false)];
    let answer = Message::Vacation(VacationMsg::EntriesLoaded(Ok(entries)));
    let answer = answer_to(&app, AccountRequest::Vacation, answer);
    drop(app.update(answer));
    for msg in [
        VacationMsg::ShowForm,
        VacationMsg::FromChanged("20.01.2025".into()),
    ] {
        drop(app.update(Message::Vacation(msg)));
    }
    let wanted = [
        "(7.75h)",
        "0.95 days  (7.75h)",
        "(197.25h)",
        "25.00 days total entitlement  (205.00h)",
        "(8.20h)",
        "Books 1.00 days (8.20h) in 1 entry.",
    ];
    missing(&app, "vacation", &wanted).await
}

async fn settings_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.settings.total_weekly_hours = 41.0;
    app.settings.team_lead_mode = true;
    app.settings.total_holiday_days_per_year = 25;
    let mut member = team_member(9, "Wheatley");
    let carryover = YearCarryover {
        holiday_hours: 12.4,
        overtime_hours: 12.46,
        ..Default::default()
    };
    member.carryover.insert(2025, carryover.clone());
    let day = Date::new(2025, 1, 2).unwrap();
    member
        .overtime_adjustments
        .add(day, -3.25, "Cake break".into());
    app.team_settings.members.push(member);
    app.settings.carryover.insert(2025, carryover);
    app.templates.entries = vec![EntryTemplate {
        label: "Turret QA".into(),
        project_id: 10,
        task_id: 1,
        hours: "1:30".into(),
        notes: String::new(),
    }];
    app.reload_history();
    open(&mut app, Page::Settings);
    for msg in [
        PensumMsg::AddOpen(Person::Own),
        PensumMsg::DateChanged("01.02.2025".into()),
        PensumMsg::PercentageChanged("75".into()),
    ] {
        drop(app.update(Message::Pensum(msg)));
    }
    let wanted = [
        "8:12/day · 41:00/week · 26.5 vacation days",
        "1:30h",
        "(8.2h)",
        "8.2 h/day",
        "you work 6.2 h per day instead of 8.2 h",
        "+12.46h",
        "(12.4h)",
        "+12.46h OT",
        "-3.25h",
    ];
    missing(&app, "settings", &wanted).await
}

async fn team_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.settings.team_lead_mode = true;
    app.team_settings.members.push(team_member(9, "Wheatley"));
    app.page = Page::Team;
    let balance = YearBalance {
        total_balance: 16.8,
        ..crate::app::tests::zero_balance()
    };
    let stats = TeamMemberStats {
        year_balance: Some(balance),
        holiday_stats: Some(zero_holiday_stats()),
        ..Default::default()
    };
    app.team.stats.insert(9, stats);
    missing(&app, "team", &["+16.80h"]).await
}

fn setup_pages() -> Vec<String> {
    let work = Work {
        week: 41.0,
        pensum: Percentage::new(0.75).unwrap(),
        days: 25,
    };
    let mut texts: Vec<String> = work.sentences().into();
    texts.extend([work.line(), work.yes()]);
    let wanted = [
        "you work 30.75 hours a week",
        "You work 30.75 h a week: 75 % of 41 h.",
        "30.75 h a week",
    ];
    let mut wrong = lacking("setup, values", &texts, &wanted);
    let balance = Balance {
        overtime: 12.5,
        until_now: None,
        booked_days: 0.0,
        days_left: 25.0,
    };
    let sentence = vec![balance.sentence()];
    wrong.extend(lacking("setup, check", &sentence, &["+12.5 h overtime"]));
    wrong
}

fn unsubmitted() -> Vec<String> {
    let monday = Date::new(2025, 1, 6).unwrap();
    let week = UnsubmittedWeek {
        monday,
        through: monday.add_days(6).unwrap(),
        hours: BOOKED,
    };
    let today = Date::new(2025, 1, 15).unwrap();
    let text = vec![easy_harvest_core::unsubmitted::banner_text(&[week], today)];
    lacking("banner", &text, &["has 7.8h unsubmitted"])
}

/// Two places are held where the Harvest or the steps they need are: the list after a pensum
/// change (`8.20 h`, `+5.5h`) in `pensum_follow_up/tests.rs`, and the line about the start day of
/// the setup (`12.5 h`, at most two decimals) in `setup/tests/`.
#[tokio::test]
async fn each_place_shows_hours_in_its_own_form() {
    let dir = || tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    wrong.extend(day_page(dir().path()).await);
    wrong.extend(bookings_page(dir().path()).await);
    wrong.extend(projects_page(dir().path()).await);
    wrong.extend(billable_page(dir().path()).await);
    wrong.extend(overtime_page(dir().path()).await);
    wrong.extend(vacation_page(dir().path()).await);
    wrong.extend(settings_page(dir().path()).await);
    wrong.extend(team_page(dir().path()).await);
    wrong.extend(setup_pages());
    wrong.extend(unsubmitted());
    assert!(wrong.is_empty(), "{wrong:#?}");
}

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
    form.validate_profile()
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
    app.setup.is_changing = true;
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
/// an entry from `refuses` to `takes`.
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
        takes: &[("168", 168.0), (" 2.5 ", 2.5)],
        refuses: &["0", "-2", "169", "2:30", "1'000", "\u{2212}4.5"],
    },
    Field {
        name: "hours of an adjustment, own and of a member",
        read: adjustment_field,
        takes: &[
            ("-2", -2.0),
            ("1000000", 1_000_000.0),
            (" 2.5 ", 2.5),
            ("1'000", 1000.0),
            ("\u{2212}4.5", -4.5),
            ("\u{2013}4,5", -4.5),
        ],
        refuses: &["0", "2:30"],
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
    let days = profile.validate_profile().map(|profile| profile.holidays);
    assert_eq!(days.ok(), Some(25));

    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.settings.first_work_day = Date::new(2025, 1, 1);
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
