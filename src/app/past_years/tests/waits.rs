//! What happens after an error, and what ends the wait.

use super::*;
use crate::app::harvest_stub::{self, Request, run};
use crate::app::tests::team_member;

const NO_LINES: [&str; 0] = [];

fn since_2022() -> Date {
    d(2022, 3, 1)
}

#[tokio::test]
async fn after_an_error_the_next_try_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (500, String::new()));
    let mut app = app_since(dir.path(), &url, since_2022());
    load(&mut app).await;
    let mut tries = Vec::new();
    for minutes in [4, 5, 64, 65, 124, 125] {
        let before = log.all().len();
        tick_after(&mut app, minutes);
        load(&mut app).await;
        tries.push((minutes, log.all().len() - before));
        assert_eq!(state(&app, OWN, 2026), Load::YearsMissing);
        assert_eq!(lines(&app).len(), 1, "{:?}", lines(&app));
    }
    let expected = [(4, 0), (5, 1), (64, 0), (65, 1), (124, 0), (125, 1)];
    assert_eq!(tries, expected);
}

/// Else the wait would last as long as the clock was wrong.
#[tokio::test]
async fn a_clock_that_was_set_back_ends_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (500, String::new()));
    let mut app = app_since(dir.path(), &url, since_2022());
    tick_after(&mut app, 180);
    load(&mut app).await;
    let mut requests = vec![log.all().len()];
    for minutes in [181, 0, 1] {
        tick_after(&mut app, minutes);
        load(&mut app).await;
        requests.push(log.all().len());
    }
    assert_eq!(requests, [1, 1, 2, 2]);
}

/// The first message of a day often comes from a computer that wakes up.
#[tokio::test]
async fn a_new_day_without_a_network_keeps_the_bookings_of_yesterday() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, is_down) = stub_with_outage(8.0);
    let mut app = app_since(dir.path(), &url, since_2022());
    load(&mut app).await;
    is_down.store(true, Ordering::Relaxed);
    let next_day = d(2026, 12, 27);
    let mut requests = Vec::new();
    for minute in [0, 4, 5] {
        tick(&mut app, next_day, 7, minute);
        load(&mut app).await;
        requests.push(log.all().len());
        assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
        assert_eq!(hours_in(&app, OWN, 2025), 8.0);
        assert_eq!(lines(&app).len(), 1, "{:?}", lines(&app));
    }
    assert_eq!(requests, [2, 2, 3]);

    // Only an answer ends it.
    is_down.store(false, Ordering::Relaxed);
    tick(&mut app, next_day, 8, 5);
    load(&mut app).await;
    load(&mut app).await;
    assert_eq!(log.all().len(), 4);
    assert_eq!(lines(&app), NO_LINES);
}

#[tokio::test]
async fn a_late_booking_whose_answer_fails_is_read_later() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, is_down) = stub_with_outage(8.0);
    let mut app = app_since(dir.path(), &url, since_2022());
    load(&mut app).await;
    is_down.store(true, Ordering::Relaxed);
    app.follow_own_booking(d(2025, 3, 3));
    load(&mut app).await;
    assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
    is_down.store(false, Ordering::Relaxed);
    load(&mut app).await;
    assert_eq!(log.all().len(), 2, "it waits");
    tick_after(&mut app, 5);
    load(&mut app).await;
    load(&mut app).await;
    assert_eq!(log.all().len(), 3, "read once more");
}

/// How many requests there are after `message`, which comes when the years are loaded, and after
/// the same again, which comes when a try has failed.
async fn requests_after(who: Person, message: Message) -> [usize; 3] {
    let dir = tempfile::tempdir().unwrap();
    let (url, log, is_down) = stub_with_outage(8.0);
    let start_of = |person| (who == person).then(since_2022);
    let mut app = app_since(dir.path(), &url, start_of(OWN));
    lead(&mut app, vec![member(9, "Wheatley", start_of(WHEATLEY))]);
    load(&mut app).await;
    is_down.store(true, Ordering::Relaxed);
    send(&mut app, message.clone());
    load(&mut app).await;
    let after_it = log.all().len();
    load(&mut app).await;
    let in_the_wait = log.all().len();
    send(&mut app, message);
    load(&mut app).await;
    [after_it, in_the_wait, log.all().len()]
}

#[tokio::test]
async fn what_the_user_does_reads_the_years_again_without_a_wait() {
    for (who, message) in [
        (OWN, Message::Stats(StatsMsg::Refresh)),
        (OWN, Message::Vacation(VacationMsg::Refresh)),
        (OWN, Message::Settings(SettingsMsg::CarryoverReset)),
        (WHEATLEY, Message::Team(TeamMsg::Refresh)),
        (WHEATLEY, Message::Team(TeamMsg::CarryoverReset(9))),
    ] {
        let case = format!("{message:?}");
        assert_eq!(requests_after(who, message).await, [2, 2, 3], "{case}");
    }
}

#[tokio::test]
async fn an_opened_page_does_not_read_the_years_again() {
    for (who, page) in [(OWN, Page::Stats), (WHEATLEY, Page::Team)] {
        let open = Message::Nav(NavMsg::PageChanged(page));
        assert_eq!(requests_after(who, open).await, [1, 1, 1], "{who:?}");
    }
}

/// A start day typed wrong can make the request fail.
#[tokio::test]
async fn other_years_do_not_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|request, _| {
        if request.path.contains("from=1990") {
            (500, String::new())
        } else {
            no_entries()
        }
    });
    let mut app = app_since(dir.path(), &url, d(1990, 3, 1));
    load(&mut app).await;
    assert_eq!(lines(&app).len(), 1);
    app.own_mut().first_work_day = Some(since_2022());
    load(&mut app).await;
    let last = asked(&log).pop();
    assert_eq!(last, Some(span(1, "2022-01-01", "2025-12-31")));
    assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
    assert_eq!(lines(&app), NO_LINES);
}

#[tokio::test]
async fn the_line_goes_when_nothing_is_missing_any_more() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| (500, String::new()));
    let mut app = app_since(dir.path(), &url, since_2022());
    load(&mut app).await;
    assert_eq!(lines(&app).len(), 1);
    app.own_mut().first_work_day = Some(d(2026, 3, 1));
    load(&mut app).await;
    assert_eq!(lines(&app), NO_LINES);
}

/// The clock tries again and again; the user has read it.
#[tokio::test]
async fn a_closed_line_stays_closed_until_the_user_asks() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| (500, String::new()));
    let mut app = app_since(dir.path(), &url, since_2022());
    load(&mut app).await;
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    tick_after(&mut app, 5);
    load(&mut app).await;
    assert_eq!(lines(&app), NO_LINES);
    send(&mut app, Message::Stats(StatsMsg::Refresh));
    load(&mut app).await;
    assert_eq!(lines(&app).len(), 1);
}

/// The user connects again, for example after a refused token.
#[tokio::test]
async fn a_new_token_does_not_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (401, String::new()));
    let mut app = signed_in(dir.path(), &url);
    load(&mut app).await;
    load(&mut app).await;
    assert_eq!(log.all().len(), 1);
    connect_again(&mut app);
    load(&mut app).await;
    assert_eq!(log.all().len(), 2);
}

/// The answer to the old token comes when the new one is in use.
#[tokio::test]
async fn a_late_answer_to_the_old_token_says_nothing_and_starts_no_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (401, String::new()));
    let mut app = signed_in(dir.path(), &url);
    let task = app.load_missing_years();
    let late = messages(task).await;
    connect_again(&mut app);
    arrive(&mut app, late);
    assert_eq!(lines(&app), NO_LINES);
    load(&mut app).await;
    assert_eq!(log.all().len(), 2);
}

/// The app of user 7 of account 1, who [`accepted`] connects.
fn signed_in(dir: &Path, url: &str) -> EasyHarvest {
    let mut app = app_since(dir, url, since_2022());
    app.harvest_user_id = Some(7);
    app.hosts = Hosts::Stub(url.to_owned());
    app
}

fn connect_again(app: &mut EasyHarvest) {
    let accepted = accepted(app, 1);
    drop(app.update(accepted));
    // The profile is on its way.
    assert_eq!(app.harvest_user_id.replace(7), None);
}

#[tokio::test]
async fn a_new_day_asks_at_once_during_the_wait_of_an_hour_and_begins_with_five_minutes() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (500, String::new()));
    let mut app = app_since(dir.path(), &url, since_2022());
    let (today, tomorrow) = (d(2026, 12, 26), d(2026, 12, 27));
    let mut requests = Vec::new();
    for (date, hour, minute) in [
        (today, 23, 50),
        (today, 23, 55),
        (tomorrow, 0, 0),
        (tomorrow, 0, 4),
        (tomorrow, 0, 5),
    ] {
        tick(&mut app, date, hour, minute);
        load(&mut app).await;
        requests.push(log.all().len());
    }
    assert_eq!(requests, [1, 2, 3, 3, 4]);
}

/// The computer slept while the request was on its way.
#[tokio::test]
async fn an_error_from_the_day_before_starts_no_wait() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (500, String::new()));
    let mut app = app_since(dir.path(), &url, since_2022());
    let task = app.load_missing_years();
    let late = messages(task).await;
    tick(&mut app, d(2026, 12, 27), 7, 0);
    assert!(!app.is_running(AccountRequest::PastYears(OWN)));
    arrive(&mut app, late);
    assert_eq!(lines(&app), NO_LINES);
    load(&mut app).await;
    assert_eq!(log.all().len(), 2);
}

/// Its line went with the banner of the old folder, so a new one says it again.
#[tokio::test]
async fn another_folder_does_not_wait() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut there = app_since(other.path(), NOBODY, since_2022());
    assert!(there.save_settings_or_warn());
    there.write_facts();
    let (url, log) = stub(|_, _| (500, String::new()));
    let mut app = app_since(dir.path(), &url, since_2022());
    assert!(app.save_settings_or_warn());
    app.write_facts();
    load(&mut app).await;
    use_folder(&mut app, other.path());
    assert_eq!(lines(&app), NO_LINES);
    load(&mut app).await;
    assert_eq!(log.all().len(), 2);
    assert_eq!(lines(&app).len(), 1);
}

/// The card of one member could not be loaded: a click on the tray asks for that one alone.
#[tokio::test]
async fn only_a_card_that_failed_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|request, _| {
        if request.path.contains("user_id=7") {
            (500, String::new())
        } else {
            entry_list(&[])
        }
    });
    let mut app = connected(dir.path(), &url);
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![team_member(7, "Wheatley"), team_member(9, "Sam")];
    app.know_everybody();
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Team))).await;
    let users = |from: usize| -> Vec<i64> {
        let requests = log.all().split_off(from).into_iter();
        let is_of_card = |request: &Request| {
            ["user_id=", "from="]
                .iter()
                .all(|part| request.path.contains(part))
        };
        let of_cards = requests.filter(is_of_card);
        let of_cards = of_cards.map(|request| harvest_stub::asked(&request).0);
        of_cards.collect()
    };
    let mut both = users(0);
    let before = log.all().len();
    both.sort_unstable();
    assert_eq!(both, [7, 9]);
    run(&mut app, Message::TrayToggle).await;
    assert_eq!(users(before), [7]);
}
