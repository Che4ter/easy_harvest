//! Which answer counts, when something happens while it is on its way.

use super::*;

/// Each answer has another number of hours, so the test can tell which one counts.
fn counting() -> (String, Log) {
    stub(|_, count| {
        let hours = f64::from(u32::try_from(count).unwrap());
        entry_list(&[booked_json("2025-03-03", hours, 1)])
    })
}

/// The answer to the request of the Overtime page, on its way.
async fn overtime_on_its_way(app: &mut EasyHarvest) -> Vec<Message> {
    let task = app.load_stats();
    messages(task).await
}

#[tokio::test]
async fn an_own_booking_of_a_past_year_reads_them_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = counting();
    let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
    let task = app.load_missing_years();
    let before = messages(task).await;
    app.follow_own_booking(d(2025, 3, 3));
    arrive(&mut app, before);
    assert_eq!(years_of(&app, OWN), [0; 0], "from before the booking");
    load(&mut app).await;
    assert_eq!(hours_in(&app, OWN, 2025), 2.0);
    assert_eq!(log.all().len(), 2);

    // One of this year changes no past year.
    app.follow_own_booking(d(2026, 3, 3));
    load(&mut app).await;
    assert_eq!(log.all().len(), 2);
}

/// The requests of the pages and those for past years overtake each other.
#[tokio::test]
async fn an_older_answer_does_not_replace_a_newer_one() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = counting();
    let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
    offline(&mut app, |app| show_overtime_of(app, 2025));
    let page = overtime_on_its_way(&mut app).await;
    app.follow_own_booking(d(2025, 3, 3));
    load(&mut app).await;
    assert_eq!(hours_in(&app, OWN, 2025), 2.0);
    arrive(&mut app, page);
    assert_eq!(hours_in(&app, OWN, 2025), 2.0);
    load(&mut app).await;
    assert_eq!(log.all().len(), 2);
}

/// Its answer is there first, but from before the booking.
#[tokio::test]
async fn a_page_asked_before_a_booking_does_not_end_the_reading() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = counting();
    let mut app = app_since(dir.path(), &url, d(2025, 3, 1));
    offline(&mut app, |app| show_overtime_of(app, 2025));
    let page = overtime_on_its_way(&mut app).await;
    app.follow_own_booking(d(2025, 3, 3));
    arrive(&mut app, page);
    assert_eq!(hours_in(&app, OWN, 2025), 1.0);
    load(&mut app).await;
    assert_eq!(hours_in(&app, OWN, 2025), 2.0);
}

/// The app is open at midnight.
#[tokio::test]
async fn at_new_year_last_year_is_loaded_without_a_restart() {
    for is_page_loaded in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = stub(|_, _| no_entries());
        let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
        tick(&mut app, d(2026, 12, 31), 23, 50);
        load(&mut app).await;
        if is_page_loaded {
            assert_eq!(app.stats.year(), 2026);
            let page = app.load_stats();
            finish(&mut app, page).await;
            assert_eq!(years_of(&app, OWN), [2022, 2023, 2024, 2025, 2026]);
        }
        tick(&mut app, d(2027, 1, 1), 0, 1);
        assert_eq!(years_of(&app, OWN), [2022, 2023, 2024, 2025]);
        assert_eq!(state(&app, OWN, 2027), Load::LoadingYears);
        load(&mut app).await;
        let last = asked(&log).pop();
        assert_eq!(last, Some(span(1, "2022-01-01", "2026-12-31")));
        assert_eq!(state(&app, OWN, 2027), Load::Loaded(()));
    }
}

/// Asked for before midnight and answered after it: the last bookings of the year may be missing.
#[tokio::test]
async fn an_answer_that_crosses_new_year_is_no_past_year() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, d(2026, 3, 1));
    // An open form keeps the page on its year, and its request goes on.
    type_adjustment(&mut app, OWN, ["31.12.2026", "1", "Cake"]);
    let page = overtime_on_its_way(&mut app).await;
    tick(&mut app, d(2027, 1, 1), 0, 1);
    assert!(app.is_running(AccountRequest::Overtime));
    arrive(&mut app, page);
    assert!(!app.is_running(AccountRequest::Overtime));
    assert_eq!(years_of(&app, OWN), [0; 0]);
    assert_eq!(state(&app, OWN, 2027), Load::LoadingYears);
}

#[tokio::test]
async fn what_a_page_loads_of_a_past_year_counts() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, d(2025, 3, 1));
    offline(&mut app, |app| show_overtime_of(app, 2025));
    let page = app.load_stats();
    finish(&mut app, page).await;
    assert_eq!(state(&app, OWN, 2026), Load::Loaded(()));
    load(&mut app).await;
    assert_eq!(asked(&log), [span(1, "2025-01-01", "2025-12-31")]);
}

#[tokio::test]
async fn the_card_of_a_member_keeps_the_bookings_of_this_year() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, None);
    lead(&mut app, vec![member(9, "Wheatley", None)]);
    let card = app.load_team_member_stats(9);
    finish(&mut app, card).await;
    assert_eq!(years_of(&app, WHEATLEY), [2026]);
    assert_eq!(years_of(&app, OWN), [0; 0]);
}

#[tokio::test]
async fn nothing_is_left_for_the_next_account() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
    load(&mut app).await;
    app.follow_own_booking(d(2025, 3, 3));
    let task = app.load_missing_years();
    let late = messages(task).await;
    app.forget_loaded();
    assert_eq!(years_of(&app, OWN), [0; 0]);
    arrive(&mut app, late);
    assert_eq!(years_of(&app, OWN), [0; 0]);
}

/// The bookings are those of the account, but a request may be for facts of the old folder.
#[tokio::test]
async fn another_folder_keeps_the_bookings_and_drops_the_answer_on_its_way() {
    let (dir, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let start = d(2025, 3, 1);
    assert!(app_since(other.path(), NOBODY, start).save_settings_or_warn());
    let (url, _) = counting();
    let mut app = app_since(dir.path(), &url, start);
    assert!(app.save_settings_or_warn());
    load(&mut app).await;
    app.follow_own_booking(d(2025, 3, 3));
    let task = app.load_missing_years();
    let late = messages(task).await;
    assert_eq!(late.len(), 1);
    use_folder(&mut app, other.path());
    arrive(&mut app, late);
    assert_eq!(hours_in(&app, OWN, 2025), 1.0);
}

#[tokio::test]
async fn a_request_that_misses_a_needed_year_is_replaced_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = counting();
    let mut app = app_since(dir.path(), &url, d(2022, 3, 1));
    let task = app.load_missing_years();
    let first = messages(task).await;
    // A later day needs nothing that is not on its way.
    app.own_mut().first_work_day = Some(d(2023, 3, 1));
    load(&mut app).await;
    assert_eq!(log.all().len(), 1);

    app.own_mut().first_work_day = Some(d(2020, 3, 1));
    let task = app.load_missing_years();
    let second = messages(task).await;
    arrive(&mut app, first);
    assert_eq!(years_of(&app, OWN), [0; 0]);
    arrive(&mut app, second);
    assert_eq!(hours_in(&app, OWN, 2025), 2.0);
    let expected = [
        span(1, "2022-01-01", "2025-12-31"),
        span(1, "2020-01-01", "2025-12-31"),
    ];
    assert_eq!(asked(&log), expected);
}
