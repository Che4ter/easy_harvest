//! What the pages show with the past years, while they are on their way and when they did not come.

use super::*;
use crate::app::drawn::shown;
use crate::app::harvest_stub::{Request, card_arrives, overtime_answer, run, shown_year};
use crate::app::pensum::entry_mut;
use crate::app::pensum::tests::save_change;
use easy_harvest_core::state::employment::{CarriedVacation, Figure, FigureOrigin};

const LOADING: &str = "Loading earlier years…";
const MISSING: &str = "Earlier years are missing";
const NOT_LOADED: [&str; 2] = [
    "Could not load the earlier years: The connection to Harvest broke off.",
    "Could not load the earlier years of Wheatley: The connection to Harvest broke off.",
];

/// Ten hours on each of the last three working days of 2025, and nothing in 2026.
fn last_days(request: &Request, _: usize) -> (u16, String) {
    if !request.path.contains("from=2025") {
        return no_entries();
    }
    let days = ["2025-12-29", "2025-12-30", "2025-12-31"];
    entry_list(&days.map(|day| booked_json(day, 10.0, 1)))
}

/// Opens `page` and waits for everything that it and the past years ask for.
async fn open(app: &mut EasyHarvest, page: Page) -> Vec<String> {
    run(app, Message::Nav(NavMsg::PageChanged(page))).await;
    shown(app).await
}

/// What stands behind `label` on the page.
fn behind<'a>(texts: &'a [String], label: &str) -> &'a str {
    let at = texts.iter().position(|text| text == label);
    let at = at.unwrap_or_else(|| panic!("no {label}: {texts:?}"));
    &texts[at + 1]
}

fn count(texts: &[String], wanted: &str) -> usize {
    texts.iter().filter(|text| *text == wanted).count()
}

/// New Year's Eve is half a day: 30 hours are booked and 20.5 expected.
#[tokio::test]
async fn the_overtime_page_starts_with_what_the_years_before_left() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(last_days);
    let mut app = app_since(dir.path(), &url, d(2025, 12, 29));
    app.settings.total_weekly_hours = 41.0;
    let texts = open(&mut app, Page::Stats).await;
    assert_eq!(behind(&texts, "Carryover from last year"), "+9.50h");
}

/// 25 days a year, and of those of 2025 three are booked.
#[tokio::test]
async fn the_vacation_page_counts_the_days_of_the_years_before() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(last_days);
    let mut app = app_since(dir.path(), &url, d(2025, 1, 1));
    app.settings.total_weekly_hours = 50.0;
    app.set_days(Person::Own, 25);
    app.settings.holiday_task_ids = vec![1];
    let texts = open(&mut app, Page::Vacation).await;
    let left = "+ 22.00d (220.00h) carried over from 2025";
    assert!(texts.iter().any(|text| text.contains(left)), "{texts:?}");
}

/// The members are read one after the other, and each card has its figures as soon as its own years
/// are there.
#[tokio::test]
async fn a_card_shows_loading_until_the_years_of_the_member_are_there() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, None);
    let names = ["Wheatley", "Doug", "Cave", "Caroline", "Rick"];
    let team = (9..19).map(|id| {
        let name = names.get(usize::try_from(id - 9).unwrap());
        member(id, name.unwrap_or(&"Turret"), d(2024, 1, 1))
    });
    lead(&mut app, team.collect());
    app.page = Page::Team;
    for id in 9..19 {
        card_arrives(&mut app, id, &[]);
    }
    for loaded in 0..10 {
        let texts = shown(&app).await;
        let progress = format!("{LOADING} {loaded} of 10");
        assert_eq!(count(&texts, &progress), 1, "{texts:?}");
        assert_eq!(count(&texts, LOADING), 10 - loaded, "{texts:?}");
        assert_eq!(count(&texts, "Vacation remaining"), loaded, "{texts:?}");
        load(&mut app).await;
    }
    let texts = shown(&app).await;
    assert_eq!(count(&texts, "Vacation remaining"), 10, "{texts:?}");
    assert!(!texts.iter().any(|text| text.contains(LOADING)));
}

/// Each place says that the years are on their way, then that they are missing, and has its figures
/// once Harvest answers again.
#[tokio::test]
async fn each_page_says_what_became_of_the_years_before() {
    for page in [Page::Stats, Page::Vacation, Page::Team] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _, is_down) = stub_with_outage(0.0);
        let mut app = app_since(dir.path(), &url, d(2024, 1, 1));
        app.settings.holiday_task_ids = vec![1];
        lead(&mut app, vec![member(9, "Wheatley", d(2024, 1, 1))]);
        let client = app.client.take();
        send(&mut app, Message::Nav(NavMsg::PageChanged(page.clone())));
        app.client = client;
        overtime_and_vacation_are_there(&mut app);
        let texts = shown(&app).await;
        assert_eq!(count(&texts, LOADING), 1, "{page:?}: {texts:?}");

        is_down.store(true, Ordering::Relaxed);
        load(&mut app).await;
        load(&mut app).await;
        let texts = shown(&app).await;
        assert_eq!(count(&texts, MISSING), 1, "{page:?}: {texts:?}");
        assert_eq!(count(&texts, LOADING), 0, "{page:?}: {texts:?}");
        assert!(texts.iter().any(|text| text.ends_with("Refresh")));
        assert_eq!(lines(&app), NOT_LOADED, "{page:?}");

        is_down.store(false, Ordering::Relaxed);
        let refresh = match page {
            Page::Stats => Message::Stats(StatsMsg::Refresh),
            Page::Vacation => Message::Vacation(VacationMsg::Refresh),
            _ => Message::Team(TeamMsg::Refresh),
        };
        run(&mut app, refresh).await;
        let texts = shown(&app).await;
        assert_eq!(count(&texts, MISSING), 0, "{page:?}: {texts:?}");
        let is_of_member = |line: &String| line.contains("Wheatley");
        let mut lines = lines(&app).into_iter();
        let is_team = page == Page::Team;
        assert!(
            !lines.any(|line| is_of_member(&line) == is_team),
            "{page:?}"
        );
    }
}

/// The answers for this year, without a booking.
fn overtime_and_vacation_are_there(app: &mut EasyHarvest) {
    let overtime = overtime_answer(app, &[]);
    send(app, overtime);
    app.vacation.is_loaded = true;
    card_arrives(app, 9, &[]);
}

/// A figure needs no year before it. The years after it do.
#[tokio::test]
async fn the_cards_in_the_settings_show_the_figures_at_once() {
    for who in [OWN, WHEATLEY] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _, is_down) = stub_with_outage(0.0);
        let own_start = (who == OWN).then(|| d(2024, 1, 1));
        let mut app = app_since(dir.path(), &url, own_start);
        lead(&mut app, vec![member(9, "Wheatley", d(2024, 1, 1))]);
        app.write_facts_with(|history| {
            let taken_over = Figure {
                origin: FigureOrigin::Imported,
                vacation: CarriedVacation::Days(3.0),
                overtime_hours: 12.5,
            };
            let person = entry_mut(history, who).unwrap();
            person.figures.insert(2025, taken_over);
        })
        .unwrap();
        let figure = match who {
            OWN => ["3.00d (24.60h)", "+12.50h"],
            _ => ["3.00d (24.60h) vac", "+12.50h OT"],
        };
        let suffix = |text: &str| match who {
            OWN => [text.to_owned(), text.to_owned()],
            _ => [format!("{text} vac"), format!("{text} OT")],
        };
        send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Settings)));
        let has = |texts: &[String], wanted: &[String]| {
            for text in wanted {
                assert!(texts.contains(text), "{who:?}, {text}: {texts:?}");
            }
            for text in figure {
                assert_eq!(count(texts, text), 1, "{who:?}, {text}: {texts:?}");
            }
        };
        has(&shown(&app).await, &suffix("…"));
        is_down.store(true, Ordering::Relaxed);
        load(&mut app).await;
        load(&mut app).await;
        let texts = shown(&app).await;
        has(&texts, &suffix("not loaded"));
        assert!(!texts.contains(&suffix("…")[0]), "{who:?}: {texts:?}");
    }
}

#[tokio::test]
async fn a_changed_pensum_shows_at_once_without_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(last_days);
    let mut app = app_since(dir.path(), &url, d(2025, 12, 29));
    app.settings.total_weekly_hours = 41.0;
    open(&mut app, Page::Stats).await;
    let requests = asked(&log).len();
    save_change(&mut app, OWN, "50", "30.12.2025");
    load(&mut app).await;
    let carried = shown_year(&app).unwrap().balance.carryover_hours;
    assert!((carried - (30.0 - 8.2 - 6.15)).abs() < 1e-9, "{carried}");
    let texts = shown(&app).await;
    assert_eq!(behind(&texts, "Carryover from last year"), "+15.65h");
    assert_eq!(asked(&log).len(), requests);
}

/// The banner is emptied when a page is opened. A page that needs the years says the reason again,
/// each other message does not.
#[tokio::test]
async fn a_page_that_needs_the_years_says_again_why_they_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| (403, String::new()));
    let mut app = app_since(dir.path(), &url, d(2024, 1, 1));
    lead(&mut app, vec![member(9, "Wheatley", d(2024, 1, 1))]);
    load(&mut app).await;
    load(&mut app).await;
    let begins = |lines: Vec<String>| -> Vec<bool> {
        let own = "Could not load the earlier years:";
        lines.iter().map(|line| line.starts_with(own)).collect()
    };
    for (page, own_lines) in [
        (Page::Day, vec![]),
        (Page::Stats, vec![true]),
        (Page::Day, vec![]),
        (Page::Vacation, vec![true]),
        (Page::Team, vec![false]),
        (Page::Settings, vec![true, false]),
    ] {
        send(&mut app, Message::Nav(NavMsg::PageChanged(page.clone())));
        let mut said = begins(lines(&app));
        said.sort_by_key(|is_own| !is_own);
        assert_eq!(said, own_lines, "{page:?}");
        tick_after(&mut app, 1);
        assert_eq!(lines(&app).len(), own_lines.len(), "{page:?}: once");
    }
}

/// The bookings of yesterday count on, and the page says that they are not of today.
#[tokio::test]
async fn a_page_with_the_bookings_of_yesterday_says_so_when_it_is_opened() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _, is_down) = stub_with_outage(5.0);
    let mut app = app_since(dir.path(), &url, d(2025, 1, 1));
    load(&mut app).await;
    is_down.store(true, Ordering::Relaxed);
    tick(&mut app, d(2026, 12, 27), 8, 0);
    load(&mut app).await;
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Stats)));
    assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
    assert_eq!(lines(&app).len(), 1);
}
