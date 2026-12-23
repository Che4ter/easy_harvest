//! What is asked for, and when.

use super::*;

const JUNE: (&str, &str) = ("2026-06-01", "2026-06-30");

/// How often project `id` was asked for.
fn asked(log: &Log, id: i64) -> usize {
    let project = format!("project_id={id}&");
    let paths = paths(log);
    paths.iter().filter(|path| path.contains(&project)).count()
}

#[tokio::test]
async fn an_added_project_loads_only_itself_and_the_rest_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let center = start(&mut app, BookingsMsg::ProjectChosen(CENTER));
    assert_eq!(listed(&app), [1, 2, 3], "they stay");
    let texts = shown(&app).await;
    assert!(has(&texts, "Loading Enrichment Center…"), "{texts:?}");
    finish(&mut app, center).await;
    assert_eq!(listed(&app), [1, 2, 4, 3, 5]);
    let texts = shown(&app).await;
    assert!(!texts.iter().any(|t| t.starts_with("Loading")), "{texts:?}");
    assert_eq!((asked(&log, CHAMBER), asked(&log, CENTER)), (1, 1));
}

/// One project after the other, faster than Harvest answers; the answers in any order.
#[tokio::test]
async fn a_project_added_during_a_load_does_not_start_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    let chamber = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    let center = start(&mut app, BookingsMsg::ProjectChosen(CENTER));
    finish(&mut app, center).await;
    assert_eq!(listed(&app), [4, 5]);
    let texts = shown(&app).await;
    assert!(has(&texts, "Loading Test Chamber 17…"), "{texts:?}");
    finish(&mut app, chamber).await;
    assert_eq!(listed(&app), [1, 2, 4, 3, 5]);
    assert_eq!((asked(&log, CHAMBER), asked(&log, CENTER)), (1, 1));
}

#[tokio::test]
async fn a_removed_project_asks_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let before = paths(&log).len();
    act(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)).await;
    assert_eq!(listed(&app), [4, 5]);
    assert!(has(&shown(&app).await, "2 bookings · 2 people"));
    assert_eq!(paths(&log).len(), before);
}

/// Its answer comes together with that of the others.
#[tokio::test]
async fn a_project_removed_during_a_load_stays_away() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, _) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let both = start(&mut app, BookingsMsg::Refresh);
    act(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)).await;
    let chamber = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    finish(&mut app, both).await;
    assert_eq!(listed(&app), [4, 5], "the older answer does not count");
    finish(&mut app, chamber).await;
    assert_eq!(listed(&app), [1, 2, 4, 3, 5]);
}

#[tokio::test]
async fn refresh_and_another_period_load_all() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    for (count, msg) in [
        (2, BookingsMsg::Refresh),
        (3, BookingsMsg::PeriodChosen(Period::LastMonth)),
    ] {
        act(&mut app, msg).await;
        assert_eq!((asked(&log, CHAMBER), asked(&log, CENTER)), (count, count));
    }
}

/// Somebody moved it after the first project was loaded.
#[tokio::test]
async fn a_moved_booking_belongs_to_the_later_answer() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| {
        entry_list(&match project_of(request) {
            CHAMBER => vec![json(7, CHAMBER, "2026-06-15", CHELL, 1.0, "x")],
            _ => vec![json(7, CENTER, "2026-06-15", CHELL, 1.0, "x")],
        })
    });
    let mut app = on_page(dir.path(), &url);
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    assert_eq!(listed(&app), [7], "once");
    assert_eq!(app.bookings.bookings[0].project_id, CENTER);
    act(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)).await;
    assert_eq!(listed(&app), [7]);
}

/// The hours of a timer go on; those of another person are only as new as the last load.
#[tokio::test]
async fn an_own_running_timer_is_loaded_again_when_the_page_is_opened() {
    for (who, count) in [(ME, 2), (CHELL, 1)] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = stub(move |request, _| {
            if request.path.contains("project_id=") {
                entry_list(&[json(1, CHAMBER, "2026-06-17", who, 1.5, "x")])
            } else {
                june(request)
            }
        });
        let mut app = on_page(dir.path(), &url);
        act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
        for page in [Page::Settings, Page::Bookings] {
            run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
        }
        let june = path(CHAMBER, JUNE.0, JUNE.1);
        let asked = paths(&log).into_iter().filter(|path| *path == june);
        assert_eq!(asked.count(), count, "{who:?}");
        // While it is open nothing asks again and again.
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        assert_eq!(self::asked(&log, CHAMBER), count, "{who:?}");
    }
}

#[tokio::test]
async fn the_page_says_that_the_profile_is_missing_and_tries_again() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| match &*request.path {
        "/users/me" => (500, String::new()),
        _ => june(request),
    });
    let mut app = on_page(dir.path(), &url);
    app.harvest_user_id = None;
    let load = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    let texts = shown(&app).await;
    assert!(has(&texts, "Loading…"), "{texts:?}");
    assert!(!has(&texts, "Try again"), "{texts:?}");
    finish(&mut app, load).await;
    let texts = shown(&app).await;
    let missing = "Your Harvest profile could not be loaded.";
    assert!(
        has(&texts, missing) && has(&texts, "Try again"),
        "{texts:?}"
    );
    assert!(!has(&texts, "Loading…"), "{texts:?}");
}

/// A booking or an entry is not stopped when its account is left; the page of the next account is
/// neither loaded again nor shows anything of it.
#[tokio::test]
async fn an_answer_for_an_account_that_was_left_does_not_reach_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, log) = connected_page(dir.path());
    app.bookings.own_name = Some(ME.1.into());
    let late = |id| serde_json::from_str(&json(id, CHAMBER, "2026-06-17", ME, 8.0, "")).unwrap();
    let request = SaveRequest {
        number: 1,
        date: d(6, 17),
    };
    let created = CreatedEntry {
        entry: late(8),
        timer_error: None,
    };
    let unconfirmed = SaveError::Unconfirmed("The server did not answer in time.".into());
    let mut answers = Vec::new();
    for answer in [
        Message::Vacation(VacationMsg::EntriesCreated(Ok(vec![late(7)]))),
        Message::Entry(Box::new(EntryMsg::Created(request, Ok(created)))),
        Message::Entry(Box::new(EntryMsg::Created(request, Err(unconfirmed)))),
    ] {
        answers.extend(messages(app.answer_for_account(Task::done(answer))).await);
    }

    let (next_client, next_user) = (app.client.clone(), Some(CHELL.0));
    let (assignments, managed) = (
        app.assignments.clone(),
        app.project_tracking.managed.clone(),
    );
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    (app.client, app.harvest_user_id) = (next_client, next_user);
    (app.assignments, app.project_tracking.managed) = (assignments, managed);
    app.page = Page::Bookings;
    app.bookings.whose = Whose::Everyone;
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    let (before, count) = (listed(&app), asked(&log, CHAMBER));
    assert_eq!((before.len(), count), (3, 1));

    for answer in answers {
        run(&mut app, answer).await;
        assert!(!app.bookings.stale);
        assert_eq!((listed(&app), asked(&log, CHAMBER)), (before.clone(), 1));
    }
    let labels: Vec<_> = app.bookings.people.iter().map(|p| &*p.label).collect();
    assert_eq!(labels[1], "You", "{labels:?}");
}
