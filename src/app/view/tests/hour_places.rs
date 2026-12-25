//! The form in which each place shows hours. People compare the figures with a report outside of
//! the app, which shows both forms, so no place changes its form. Each page is held with every
//! figure it shows; the settings are in `hour_places/settings.rs`. The last page of the setup is
//! held by the tests of the setup (`app/setup/tests`).

mod settings;

use super::projects::{budget, manual_budget};
use crate::app::drawn::draw;
use crate::app::harvest_stub::{
    NOBODY, answer_to, connected, entry, entry_json, entry_list, entry_msg, run, stub,
};
use crate::app::setup::{Balance, Since, UntilNow, Work};
use crate::app::team::TeamMemberStats;
use crate::app::tests::{team_member, zero_holiday_stats};
use crate::app::{
    AccountRequest, BillableMsg, BookingsMsg, EasyHarvest, EntryMsg, ExtraVacationMsg, Message,
    NavMsg, Page, Person, SetupMsg, SetupStep, StatsMsg, VacationMsg, WorkDayMsg,
};
use easy_harvest_core::budget_split::{PersonSplit, Segment};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::pensum::Percentage;
use easy_harvest_core::state::templates::EntryTemplate;
use easy_harvest_core::stats::{HolidayStats, MonthSummary, PeriodStats, YearBalance};
use easy_harvest_core::time::Date;
use easy_harvest_core::unsubmitted::UnsubmittedWeek;
use settings::{settings_page, settings_without_history};

/// 7:45, or 7.75 in decimals.
const BOOKED: f64 = 7.75;

/// Every text and every field of `app` that holds a digit, with a field marked as one. A place
/// that shows a figure is in here whether somebody has thought of it or not. Only the version and
/// the data folder are left out, which are no hours and differ from run to run.
async fn figures(app: &EasyHarvest) -> Vec<String> {
    let page = app.view(iced::window::Id::unique());
    let drawn = draw(page, iced::Size::new(520.0, 4000.0)).await;
    let texts = drawn.texts.into_iter().map(|(text, _)| text);
    let fields = drawn.fields.into_iter();
    let fields = fields.map(|(text, ..)| format!("field: {text}"));
    let folder = app.settings.data_dir.to_string_lossy().into_owned();
    let is_figure =
        |text: &String| !text.contains(&folder) && !text.contains(env!("CARGO_PKG_VERSION"));
    with_digits(texts.chain(fields).filter(is_figure))
}

fn with_digits(texts: impl IntoIterator<Item = String>) -> Vec<String> {
    let has_digit = |text: &String| text.chars().any(|c| c.is_ascii_digit());
    texts.into_iter().filter(has_digit).collect()
}

/// What `found` and `wanted` do not share, each as often as one has it more than the other.
fn differences(place: &str, found: Vec<String>, wanted: &[&str]) -> Vec<String> {
    let mut left = found;
    let mut wrong = Vec::new();
    for &text in wanted {
        match left.iter().position(|found| found == text) {
            Some(at) => drop(left.remove(at)),
            None => wrong.push(format!("{place}: missing {text:?}")),
        }
    }
    let more = left.into_iter();
    wrong.extend(more.map(|text| format!("{place}: not listed {text:?}")));
    wrong
}

async fn differs(app: &EasyHarvest, place: &str, wanted: &[&str]) -> Vec<String> {
    differences(place, figures(app).await, wanted)
}

fn open(app: &mut EasyHarvest, page: Page) {
    drop(app.update(Message::Nav(NavMsg::PageChanged(page))));
}

fn send(app: &mut EasyHarvest, messages: impl IntoIterator<Item = Message>) {
    for message in messages {
        drop(app.update(message));
    }
}

fn booking(id: i64, date: &str, hours: f64) -> crate::app::TimeEntry {
    entry(id, date, hours, 1, false)
}

async fn day_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.settings.total_weekly_hours = 41.0;
    app.project_tracking.managed = vec![budget(10, 10.25, false)];
    app.templates.entries = vec![template()];
    app.recompute_project_options();
    open(&mut app, Page::Day);
    let entries = vec![booking(1, "2025-01-15", BOOKED)];
    let answer = entry_msg(EntryMsg::Loaded(Ok(entries)));
    let answer = answer_to(&app, AccountRequest::Day, answer);
    send(&mut app, [answer]);
    let mut wrong = differs(
        &app,
        "day",
        &["Wednesday, January 15", "7:45 booked", "7:45"],
    )
    .await;

    let start = [
        WorkDayMsg::Start,
        WorkDayMsg::EditStart,
        WorkDayMsg::StartInputChanged("03:00".into()),
        WorkDayMsg::BreakAdd,
        WorkDayMsg::BreakStartChanged(0, "05:00".into()),
        WorkDayMsg::BreakEndChanged(0, "05:30".into()),
        WorkDayMsg::EditSave,
    ];
    send(&mut app, start.map(Message::WorkDay));
    wrong.extend(
        differs(
            &app,
            "day, working",
            &[
                "Wednesday, January 15",
                "8:30 worked",
                "0:45 to book",
                "03:00 → …  ·  0:30 break",
                "7:45",
            ],
        )
        .await,
    );
    wrong.extend(day_entry_form(&mut app).await);
    wrong.extend(day_overbooked(&mut app).await);
    wrong
}

/// The form under the entries, with the budget of its project.
async fn day_entry_form(app: &mut EasyHarvest) -> Vec<String> {
    let mut wrong = Vec::new();
    let typed = [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged("2".into()),
    ];
    send(app, typed.map(entry_msg));
    wrong.extend(
        differs(
            app,
            "day, entry form",
            &[
                "Wednesday, January 15",
                "8:30 worked",
                "0:45 to book",
                "03:00 → …  ·  0:30 break",
                "Test Chamber 10 · Aperture Science",
                "29:45 left of 40:00",
                "Fill 0:45",
                "field: C > Alpha — T1",
                "field: 2",
            ],
        )
        .await,
    );
    send(app, [entry_msg(EntryMsg::HoursChanged("31".into()))]);
    wrong.extend(
        differs(
            app,
            "day, more than the budget",
            &[
                "Wednesday, January 15",
                "8:30 worked",
                "0:45 to book",
                "03:00 → …  ·  0:30 break",
                "Test Chamber 10 · Aperture Science",
                "29:45 left of 40:00",
                "⚠ This puts Test Chamber 10 · Aperture Science over budget by 1:15",
                "Fill 0:45",
                "field: C > Alpha — T1",
                "field: 31",
            ],
        )
        .await,
    );

    app.project_tracking.managed = vec![budget(10, 41.5, false)];
    send(app, [entry_msg(EntryMsg::Edit(1))]);
    wrong.extend(
        differs(
            app,
            "day, entry edited",
            &[
                "Wednesday, January 15",
                "8:30 worked",
                "0:45 to book",
                "03:00 → …  ·  0:30 break",
                "Test Chamber 10 · Aperture Science",
                "1:30 over 40:00",
                "Fill 8:30",
                "field: C > Alpha — T1",
                "field: 7:45",
            ],
        )
        .await,
    );
    wrong
}

/// More booked than worked, after [`day_entry_form`].
async fn day_overbooked(app: &mut EasyHarvest) -> Vec<String> {
    let mut wrong = Vec::new();
    send(app, [entry_msg(EntryMsg::CancelForm)]);
    let late = [
        WorkDayMsg::EditStart,
        WorkDayMsg::StartInputChanged("08:00".into()),
        WorkDayMsg::EditSave,
    ];
    send(app, late.map(Message::WorkDay));
    wrong.extend(
        differs(
            app,
            "day, overbooked",
            &[
                "Wednesday, January 15",
                "3:30 worked",
                "4:15 overbooked",
                "08:00 → …  ·  0:30 break",
                "7:45",
            ],
        )
        .await,
    );
    send(app, [entry_msg(EntryMsg::ShowForm)]);
    if let Some(form) = &mut app.entry_form {
        form.check_day = true;
    }
    wrong.extend(
        differs(
            app,
            "day, list to check",
            &[
                "Wednesday, January 15",
                "3:30 worked",
                "4:15 overbooked",
                "08:00 → …  ·  0:30 break",
                "7:45  Alpha › T  old note",
                "field: e.g. 2:30",
            ],
        )
        .await,
    );
    wrong
}

fn template() -> EntryTemplate {
    EntryTemplate {
        label: "Turret QA".into(),
        project_id: 10,
        task_id: 1,
        hours: "1:30".into(),
        notes: String::new(),
    }
}

async fn bookings_page(dir: &std::path::Path) -> Vec<String> {
    let json = [
        entry_json(1, "2025-01-15", BOOKED, 1, false),
        entry_json(2, "2025-01-15", 1.5, 1, false),
        entry_json(3, "2025-01-14", 2.25, 1, false),
    ];
    let (url, _) = stub(move |_, _| entry_list(&json));
    let mut app = connected(dir, &url);
    app.page = Page::Bookings;
    run(&mut app, Message::Bookings(BookingsMsg::ProjectChosen(10))).await;
    differs(
        &app,
        "bookings",
        &[
            "3 bookings · 1 person",
            "11:30",
            "Wednesday, 15.01.2025",
            "9:15",
            "7:45",
            "1:30",
            "Tuesday, 14.01.2025",
            "2:15",
            "2:15",
        ],
    )
    .await
}

fn entries_of(app: &EasyHarvest, entries: Vec<crate::app::TimeEntry>) -> Message {
    let entries = crate::app::ProjectTrackingMsg::EntriesLoaded(Ok(entries));
    let answer = Message::ProjectTracking(entries);
    answer_to(app, AccountRequest::Projects, answer)
}

async fn projects_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.project_tracking.managed = vec![budget(17, 10.25, false)];
    manual_budget(&mut app);
    open(&mut app, Page::ProjectTracking);
    let mut wrong = differs(
        &app,
        "projects, loading",
        &[
            "2025",
            "Budget: 50:00 — loading…",
            "Test Chamber 17 · Aperture Science",
            "29:45 remaining",
            "10:15 / 40:00",
            "26%",
        ],
    )
    .await;
    let answer = entries_of(&app, vec![booking(1, "2025-01-15", BOOKED)]);
    send(&mut app, [answer]);
    let over = budget(18, 41.5, false);
    let personal = budget(19, 5.0, true);
    app.project_tracking.managed = vec![budget(17, 10.25, false), over, personal];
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
    send(&mut app, [Message::ProjectTracking(answer)]);
    wrong.extend(
        differs(
            &app,
            "projects",
            &[
                "2025",
                "7:45 of 50:00 used",
                "42:15 remaining",
                "16%",
                "Test Chamber 17 · Aperture Science",
                "Chell 6:00",
                "29:45 remaining",
                "10:15 / 40:00",
                "26%",
                "Test Chamber 18 · Aperture Science",
                "1:30 over budget",
                "41:30 / 40:00",
                "104%",
                "Test Chamber 19 · Aperture Science",
                "Budget: 40:00",
            ],
        )
        .await,
    );
    let edit = crate::app::ProjectTrackingMsg::EditBudget(1);
    send(&mut app, [Message::ProjectTracking(edit)]);
    wrong.extend(
        differs(
            &app,
            "projects, budget edited",
            &[
                "2025",
                "7:45 of 50:00 used",
                "42:15 remaining",
                "16%",
                "Test Chamber 17 · Aperture Science",
                "Chell 6:00",
                "29:45 remaining",
                "10:15 / 40:00",
                "26%",
                "Test Chamber 18 · Aperture Science",
                "1:30 over budget",
                "41:30 / 40:00",
                "104%",
                "Test Chamber 19 · Aperture Science",
                "Budget: 40:00",
                "field: 50",
            ],
        )
        .await,
    );
    wrong
}

async fn billable_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    open(&mut app, Page::Billable);
    let mut entries = vec![
        booking(1, "2025-01-15", BOOKED),
        booking(2, "2025-01-14", 1.5),
    ];
    entries[0].billable = true;
    entries[1].billable = false;
    let answer = Message::Billable(BillableMsg::EntriesLoaded(Ok(entries)));
    let answer = answer_to(&app, AccountRequest::Billable, answer);
    send(&mut app, [answer]);
    differs(
        &app,
        "billable",
        &[
            "2025",
            "7:45",
            "(7.75h)",
            "1:30",
            "(1.50h)",
            "83.8%",
            "83.8% of all hours are billable",
            "7:45 / 9:15",
            "84% billable",
        ],
    )
    .await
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
    send(&mut app, [answer]);
    differs(
        &app,
        "overtime",
        &[
            "2025",
            "2025 Overtime Balance",
            "7.75h",
            "8.20h",
            "-0.45h",
            "+12.50h",
            "-3.25h",
            "+8.80h",
            "90.50h",
            "82.00h",
            "+8.50h",
            "+17.75h",
            "02.01.2025",
            "-3.25h",
        ],
    )
    .await
}

fn vacation_answer(app: &EasyHarvest, entries: Vec<crate::app::TimeEntry>) -> Message {
    let answer = Message::Vacation(VacationMsg::EntriesLoaded(Ok(entries)));
    answer_to(app, AccountRequest::Vacation, answer)
}

fn extra_days(who: Person, days: &str) -> [Message; 4] {
    [
        ExtraVacationMsg::Open(who),
        ExtraVacationMsg::DaysChanged(days.into()),
        ExtraVacationMsg::NoteChanged("Cake".into()),
        ExtraVacationMsg::Save,
    ]
    .map(Message::ExtraVacation)
}

fn vacation_app(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.total_weekly_hours = 41.0;
    app.settings.total_holiday_days_per_year = 25;
    app.settings.holiday_task_ids = vec![1];
    app
}

async fn vacation_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = vacation_app(dir);
    open(&mut app, Page::Vacation);
    let entries = vec![booking(1, "2025-01-02", BOOKED)];
    let answer = vacation_answer(&app, entries);
    send(&mut app, [answer]);
    let form = [
        VacationMsg::ShowForm,
        VacationMsg::FromChanged("20.01.2025".into()),
    ];
    send(&mut app, form.map(Message::Vacation));
    differs(
        &app,
        "vacation",
        &[
            "2025",
            "0.95",
            "(7.75h)",
            "0.00",
            "(0.00h)",
            "24.05",
            "(197.25h)",
            "25.00 days total entitlement  (205.00h)",
            "Full day  (8.20h)",
            "Half day  (4.10h)",
            "Books 1.00 days (8.20h) in 1 entry.",
            " 2 Jan",
            "0.95 days  (7.75h)",
            "Extra vacation days 2025",
            "No extra vacation days for 2025.",
            "field: 20.01.2025",
        ],
    )
    .await
}

/// With extra days and a carryover, a full day, half a day and a day that is planned.
async fn vacation_page_with_more(dir: &std::path::Path) -> Vec<String> {
    let mut app = vacation_app(dir);
    let carryover = YearCarryover {
        holiday_hours: 12.4,
        ..Default::default()
    };
    app.settings.carryover.insert(2025, carryover);
    app.reload_history();
    send(&mut app, extra_days(Person::Own, "2"));
    open(&mut app, Page::Vacation);
    let entries = vec![
        booking(1, "2025-01-02", 8.2),
        booking(2, "2025-01-03", 4.1),
        booking(3, "2025-06-02", BOOKED),
    ];
    let answer = vacation_answer(&app, entries);
    send(&mut app, [answer]);
    differs(
        &app,
        "vacation, more",
        &[
            "2025",
            "1.50",
            "(12.30h)",
            "0.95",
            "(7.75h)",
            "26.07",
            "(213.75h)",
            "25.00d base + 2.00d extra + 1.51d (12.40h) carried over from 2024 \
=\u{a0}28.51\u{a0}days\u{a0}\u{a0}(233.80h)",
            " 2 Jan",
            "1 day  (8.20h)",
            " 3 Jan",
            "½ day  (4.10h)",
            " 2 Jun",
            "0.95 days  (7.75h)",
            "Extra vacation days 2025",
            "+2.00 days",
        ],
    )
    .await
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
    let holidays = HolidayStats {
        days_taken: 3.25,
        days_remaining: 21.75,
        ..zero_holiday_stats()
    };
    let stats = TeamMemberStats {
        year_balance: Some(balance),
        holiday_stats: Some(holidays),
        ..Default::default()
    };
    app.team.stats.insert(9, stats);
    differs(&app, "team", &["+16.80h", "3.25d", "21.75d"]).await
}

fn setup_texts() -> Vec<String> {
    let work = Work {
        week: 41.0,
        pensum: Percentage::new(0.75).unwrap(),
        days: 25,
    };
    let mut texts: Vec<String> = work.sentences().into();
    texts.extend([work.line(), work.yes()]);
    let mut wrong = differences(
        "setup, values",
        with_digits(texts),
        &[
            "A full-time week is 41 hours.",
            "Your pensum is 75 %, so you work 30.75 hours a week.",
            "You have 25 vacation days a year.",
            "You work 30.75 h a week: 75 % of 41 h.",
            "Yes, 75 % and 30.75 h a week",
        ],
    );
    let until_now = UntilNow {
        overtime: -3.456,
        days_left: 20.125,
    };
    let balance = Balance {
        overtime: 12.5,
        until_now: Some(until_now),
        booked_days: 2.5,
        days_left: 22.375,
    };
    let sentence = with_digits([balance.sentence()]);
    wrong.extend(differences(
        "setup, balance",
        sentence,
        &[
            "By yesterday that gives +12.5 h overtime. Until now it was -3.46 h. \
2.5 vacation days are booked this year, 22.38 are left. Until now it was 20.13.",
        ],
    ));
    wrong
}

/// The fields of the setup and of the question for the start day, filled with what is known.
async fn setup_fields(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.settings.total_weekly_hours = 41.0;
    app.settings.total_holiday_days_per_year = 25;
    let carryover = YearCarryover {
        holiday_hours: 12.4,
        overtime_hours: 12.5,
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2025, carryover);
    app.reload_history();
    send(&mut app, [Message::Setup(SetupMsg::AnswerStart)]);
    let since = Message::Setup(SetupMsg::Since(Since::Before));
    send(&mut app, [since]);
    let mut wrong = differs(
        &app,
        "start day, fields",
        &[
            "Before 2025",
            "In 2025 or later",
            "The app counts from 1 January 2025. What did you have left on 31 \
December 2024?",
            "Missing hours with a minus, for example -4.5",
            "field: 12.5",
            "field: 1.5122",
        ],
    )
    .await;
    app.setup.step = Some(SetupStep::Work);
    send(&mut app, [Message::Setup(SetupMsg::Change)]);
    wrong.extend(
        differs(
            &app,
            "setup, fields",
            &[
                "You work 41 h a week: 100 % of 41 h.",
                "Yes, 100 % and 41 h a week",
                "field: 41",
                "field: 25",
            ],
        )
        .await,
    );
    wrong
}

/// What the app says it counts from, with what was brought along.
fn known_start(dir: &std::path::Path) -> Vec<String> {
    let mut app = connected(dir, NOBODY);
    app.settings.first_work_day = Date::new(2025, 1, 1);
    let carryover = YearCarryover {
        holiday_hours: 12.4,
        overtime_hours: 12.5,
        is_user_defined: true,
        ..Default::default()
    };
    app.settings.carryover.insert(2025, carryover);
    app.reload_history();
    let known = with_digits(app.known_start());
    differences(
        "start day, known",
        known,
        &["The app counts from 1 January 2025, with 12.5 h overtime \
and 1.51 vacation days from before."],
    )
}

fn unsubmitted() -> Vec<String> {
    let monday = Date::new(2025, 1, 6).unwrap();
    let week = UnsubmittedWeek {
        monday,
        through: monday.add_days(6).unwrap(),
        hours: BOOKED,
    };
    let today = Date::new(2025, 1, 15).unwrap();
    let text = easy_harvest_core::unsubmitted::banner_text(&[week], today);
    differences(
        "banner",
        vec![text],
        &["Week 2 (6–12 Jan) has 7.75h unsubmitted"],
    )
}

/// Every figure of every page, as often as it is there. Held where the Harvest they need is: the
/// bookings and figures a pensum change lists (`8.20 h`, `+5.5h`), by the exact lists in
/// `pensum_follow_up/tests.rs`. The menu of the tray and the notifications show no hours.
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
    wrong.extend(vacation_page_with_more(dir().path()).await);
    wrong.extend(settings_page(dir().path()).await);
    wrong.extend(settings_without_history(dir().path()).await);
    wrong.extend(team_page(dir().path()).await);
    wrong.extend(setup_texts());
    wrong.extend(setup_fields(dir().path()).await);
    wrong.extend(known_start(dir().path()));
    wrong.extend(unsubmitted());
    assert!(wrong.is_empty(), "{wrong:#?}");
}
