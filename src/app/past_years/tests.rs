//! The requests for past years, in any order with what happens meanwhile. The end of each message
//! asks for what is missing. Here [`load`] does it, when the test wants it: the messages come while
//! there is no network, see [`offline`].

use super::*;
use crate::app::banner::Notice;
use crate::app::connect::Hosts;
use crate::app::connect::tests::accepted;
use crate::app::harvest_stub::{
    Log, NO_ANSWER, NOBODY, booked_json, client, connected, entry_list, finish, messages,
    no_entries, show_overtime_of, stub, type_adjustment,
};
use crate::app::pensum::tests::started_on;
use crate::app::setup::SetupReason;
use crate::app::{
    AccountRequest, Clock, EasyHarvest, Load, NavMsg, Page, SettingsMsg, SetupStep, StatsMsg,
    TeamMsg, VacationMsg, WorkDayMsg,
};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::{Date, Time, Zone};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

mod answers;
mod pages;
mod people;
mod waits;

const OWN: Person = Person::Own;
const WHEATLEY: Person = Person::Member(9);

fn d(year: i32, month: u32, day: u32) -> Date {
    Date::new(year, month, day).unwrap()
}

/// Does `act` without asking Harvest for anything.
fn offline<T>(app: &mut EasyHarvest, act: impl FnOnce(&mut EasyHarvest) -> T) -> T {
    let client = app.client.take();
    let done = act(app);
    app.client = app.client.take().or(client);
    done
}

fn send(app: &mut EasyHarvest, message: Message) {
    offline(app, |app| drop(app.update(message)));
}

/// The clock ticks at this time.
fn tick(app: &mut EasyHarvest, date: Date, hour: u32, minute: u32) {
    let time = Time::new(hour, minute, 0).unwrap();
    app.clock = Clock::Fixed(Zone::utc().instant(date, time, None).unwrap());
    send(app, Message::WorkDay(WorkDayMsg::Tick));
}

const TODAY: (i32, u32, u32) = (2026, 12, 26);

/// The minutes after noon of 26 December 2026.
fn tick_after(app: &mut EasyHarvest, minutes: u32) {
    let (year, month, day) = TODAY;
    tick(app, d(year, month, day), 12 + minutes / 60, minutes % 60);
}

/// The app at noon of 26 December 2026, connected to `url`; the user began on `start`.
fn app_since(dir: &Path, url: &str, start: impl Into<Option<Date>>) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.settings.first_work_day = start.into();
    tick_after(&mut app, 0);
    app
}

fn member(id: i64, name: &str, start: impl Into<Option<Date>>) -> TeamMember {
    TeamMember {
        harvest_user_id: id,
        display_name: name.into(),
        work_percentage: 1.0,
        total_holiday_days_per_year: 25,
        holiday_task_ids: vec![],
        first_work_day: start.into(),
        carryover: BTreeMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    }
}

/// `app` in team lead mode, with these members in the file too.
fn lead(app: &mut EasyHarvest, members: Vec<TeamMember>) {
    app.settings.team_lead_mode = true;
    app.team_settings.members = members;
    assert!(app.save_team_or_warn());
}

/// The user changes to the data folder `dir`, which has settings.
fn use_folder(app: &mut EasyHarvest, dir: &Path) {
    for msg in [
        SettingsMsg::DataDirChanged(dir.display().to_string()),
        SettingsMsg::SaveDataDir,
    ] {
        send(app, Message::Settings(msg));
    }
    assert_eq!(app.settings.data_dir, dir);
}

/// Asks for what is missing and hands over the answers.
async fn load(app: &mut EasyHarvest) {
    let task = app.load_missing_years();
    arrive(app, messages(task).await);
}

fn arrive(app: &mut EasyHarvest, answers: Vec<Message>) {
    for answer in answers {
        send(app, answer);
    }
}

/// The user and the first and the last day of each request.
fn asked(log: &Log) -> Vec<(i64, String, String)> {
    let requests = log.all().into_iter();
    requests
        .map(|request| {
            let value = |name: &str| {
                let mut parts = request.path.split(['?', '&']);
                let value = parts.find_map(|part| part.strip_prefix(name));
                value.unwrap().to_owned()
            };
            let user = value("user_id=").parse().unwrap();
            (user, value("from="), value("to="))
        })
        .collect()
}

fn span(user: i64, from: &str, to: &str) -> (i64, String, String) {
    (user, from.to_owned(), to.to_owned())
}

fn years_of(app: &EasyHarvest, who: Person) -> Vec<i32> {
    app.booked(who).keys().copied().collect()
}

fn hours_in(app: &EasyHarvest, who: Person, year: i32) -> f64 {
    app.booked(who)[&year].total(d(year, 1, 1), d(year, 12, 31))
}

/// Whether `year` of `who` can be calculated.
fn state(app: &EasyHarvest, who: Person, year: i32) -> Load<()> {
    match app.year_of(who, year) {
        Load::Loaded(_) => Load::Loaded(()),
        Load::LoadingYears => Load::LoadingYears,
        Load::YearsMissing => Load::YearsMissing,
        other => panic!("{other:?}"),
    }
}

/// The lines of the banner about past years.
fn lines(app: &EasyHarvest) -> Vec<String> {
    let text = app.notices.text().unwrap_or_default();
    let lines = text.lines().filter(|line| line.contains("earlier years"));
    lines.map(str::to_owned).collect()
}

/// A stub that gives no answer while the switch is on, and `hours` on 3 March 2025 otherwise.
fn stub_with_outage(hours: f64) -> (String, Log, Arc<AtomicBool>) {
    let is_down = Arc::new(AtomicBool::new(false));
    let switch = Arc::clone(&is_down);
    let (url, log) = stub(move |_, _| {
        if is_down.load(Ordering::Relaxed) {
            NO_ANSWER
        } else {
            entry_list(&[booked_json("2025-03-03", hours, 1)])
        }
    });
    (url, log, switch)
}

// ── What is asked for ────────────────────────────────────────────────────────

#[tokio::test]
async fn past_years_are_one_request_per_person() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| entry_list(&[booked_json("2024-03-04", 8.0, 1)]));
    let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
    assert_eq!(state(&app, OWN, 2026), Load::LoadingYears);
    assert_eq!(state(&app, OWN, 2022), Load::Loaded(()));
    load(&mut app).await;
    let once = [span(1, "2022-01-01", "2025-12-31")];
    assert_eq!(asked(&log), once);
    assert_eq!(years_of(&app, OWN), [2022, 2023, 2024, 2025]);
    assert_eq!(hours_in(&app, OWN, 2024), 8.0);
    assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
    load(&mut app).await;
    assert_eq!(asked(&log), once, "nothing is missing");
}

#[tokio::test]
async fn nothing_is_asked_without_a_start_day() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, None);
    load(&mut app).await;
    assert_eq!(asked(&log), []);
    assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
}

/// Nor for somebody who began this year.
#[tokio::test]
async fn nothing_is_asked_for_the_first_year() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, d(2026, 2, 1));
    load(&mut app).await;
    assert_eq!(asked(&log), []);
    assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
}

/// The answers would be lost, and asked for again and again.
#[tokio::test]
async fn nothing_is_asked_before_the_user_is_known_and_during_the_setup() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
    app.harvest_user_id = None;
    load(&mut app).await;
    assert_eq!(state(&app, OWN, 2026), Load::YearsMissing);
    app.harvest_user_id = Some(1);
    app.setup.step = Some(SetupStep::Work);
    app.setup.reason = SetupReason::First;
    assert!(app.is_setup_open());
    load(&mut app).await;
    assert_eq!(asked(&log), []);
}

/// Nothing can be calculated from them then. They are asked for once it can be used again.
#[tokio::test]
async fn nothing_is_asked_while_the_history_cannot_be_used() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, d(2024, 3, 1));
    lead(&mut app, vec![member(9, "Wheatley", d(2024, 3, 1))]);
    assert!(app.save_settings_or_warn());
    let file = dir.path().join("pensum_history.json");
    let away = dir.path().join("away.json");
    std::fs::rename(&file, &away).unwrap();
    let mut app = started_on(dir.path(), d(2026, 12, 26));
    app.client = Some(client(&url));
    assert!(!app.has_usable_history());
    load(&mut app).await;
    assert_eq!(asked(&log), []);

    std::fs::rename(&away, &file).unwrap();
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Stats)));
    assert!(app.has_usable_history());
    load(&mut app).await;
    load(&mut app).await;
    let years = |user| span(user, "2024-01-01", "2025-12-31");
    assert_eq!(asked(&log), [years(1), years(9)]);
}

#[tokio::test]
async fn an_earlier_start_day_from_the_other_computer_loads_the_years_before() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
    assert!(app.save_settings_or_warn());
    load(&mut app).await;

    let file = dir.path().join("settings.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    settings["first_work_day"] = "2020-05-01".into();
    std::fs::write(&file, settings.to_string()).unwrap();
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Settings)));
    load(&mut app).await;
    let expected = [
        span(1, "2022-01-01", "2025-12-31"),
        span(1, "2020-01-01", "2025-12-31"),
    ];
    assert_eq!(asked(&log), expected);
    assert_eq!(years_of(&app, OWN), [2020, 2021, 2022, 2023, 2024, 2025]);
}
