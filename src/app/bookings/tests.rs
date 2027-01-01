use super::super::drawn::{all, drawn_on, shown, texts_in};
use super::super::entry_save::{CreatedEntry, SaveRequest};
use super::super::harvest_stub::{
    Log, NOBODY, Request, assignment, connected, entry_list, finish, messages, run, stub,
};
use super::super::tests::team_member;
use super::super::{
    Clock, EntryMsg, NavMsg, ProjectTrackingMsg, SaveError, SettingsMsg, VacationMsg, WorkDayMsg,
};
use super::*;
use crate::app::Topic;
use easy_harvest_core::budget_split::ManagedBudget;
use easy_harvest_core::models::TimeEntry;
use iced::{Rectangle, Size, window};

mod access;
mod gallery;
mod loading;
mod people;

const CHAMBER: i64 = 17;
const CENTER: i64 = 20;
/// Nobody but the user is seen on it.
const CAKE: i64 = 40;

/// The user of [`connected`].
const ME: (i64, &str) = (1, "Doug Rattmann");
const CHELL: (i64, &str) = (11, "Chell");
const GLADOS: (i64, &str) = (15, "GLaDOS");

fn d(month: u32, day: u32) -> Date {
    Date::new(2026, month, day).unwrap()
}

/// 09:00 UTC on a day of 2026.
fn at(year: i32, month: u32, day: u32) -> Clock {
    let days = Date::new(1970, 1, 1)
        .unwrap()
        .days_until(Date::new(year, month, day).unwrap());
    let seconds = (days * 24 + 9) * 3600;
    Clock::Fixed(easy_harvest_core::time::Timestamp::from_unix_seconds(seconds).unwrap())
}

fn json(id: i64, project: i64, date: &str, who: (i64, &str), hours: f64, note: &str) -> String {
    let name = match project {
        CHAMBER => "Test Chamber 17",
        CENTER => "Enrichment Center",
        _ => "Cake fund",
    };
    serde_json::json!({
        "id": id, "spent_date": date, "hours": hours,
        "notes": note, "is_locked": false, "is_running": id == 1,
        "is_billed": false,
        "project": {"id": project, "name": name, "code": null},
        "task": {"id": 5, "name": "Turret QA"},
        "client": {"id": 1, "name": "Aperture Science"},
        "user": {"id": who.0, "name": who.1}
    })
    .to_string()
}

fn project_of(request: &Request) -> i64 {
    let id = request.path.split_once("project_id=").unwrap().1;
    id.split('&').next().unwrap().parse().unwrap()
}

/// What Harvest has: six bookings of June 2026.
fn june(request: &Request) -> (u16, String) {
    if !request.path.contains("project_id=") {
        return (
            200,
            r#"{"time_entries":[],"project_assignments":[],"total_pages":1}"#.into(),
        );
    }
    entry_list(&match project_of(request) {
        CHAMBER => vec![
            json(1, CHAMBER, "2026-06-17", ME, 1.5, "Portal calibration"),
            json(2, CHAMBER, "2026-06-17", CHELL, 2.0, ""),
            json(3, CHAMBER, "2026-06-16", GLADOS, 4.25, "Crème for the cake"),
        ],
        CENTER => vec![
            json(4, CENTER, "2026-06-17", GLADOS, 0.5, "Announcement"),
            json(5, CENTER, "2026-06-15", CHELL, 1.0, "  "),
        ],
        _ => vec![json(6, CAKE, "2026-06-15", ME, 3.0, "")],
    })
}

fn managed(project_id: i64, name: &str) -> ManagedBudget {
    ManagedBudget {
        project_id,
        project_name: name.into(),
        client_name: "Aperture Science".into(),
        budget_hours: 100.0,
        spent_hours: 10.0,
        remaining_hours: 90.0,
        is_monthly: false,
        budget_by: "project".into(),
        personal: false,
    }
}

/// The app on 17 June 2026 with the Bookings page open; three projects can be chosen, and the
/// bookings of everyone are listed.
fn on_page(dir: &std::path::Path, url: &str) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.own_mut().first_work_day = None;
    app.clock = at(2026, 6, 17);
    app.current_date = d(6, 17);
    drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
    let mut chamber = assignment(CHAMBER, "Test Chamber 17", 5);
    chamber.is_project_manager = true;
    app.assignments = vec![chamber, assignment(CAKE, "Cake fund", 5)];
    app.assignments_load = AssignmentsLoad::Loaded;
    app.project_tracking.managed = [(CENTER, "Enrichment Center"), (CHAMBER, "Test Chamber 17")]
        .map(|(id, name)| managed(id, name))
        .into();
    app.page = Page::Bookings;
    app.bookings.whose = Whose::Everyone;
    app
}

fn connected_page(dir: &std::path::Path) -> (EasyHarvest, Log) {
    let (url, log) = stub(|request, _| june(request));
    (on_page(dir, &url), log)
}

async fn act(app: &mut EasyHarvest, msg: BookingsMsg) {
    run(app, Message::Bookings(msg)).await;
}

/// Starts what `msg` asks for and leaves its answer on the way.
fn start(app: &mut EasyHarvest, msg: BookingsMsg) -> Task<Message> {
    app.update(Message::Bookings(msg))
}

fn listed(app: &EasyHarvest) -> Vec<i64> {
    let page = &app.bookings;
    let places = page.listing.days.iter().flat_map(|day| &day.places);
    places.map(|&place| page.bookings[place].id).collect()
}

fn paths(log: &Log) -> Vec<String> {
    log.all().into_iter().map(|r| r.path).collect()
}

fn path(project: i64, from: &str, to: &str) -> String {
    format!("/time_entries?project_id={project}&from={from}&to={to}&page=1")
}

fn has(texts: &[String], part: &str) -> bool {
    texts.iter().any(|text| text == part)
}

/// The texts of the whole page, however high it is.
async fn whole(app: &EasyHarvest, width: f32) -> Vec<(String, Rectangle)> {
    let size = Size::new(width, 4000.0);
    drawn_on(app.view(window::Id::unique()), size).await.0
}

#[tokio::test]
async fn chosen_projects_are_loaded_for_this_month() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectQueryChanged("chamber".into())).await;
    assert_eq!(
        app.offered_projects("chamber", &[]).projects.len(),
        1,
        "once"
    );
    assert!(paths(&log).is_empty(), "typing asks nothing");

    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    assert_eq!(app.bookings.project_query, "");
    assert_eq!(listed(&app), [1, 2, 3], "the own ones first");
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    assert_eq!(listed(&app), [1, 2, 4, 3, 5]);
    let june = |project| path(project, "2026-06-01", "2026-06-30");
    assert_eq!(paths(&log), [june(CHAMBER), june(CENTER)]);

    // Neither twice nor one that is not theirs.
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(99)).await;
    assert_eq!(app.bookings.projects.len(), 2);
    act(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)).await;
    assert_eq!(listed(&app), [4, 5]);
    act(&mut app, BookingsMsg::ProjectRemoved(CENTER)).await;
    assert_eq!(app.bookings.load(), Load::NotLoaded);
    assert!(has(&shown(&app).await, "Choose one or more projects."));
}

#[tokio::test]
async fn the_period_decides_the_days_that_are_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let from = |text: &str| BookingsMsg::FromChanged(text.into());
    let to = |text: &str| BookingsMsg::ToChanged(text.into());
    for (msg, days) in [
        (BookingsMsg::PeriodChosen(Period::ThisMonth), None),
        (
            BookingsMsg::PeriodChosen(Period::LastMonth),
            Some(("2026-05-01", "2026-05-31")),
        ),
        (
            BookingsMsg::PeriodChosen(Period::ThisYear),
            Some(("2026-01-01", "2026-12-31")),
        ),
        // It begins with the days that are shown.
        (BookingsMsg::PeriodChosen(Period::FromTo), None),
        // Half typed: 202 is a year too.
        (from("15.06.202"), None),
        (from("15.06.2026"), Some(("2026-06-15", "2026-12-31"))),
        (from(" 15.6.2026 "), None),
        (to("14.06.2026"), None),
        (to("15.06.2026"), Some(("2026-06-15", "2026-06-15"))),
        // A wrong digit in the year would ask for centuries.
        (from("15.06.1026"), None),
        (from("15.06.2026"), Some(("2026-06-15", "2026-06-15"))),
        (to("15.06.2226"), None),
        (to(""), None),
        (
            BookingsMsg::PeriodChosen(Period::ThisMonth),
            Some(("2026-06-01", "2026-06-30")),
        ),
        (BookingsMsg::PeriodChosen(Period::FromTo), None),
    ] {
        let before = paths(&log).len();
        let case = format!("{msg:?}");
        act(&mut app, msg).await;
        let asked = paths(&log).split_off(before);
        let wanted: Vec<_> = days
            .map(|(from, to)| path(CHAMBER, from, to))
            .into_iter()
            .collect();
        assert_eq!(asked, wanted, "{case}");
        // What is shown is always for the chosen days.
        let is_period = app.bookings.days(app.now.date()).is_ok();
        assert_eq!(app.bookings.load() == Load::Loaded(()), is_period, "{case}");
    }
    let texts = shown(&app).await;
    assert!(has(&texts, "Enter both dates as DD.MM.YYYY."), "{texts:?}");
    act(&mut app, to("01.01.2026")).await;
    let texts = shown(&app).await;
    let text = "The first date is after the last one.";
    assert!(has(&texts, text), "{texts:?}");
    act(&mut app, to("31.12.2226")).await;
    let texts = shown(&app).await;
    let text = "Enter a year from 1950 to 2100.";
    assert!(has(&texts, text), "{texts:?}");
}

#[tokio::test]
async fn filters_ask_nothing_and_the_sums_follow() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let asked = paths(&log).len();
    for (msg, ids, hours, count) in [
        (
            BookingsMsg::PersonChosen(Whose::Other(CHELL.0)),
            vec![2, 5],
            "3:00",
            "2 bookings · 1 person",
        ),
        (
            BookingsMsg::PersonChosen(Whose::Everyone),
            vec![1, 2, 4, 3, 5],
            "9:15",
            "5 bookings · 3 people",
        ),
        (
            BookingsMsg::SearchChanged("creme".into()),
            vec![3],
            "4:15",
            "1 booking · 1 person",
        ),
        (
            BookingsMsg::OnlyWithoutNote(true),
            vec![],
            "0:00",
            "0 bookings · 0 people",
        ),
        (
            BookingsMsg::SearchChanged(String::new()),
            vec![2, 5],
            "3:00",
            "2 bookings · 1 person",
        ),
    ] {
        let case = format!("{msg:?}");
        act(&mut app, msg).await;
        assert_eq!(listed(&app), ids, "{case}");
        let texts = shown(&app).await;
        assert!(has(&texts, hours) && has(&texts, count), "{case} {texts:?}");
        let nothing = has(&texts, "No booking matches the filters.");
        assert_eq!(nothing, ids.is_empty(), "{case}");
    }
    assert_eq!(paths(&log).len(), asked);
}

#[tokio::test]
async fn a_late_answer_to_an_older_choice_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    drop(start(&mut app, BookingsMsg::ProjectChosen(CHAMBER)));
    let old = app.bookings.number;
    let late = || {
        let entry: TimeEntry =
            serde_json::from_str(&json(9, CHAMBER, "2026-05-01", CHELL, 8.0, "")).unwrap();
        vec![(CHAMBER, Ok(vec![Booking::new(entry).unwrap()]))]
    };
    let second = start(&mut app, BookingsMsg::Refresh);
    act(&mut app, BookingsMsg::Loaded(old, late())).await;
    assert_eq!(app.bookings.load(), Load::Loading, "still waiting");
    assert!(app.bookings.bookings.is_empty());
    finish(&mut app, second).await;
    act(&mut app, BookingsMsg::Loaded(old, late())).await;
    assert_eq!(listed(&app), [1, 2, 3]);

    // Nor one that comes after the account was left.
    let number = app.bookings.number;
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    for number in [number, 0, 1] {
        act(&mut app, BookingsMsg::Loaded(number, late())).await;
        assert!(app.bookings.bookings.is_empty(), "{number}");
    }
}

/// The task of a load that is not wanted any more ends without asking for the rest.
#[tokio::test]
async fn an_older_load_is_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    let first = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    drop(start(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)));
    assert_eq!(messages(first).await.len(), 0);
    let second = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert_eq!(messages(second).await.len(), 0);
    assert!(paths(&log).is_empty());
}

#[tokio::test]
async fn log_out_forgets_the_bookings_and_the_choice() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::PeriodChosen(Period::ThisYear)).await;
    act(&mut app, BookingsMsg::SearchChanged("cake".into())).await;
    let number = app.bookings.number;
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    let page = &app.bookings;
    assert!(page.projects.is_empty() && page.people.is_empty() && page.bookings.is_empty());
    assert_eq!(page.listing, Listing::default());
    assert_eq!((page.period, &*page.search), (Period::ThisMonth, ""));
    assert!(page.number > number, "the numbers only go up");
}

#[tokio::test]
async fn nothing_of_it_is_written_to_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::SearchChanged("cake".into())).await;
    for page in [Page::Settings, Page::ProjectTracking, Page::Bookings] {
        run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
    }
    assert_eq!(listed(&app), [3]);
    let mut folders = vec![dir.path().to_owned()];
    while let Some(folder) = folders.pop() {
        for file in std::fs::read_dir(folder).unwrap() {
            let file = file.unwrap().path();
            if file.is_dir() {
                folders.push(file);
                continue;
            }
            let saved = String::from_utf8_lossy(&std::fs::read(&file).unwrap()).into_owned();
            for part in ["Chell", "GLaDOS", "Crème", "Portal calibration"] {
                assert!(!saved.contains(part), "{part} in {}", file.display());
            }
        }
    }
}

#[tokio::test]
async fn the_choice_stays_while_the_app_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    act(&mut app, BookingsMsg::PeriodChosen(Period::ThisYear)).await;
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Settings))).await;
    let asked = paths(&log).len();
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Bookings))).await;
    assert_eq!(paths(&log).len(), asked, "they are still right");
    assert_eq!(app.bookings.projects[0].0, CENTER);
    assert_eq!(app.bookings.period, Period::ThisYear);
    assert_eq!(listed(&app), [4, 5]);
}

#[tokio::test]
async fn the_page_loads_again_after_a_booking() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let june = path(CHAMBER, "2026-06-01", "2026-06-30");
    let count = |log: &Log| paths(log).iter().filter(|path| **path == june).count();
    assert_eq!(count(&log), 1);

    // Confirmed while another page is open: when the page is opened again.
    app.page = Page::Settings;
    app.mark_booked_pages_stale();
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(count(&log), 1);
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Bookings))).await;
    assert_eq!(count(&log), 2);

    // Confirmed while it is open: at once, and only once.
    app.bookings.whose = Whose::Other(CHELL.0);
    app.mark_booked_pages_stale();
    for _ in 0..2 {
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    }
    assert_eq!(count(&log), 3);
    assert_eq!(listed(&app), [2], "the filters stay");
}

/// The deletion of an own entry goes through the day page.
#[tokio::test]
async fn a_deleted_entry_makes_the_page_stale() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| match &*request.method {
        "DELETE" => (200, String::new()),
        _ => june(request),
    });
    let mut app = on_page(dir.path(), &url);
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    app.page = Page::Day;
    app.entries = vec![serde_json::from_str(&json(2, CHAMBER, "2026-06-17", ME, 1.0, "")).unwrap()];
    app.bookings.stale = false;
    run(&mut app, Message::Entry(Box::new(EntryMsg::Delete(2)))).await;
    assert!(app.bookings.stale);
}

#[tokio::test]
async fn this_month_goes_on_when_the_day_turns() {
    for (period, days) in [
        (Period::ThisMonth, ("2027-01-01", "2027-01-31")),
        (Period::LastMonth, ("2026-12-01", "2026-12-31")),
        (Period::ThisYear, ("2027-01-01", "2027-12-31")),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, log) = connected_page(dir.path());
        app.clock = at(2026, 12, 31);
        act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
        act(&mut app, BookingsMsg::PeriodChosen(period)).await;
        app.clock = at(2027, 1, 1);
        let before = paths(&log).len();
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        let asked = paths(&log).split_off(before);
        let wanted = path(CHAMBER, days.0, days.1);
        let count = asked.iter().filter(|path| **path == wanted).count();
        assert_eq!(count, 1, "{period:?}: {asked:?}");
        assert_eq!(app.bookings.load(), Load::Loaded(()));
    }
}

/// Also when that click is the first thing after midnight and the day is the one that ended.
#[tokio::test]
async fn a_click_on_an_own_booking_opens_its_day() {
    for (today, opened) in [(17, 15), (18, 17)] {
        let dir = tempfile::tempdir().unwrap();
        let (mut app, log) = connected_page(dir.path());
        act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
        app.clock = at(2026, 6, today);
        let before = paths(&log).len();
        act(&mut app, BookingsMsg::DayOpened(d(6, opened))).await;
        assert_eq!((&app.page, app.current_date), (&Page::Day, d(6, opened)));
        assert!(!app.is_loading(&Page::Day));
        let asked = paths(&log).split_off(before);
        let day = format!("from=2026-06-{opened}&to=2026-06-{opened}");
        let days: Vec<_> = asked.iter().filter(|path| path.contains(&day)).collect();
        assert_eq!(days.len(), 1, "{asked:?}");
        assert!(days[0].contains("user_id=1"), "{asked:?}");
    }
}

/// The change of page clears the banner, but not what is wrong with the month that is opened.
#[tokio::test]
async fn an_unreadable_month_is_told_when_its_day_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_page(dir.path(), NOBODY);
    let folder = dir.path().join("work_days");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("2026-05.json"), "cake").unwrap();
    app.notices.add(Topic::Files, "an older problem");
    drop(start(&mut app, BookingsMsg::DayOpened(d(5, 29))));
    let banner = app.notices.text().unwrap();
    assert!(!banner.contains("older"), "{banner}");
    assert_eq!(
        (app.work_day_store.year, app.work_day_store.month),
        (2026, 5)
    );
}

/// Only the own rows have the arrow.
#[tokio::test]
async fn bookings_of_others_open_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let texts = whole(&app, 520.0).await;
    let (arrow, own) = (all(&texts, "›"), all(&texts, "You"));
    assert_eq!((arrow.len(), own.len()), (1, 1), "{texts:?}");
    assert_eq!(arrow[0].y.to_bits(), own[0].y.to_bits());
}

#[tokio::test]
async fn a_project_that_fails_is_named_and_the_others_are_shown() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|request, count| {
        if project_of(request) == CENTER && count < 6 {
            (500, "GLaDOS is busy".into())
        } else {
            june(request)
        }
    });
    let mut app = on_page(dir.path(), &url);
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let texts = shown(&app).await;
    assert!(has(&texts, "Try again"), "{texts:?}");
    assert!(!has(&texts, "No bookings in this period."), "{texts:?}");

    // It is asked for again when the page is opened again.
    let of_center = |log: &Log| paths(log).iter().filter(|p| p.contains("=20&")).count();
    let before = of_center(&log);
    for page in [Page::Settings, Page::Bookings] {
        run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
    }
    assert!(of_center(&log) > before);

    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    assert_eq!(listed(&app), [1, 2, 3]);
    let texts = shown(&app).await;
    let failure = texts.iter().find(|t| t.starts_with("Enrichment Center: "));
    let failure = failure.unwrap();
    for private in ["127.0.0.1", "project_id", "busy"] {
        assert!(!failure.contains(private), "{failure}");
    }
    assert!(!app.is_loading(&Page::Bookings) && app.notices.text().is_none());

    // It is asked for again with the button.
    while !app.bookings.failed().is_empty() {
        act(&mut app, BookingsMsg::Refresh).await;
    }
    assert_eq!(listed(&app), [1, 2, 4, 3, 5]);
    assert!(!has(&shown(&app).await, "Try again"));
}

/// Without a date it would be missing in the sums, so the project counts as failed.
#[tokio::test]
async fn a_booking_without_a_date_is_not_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[json(1, CHAMBER, "soon", ME, 1.0, "")]));
    let mut app = on_page(dir.path(), &url);
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let wanted = Failed {
        projects: vec!["Test Chamber 17".into()],
        reason: "Harvest sent a booking without a date.".into(),
    };
    assert_eq!(app.bookings.failed(), [wanted]);
}

#[tokio::test]
async fn the_page_says_what_it_waits_for_and_when_there_is_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| entry_list(&[]));
    let mut app = on_page(dir.path(), &url);
    let load = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    assert!(has(&shown(&app).await, "Loading…"));
    finish(&mut app, load).await;
    let texts = shown(&app).await;
    assert!(has(&texts, "No bookings in this period."), "{texts:?}");
    assert!(!has(&texts, "Loading…"), "{texts:?}");
}

#[tokio::test]
async fn the_page_says_when_only_own_bookings_are_seen() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    let of_this = "You see only your own bookings of this project.";
    act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
    assert!(has(&shown(&app).await, of_this));
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let texts = shown(&app).await;
    let named = "You see only your own bookings of Cake fund.";
    assert!(has(&texts, named) && !has(&texts, of_this), "{texts:?}");

    // A manager and an administrator see all, and of a project without an assignment nobody
    // here knows.
    act(&mut app, BookingsMsg::ProjectRemoved(CAKE)).await;
    assert_eq!(app.access_notes(), [""; 0]);
    act(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
    app.harvest_user_is_admin = true;
    assert_eq!(app.access_notes(), [""; 0]);
    app.harvest_user_is_admin = false;
    app.assignments.clear();
    assert_eq!(app.access_notes(), [""; 0]);
}

#[tokio::test]
async fn people_are_told_apart_and_nobody_is_without_a_name() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| {
        let of = |id, user, name| json(id, CHAMBER, "2026-06-17", (user, name), 1.0, "x");
        entry_list(&[
            of(2, 11, "Chell"),
            of(3, 12, "chell"),
            of(4, 13, "Chell"),
            of(5, 14, " "),
            of(6, 15, ""),
            of(7, 1, "Doug Rattmann"),
        ])
    });
    let mut app = on_page(dir.path(), &url);
    app.team_settings.members = vec![team_member(15, "Wheatley")];
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let people = app.bookings.people.iter();
    let people: Vec<_> = people.map(|p| (p.whose, &*p.label)).collect();
    let wanted = [
        (Whose::Everyone, "Everyone"),
        (Whose::You, "You"),
        (Whose::Other(11), "Chell"),
        (Whose::Other(12), "chell (2)"),
        (Whose::Other(13), "Chell (3)"),
        (Whose::Other(14), "Unnamed person"),
        (Whose::Other(15), "Wheatley"),
    ];
    assert_eq!(people, wanted);
}

/// The page shows the user's own access, so it is closed while they see as somebody else.
#[tokio::test]
async fn the_page_is_closed_while_a_member_is_viewed() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    drop(start(&mut app, BookingsMsg::ProjectChosen(CHAMBER)));
    app.bookings.stale = true;
    app.page = Page::Day;
    app.impersonating = Some(CHELL.0);
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Bookings))).await;
    assert_eq!(app.page, Page::Day);
    let asked = paths(&log);
    assert!(
        !asked.iter().any(|p| p.contains("project_id=")),
        "{asked:?}"
    );
}

/// Without a known user nothing says which bookings are the user's own.
#[tokio::test]
async fn an_unknown_user_is_asked_for_first() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|request, _| match &*request.path {
        "/users/me" => (500, String::new()),
        _ => june(request),
    });
    let mut app = on_page(dir.path(), &url);
    app.harvest_user_id = None;
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    assert_eq!(paths(&log), ["/users/me"]);
    assert!(!app.is_loading(&Page::Bookings) && app.notices.text().is_some());
    assert_eq!(app.bookings.load(), Load::NotLoaded);
}

/// Every row has its columns at the same place, the hours end below each other, and all is inside
/// the window.
#[tokio::test]
async fn the_columns_are_below_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    for width in [520.0, 480.0] {
        let texts = whole(&app, width).await;
        let inside = |b: &Rectangle| b.x >= 0.0 && b.x + b.width <= width;
        assert!(texts.iter().all(|(_, b)| inside(b)), "{width}: {texts:?}");
        let tasks = all(&texts, "Turret QA");
        assert_eq!(tasks.len(), 5);
        assert!(
            tasks.iter().all(|b| (b.x - tasks[0].x).abs() < 0.5),
            "{tasks:?}"
        );
        // The sum of all, of a day, and of a booking.
        let ends = ["9:15", "4:00", "1:30", "0:30"].map(|hours| {
            let found = all(&texts, hours);
            assert_eq!(found.len(), 1, "{hours}: {texts:?}");
            found[0].x + found[0].width
        });
        assert!(
            ends.iter().all(|end| (end - ends[0]).abs() < 0.5),
            "{ends:?}"
        );
        let people = ["You", "Wednesday, 17.06.2026"].map(|text| all(&texts, text)[0].x);
        assert_eq!(people[0].to_bits(), people[1].to_bits());
    }
}

#[tokio::test]
async fn a_row_says_all_there_is_to_know() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let texts: Vec<_> = whole(&app, 520.0).await.into_iter().map(|t| t.0).collect();
    for part in [
        "Portal calibration",
        "Timer is running",
        "No note",
        "GLaDOS",
    ] {
        assert!(has(&texts, part), "{part}: {texts:?}");
    }
    let named = |texts: &[String]| texts.iter().filter(|t| *t == "Test Chamber 17").count();
    assert_eq!(named(&texts), 0, "with one project its chip says it");
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let texts: Vec<_> = whole(&app, 520.0).await.into_iter().map(|t| t.0).collect();
    assert_eq!(named(&texts), 3);
}

/// 5000 bookings of nine people.
fn many() -> Vec<Booking> {
    let booking = |id: i64| {
        let date = d(6, 30).add_days(-(id / 7)).unwrap().iso();
        let text = json(id + 2, CHAMBER, &date, (id % 9 + 10, "Chell"), 0.5, "x");
        Booking::new(serde_json::from_str(&text).unwrap()).unwrap()
    };
    (0..5000).map(booking).collect()
}

/// The first 200 are shown, the sums are those of all.
#[tokio::test]
async fn many_bookings_are_shown_in_parts() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_page(dir.path(), NOBODY);
    drop(start(&mut app, BookingsMsg::ProjectChosen(CHAMBER)));
    let answers = vec![(CHAMBER, Ok(many()))];
    let number = app.bookings.number;
    act(&mut app, BookingsMsg::Loaded(number, answers)).await;
    let rows = |texts: &[(String, Rectangle)]| all(texts, "Turret QA").len();
    let texts = texts_in(app.view(window::Id::unique()), 520.0).await;
    assert_eq!(rows(&texts), 200);
    assert_eq!(all(&texts, "2500:00").len(), 1);
    assert_eq!(all(&texts, "5000 bookings · 9 people").len(), 1);
    assert_eq!(all(&texts, "Show more").len(), 1);
    act(&mut app, BookingsMsg::ShowMore).await;
    let texts = texts_in(app.view(window::Id::unique()), 520.0).await;
    assert_eq!(rows(&texts), 400);
    act(&mut app, BookingsMsg::PersonChosen(Whose::Other(10))).await;
    let texts = texts_in(app.view(window::Id::unique()), 520.0).await;
    assert_eq!(rows(&texts), 200, "from the beginning");
}

/// The bookings of others are in memory only: not in a text that somebody may log either.
#[tokio::test]
async fn debug_texts_name_nobody_and_quote_no_note() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    let load = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    let answers = messages(load).await;
    let answer = format!("{answers:?}");
    finish(&mut app, Task::batch(answers.into_iter().map(Task::done))).await;
    let page = &app.bookings;
    assert_eq!(listed(&app), [1, 2, 3]);
    for debug in [answer, format!("{:?}{:?}", page.bookings, page.people)] {
        for part in ["Chell", "GLaDOS", "cake", "Portal calibration"] {
            let debug = debug.to_lowercase();
            assert!(!debug.contains(&part.to_lowercase()), "{part}: {debug}");
        }
    }
}

/// The same list is in the form of a budget.
#[tokio::test]
async fn the_list_says_when_more_projects_match() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_page(dir.path(), NOBODY);
    let chamber = |id: i64| assignment(100 + id, &format!("Test Chamber {id:02}"), 5);
    app.assignments = (0..7).map(chamber).collect();
    app.project_tracking.managed.clear();
    let form = |msg| Message::ProjectTracking(msg);
    let more = "More projects match. Type more of the name.";
    for (query, count) in [("chamber", 7), ("chamber 0", 7), ("06", 1)] {
        drop(start(
            &mut app,
            BookingsMsg::ProjectQueryChanged(query.into()),
        ));
        app.page = Page::Bookings;
        assert_eq!(has(&shown(&app).await, more), count > 6, "{query}");

        app.page = Page::ProjectTracking;
        drop(app.update(form(ProjectTrackingMsg::ShowForm)));
        let query = ProjectTrackingMsg::ProjectQueryChanged(query.into());
        drop(app.update(form(query)));
        assert_eq!(has(&shown(&app).await, more), count > 6, "{count}");
    }
    app.assignments.pop();
    drop(start(
        &mut app,
        BookingsMsg::ProjectQueryChanged("chamber".into()),
    ));
    app.page = Page::Bookings;
    let texts = shown(&app).await;
    assert!(!has(&texts, more), "these are all: {texts:?}");
}

/// The form offers managed projects, so it also knows their names.
#[tokio::test]
async fn a_budget_with_a_managed_project_keeps_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let app = on_page(dir.path(), NOBODY);
    let projects = app.budget_form_projects(&[CENTER, 99]);
    let names: Vec<_> = projects
        .iter()
        .map(|(_, name, client)| (&**name, &**client))
        .collect();
    assert_eq!(
        names,
        [
            ("Enrichment Center", "Aperture Science"),
            ("Project 99", "not assigned to you")
        ]
    );
}
