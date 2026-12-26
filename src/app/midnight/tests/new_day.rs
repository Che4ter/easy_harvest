//! Pages that count up to today, when the day changes while they are open. Harvest has to be asked
//! again: the bookings that are there are those of the day before.

use super::*;
use crate::app::AccountRequest;
use crate::app::drawn::texts_of;
use crate::app::harvest_stub::{
    NO_ANSWER, asked, client, entry_json, entry_list, finish, shown_card, shown_year, stub,
};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::state::team::TeamMember;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const WHEATLEY: i64 = 9;

/// Harvest with what somebody has booked up to the day of December 2025 that the number says, and
/// for 2026 a day of work and one of vacation in July. Everything has 8.2 hours.
struct Harvest {
    url: String,
    booked_until: Arc<AtomicUsize>,
    is_down: Arc<AtomicBool>,
}

fn harvest(booked_until: usize) -> Harvest {
    let booked_until = Arc::new(AtomicUsize::new(booked_until));
    let is_down = Arc::new(AtomicBool::new(false));
    let (until, down) = (Arc::clone(&booked_until), Arc::clone(&is_down));
    let (url, _) = stub(move |request, _| {
        if down.load(Ordering::Relaxed) {
            return NO_ANSWER;
        }
        if request.path.contains("approval_status") {
            return entry_list(&[]);
        }
        let new_year = [
            entry_json(101, "2026-01-05", 8.2, 1, false),
            entry_json(102, "2026-07-01", 8.2, 99, false),
        ];
        let days = 1..=until.load(Ordering::Relaxed);
        let december = days.map(|day| {
            let id = i64::try_from(day).unwrap();
            entry_json(id, &format!("2025-12-{day:02}"), 8.2, 1, false)
        });
        match *asked(request).1.start() {
            2025 => entry_list(&december.collect::<Vec<_>>()),
            2026 => entry_list(&new_year),
            _ => entry_list(&[]),
        }
    });
    Harvest {
        url,
        booked_until,
        is_down,
    }
}

/// `page` on `day` of December 2025, with everything loaded. The user and Wheatley began on
/// 1 December.
async fn open_on(dir: &Path, harvest: &Harvest, page: Page, day: u32) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.harvest_user_id = Some(1);
    app.client = Some(client(&harvest.url));
    app.settings.total_weekly_hours = 41.0;
    app.settings.holiday_task_ids = vec![99];
    app.own_mut().first_work_day = Some(d(2025, 12, 1));
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![TeamMember {
        harvest_user_id: WHEATLEY,
        display_name: "Wheatley".into(),
        old_work_percentage: 1.0,
        old_vacation_days_per_year: 25,
        holiday_task_ids: vec![99],
        old_first_work_day: Some(d(2025, 12, 1)),
        old_carryover: std::collections::BTreeMap::new(),
        overtime_adjustments: OvertimeAdjustmentStore::default(),
    }];
    assert!(app.save_settings_or_warn() && app.save_team_or_warn());
    app.clock = at_utc(d(2025, 12, day), 12, 0);
    app.current_date = d(2025, 12, 1);
    tick(&mut app);
    let task = app.update(Message::Nav(NavMsg::PageChanged(page)));
    finish(&mut app, task).await;
    app
}

/// The balance on `page` without what was carried over; `None` while it has none.
fn balance(app: &EasyHarvest, page: &Page) -> Option<f64> {
    let balance = if *page == Page::Stats {
        shown_year(app)?.balance
    } else {
        shown_card(app, WHEATLEY)?.balance
    };
    let hours = balance.total_balance - balance.carryover_hours;
    // To a hundredth, without a negative zero.
    Some((hours * 100.0).round() / 100.0 + 0.0)
}

/// Wednesday to Thursday, 10 and 11 December. The weekend of 6 and 7 December is booked too.
#[tokio::test]
async fn a_new_day_reads_the_open_page_again() {
    for page in [Page::Team, Page::Stats] {
        let dir = tempfile::tempdir().unwrap();
        let harvest = harvest(10);
        let mut app = open_on(dir.path(), &harvest, page.clone(), 10).await;
        let before = Some(16.4);
        assert_eq!(balance(&app, &page), before, "{page:?}");

        harvest.booked_until.store(11, Ordering::Relaxed);
        app.clock = at_utc(d(2025, 12, 11), 18, 0);
        let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
        assert_eq!(balance(&app, &page), None, "{page:?}, on its way");
        finish(&mut app, task).await;
        assert_eq!(balance(&app, &page), before, "{page:?}");
        let last = if page == Page::Stats {
            shown_year(&app).unwrap().balance.period.total_hours
        } else {
            shown_card(&app, WHEATLEY)
                .unwrap()
                .balance
                .period
                .total_hours
        };
        assert!((last - 11.0 * 8.2).abs() < 1e-9, "{page:?}: {last}");
    }
}

/// A year that nobody asked for yet has no figures: those of the year before say nothing about it.
#[tokio::test]
async fn a_new_year_counts_with_its_own_bookings() {
    for page in [Page::Team, Page::Stats] {
        let dir = tempfile::tempdir().unwrap();
        let harvest = harvest(31);
        let mut app = open_on(dir.path(), &harvest, page.clone(), 31).await;
        assert!(balance(&app, &page).is_some(), "{page:?}");

        // The window was closed for a week.
        app.clock = at_utc(d(2026, 1, 8), 8, 0);
        let task = app.update(Message::TrayToggle);
        assert_eq!(balance(&app, &page), None, "{page:?}, on its way");
        finish(&mut app, task).await;
        // Five working days since 2 January, and one is booked.
        assert_eq!(balance(&app, &page), Some(-32.8), "{page:?}");
        if page == Page::Team {
            let vacation = shown_card(&app, WHEATLEY).unwrap().vacation;
            assert!((vacation.days_taken - 1.0).abs() < 1e-9, "{vacation:?}");
        }
    }
}

/// The computer wakes up without a network: the page goes on counting up to the day its bookings
/// are of, so it misses no hours that it does not know. The next look at the window tries again.
#[tokio::test]
async fn a_page_that_could_not_be_read_on_the_new_day_is_read_with_the_window() {
    for page in [Page::Team, Page::Stats] {
        let dir = tempfile::tempdir().unwrap();
        let harvest = harvest(10);
        let mut app = open_on(dir.path(), &harvest, page.clone(), 10).await;
        harvest.is_down.store(true, Ordering::Relaxed);
        app.clock = at_utc(d(2025, 12, 12), 8, 0);
        let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
        finish(&mut app, task).await;
        assert_eq!(balance(&app, &page), Some(16.4), "{page:?}");

        harvest.is_down.store(false, Ordering::Relaxed);
        let task = app.update(Message::TrayToggle);
        finish(&mut app, task).await;
        assert_eq!(balance(&app, &page), Some(0.0), "{page:?}");
        // What is there is of today, so the window asks for nothing again.
        drop(app.update(Message::TrayToggle));
        let is_running = app.is_running(AccountRequest::Overtime)
            || app.is_running(AccountRequest::Member(WHEATLEY));
        assert!(!is_running, "{page:?}");
    }
}

/// The figures are known, so the error stands above them and not in their place.
#[tokio::test]
async fn a_card_that_could_not_be_read_on_the_new_day_keeps_its_figures() {
    let dir = tempfile::tempdir().unwrap();
    let harvest = harvest(10);
    let mut app = open_on(dir.path(), &harvest, Page::Team, 10).await;
    let error = "The connection to Harvest broke off.";
    for is_down in [false, true] {
        harvest.is_down.store(is_down, Ordering::Relaxed);
        app.clock = at_utc(d(2025, 12, if is_down { 11 } else { 10 }), 8, 0);
        let task = app.update(Message::WorkDay(WorkDayMsg::Tick));
        finish(&mut app, task).await;
        let drawn = texts_of(&app, 1000.0).await;
        let top_of = |shown: &str| {
            let found = drawn.iter().find(|(text, _)| text == shown);
            found.map(|(_, place)| place.y)
        };
        let hours = top_of("+16.40h").unwrap_or_else(|| panic!("{is_down}: {drawn:?}"));
        assert!(top_of("2.12d").is_some(), "{is_down}: {drawn:?}");
        let is_above = top_of(error).map(|top| top < hours);
        assert_eq!(is_above, is_down.then_some(true), "{drawn:?}");
    }
}
