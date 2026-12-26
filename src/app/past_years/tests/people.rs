//! The user and the members of the team.

use super::*;

fn start() -> Date {
    d(2024, 3, 1)
}

fn team() -> Vec<TeamMember> {
    vec![
        member(9, "Wheatley", start()),
        member(10, "Doug", start()),
        member(11, "Cave", d(2025, 1, 1)),
    ]
}

#[tokio::test]
async fn members_are_read_one_after_the_other_and_counted() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, None);
    // Somebody whose start day is not known needs nothing.
    let mut members = team();
    members.push(member(12, "Caroline", None));
    lead(&mut app, members);
    let mut expected = Vec::new();
    let turns = [(9, "2024-01-01"), (10, "2024-01-01"), (11, "2025-01-01")];
    for (loaded, (id, from)) in turns.into_iter().enumerate() {
        let running = app.load_missing_years();
        assert_eq!(app.years_progress(), Some((loaded, 3)));
        load(&mut app).await;
        assert_eq!(asked(&log), expected, "a second one while the first runs");
        arrive(&mut app, messages(running).await);
        expected.push(span(id, from, "2025-12-31"));
        assert_eq!(asked(&log), expected);
        assert_eq!(state(&app, Person::Member(id), 2026), Load::Loaded(()));
    }
    assert_eq!(app.years_progress(), None, "everybody is there");
}

#[tokio::test]
async fn the_user_comes_before_the_members() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, start());
    lead(&mut app, team());
    load(&mut app).await;
    load(&mut app).await;
    let users: Vec<_> = asked(&log).into_iter().map(|(user, ..)| user).collect();
    assert_eq!(users, [1, 9]);
}

#[tokio::test]
async fn members_are_needed_in_team_lead_mode_only() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, None);
    lead(&mut app, team());
    app.settings.team_lead_mode = false;
    load(&mut app).await;
    assert_eq!(asked(&log), []);
    assert_eq!(app.years_progress(), None);
}

/// The mode goes off here or on another computer while a member is shown, or the whole team. The
/// member stays, with the button that ends it, so their years are needed too.
#[tokio::test]
async fn whoever_is_shown_without_team_lead_mode_is_loaded_too() {
    for page in [Page::Stats, Page::Team] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = stub(|_, _| no_entries());
        let mut app = app_since(dir.path(), &url, None);
        lead(&mut app, team());
        if page == Page::Stats {
            let view = TeamMsg::ImpersonationStart(9);
            send(&mut app, Message::Team(view));
        }
        send(&mut app, Message::Nav(NavMsg::PageChanged(page.clone())));
        send(&mut app, Message::Settings(SettingsMsg::TeamLeadModeToggle));
        assert!(!app.settings.team_lead_mode);
        assert_eq!(app.shown_person() == WHEATLEY, page == Page::Stats);
        assert_eq!(state(&app, WHEATLEY, 2026), Load::LoadingYears, "{page:?}");
        for _ in 0..4 {
            load(&mut app).await;
        }
        assert_eq!(state(&app, WHEATLEY, 2026), Load::Loaded(()), "{page:?}");
        let users: Vec<_> = asked(&log).into_iter().map(|(user, ..)| user).collect();
        let needed: &[i64] = if page == Page::Stats {
            &[9]
        } else {
            &[9, 10, 11]
        };
        assert_eq!(users, needed, "{page:?}");
        // Nobody asks for the others, so nothing says that they are on their way.
        if page == Page::Stats {
            assert_eq!(state(&app, Person::Member(10), 2026), Load::YearsMissing);
        }
    }
}

#[tokio::test]
async fn the_answer_for_a_removed_member_is_dropped() {
    for reply in [no_entries(), (500, String::new())] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _) = stub(move |_, _| reply.clone());
        let mut app = app_since(dir.path(), &url, None);
        lead(&mut app, team());
        let task = app.load_missing_years();
        let arrived = messages(task).await;
        assert_eq!(arrived.len(), 1);
        send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
        assert!(app.team_settings.member(9).is_none());
        arrive(&mut app, arrived);
        assert!(app.booked(WHEATLEY).is_empty());
        assert_eq!(app.notices.text(), None);
        // The next one has their turn.
        drop(app.load_missing_years());
        assert!(!app.is_running(AccountRequest::PastYears(WHEATLEY)));
        assert!(app.is_running(AccountRequest::PastYears(Person::Member(10))));
    }
}

/// The start day is far back, and Harvest has more than 100 pages since then.
#[tokio::test]
async fn too_many_pages_fail_for_this_person_only() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| {
        let is_own = request.path.contains("user_id=1&");
        let pages = if is_own { 101 } else { 1 };
        let body = format!(r#"{{"time_entries":[],"total_pages":{pages}}}"#);
        (200, body)
    });
    let mut app = app_since(dir.path(), &url, d(1990, 1, 1));
    lead(&mut app, vec![member(9, "Wheatley", start())]);
    load(&mut app).await;
    load(&mut app).await;
    assert_eq!(state(&app, OWN, 2026), Load::YearsMissing);
    assert_eq!(state(&app, WHEATLEY, 2026), Load::Loaded(()));
    let line = "Could not load the earlier years: Harvest sent more data than the app accepts";
    assert_eq!(lines(&app), [line]);
}

const REFUSED: &str = "Your Harvest account has no permission for this.";

fn line_of(whom: &str) -> String {
    format!("Could not load the earlier years of {whom}: {REFUSED}")
}

/// The team without a start day of the user, after the years of `count` members were refused.
async fn refused(dir: &Path, count: usize) -> EasyHarvest {
    let (url, _) = stub(|_, _| (403, String::new()));
    let mut app = app_since(dir, &url, None);
    lead(&mut app, team());
    for _ in 0..count {
        load(&mut app).await;
    }
    app
}

/// Without a network it is the same for all of them.
#[tokio::test]
async fn members_who_fail_share_one_line_and_the_user_has_their_own() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = refused(dir.path(), 1).await;
    assert_eq!(lines(&app), [line_of("Wheatley")]);
    assert_eq!(app.years_progress(), Some((0, 3)), "two are still to come");
    load(&mut app).await;
    load(&mut app).await;
    assert_eq!(lines(&app), [line_of("3 members")]);
    assert_eq!(app.years_progress(), None, "nothing is on its way");
    app.settings.first_work_day = Some(start());
    load(&mut app).await;
    let own = format!("Could not load the earlier years: {REFUSED}");
    assert_eq!(lines(&app), [line_of("3 members"), own]);
}

#[tokio::test]
async fn the_line_of_several_members_has_the_last_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| {
        let is_wheatley = request.path.contains("user_id=9&");
        (if is_wheatley { 403 } else { 401 }, String::new())
    });
    let mut app = app_since(dir.path(), &url, None);
    let mut members = team();
    members.reverse();
    lead(&mut app, members);
    for _ in 0..3 {
        load(&mut app).await;
    }
    assert_eq!(lines(&app), [line_of("3 members")]);
}

/// The line, shown or closed, is about those who are left.
#[tokio::test]
async fn a_member_who_is_removed_or_loaded_leaves_the_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = refused(dir.path(), 3).await;
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert_eq!(lines(&app), [line_of("2 members")]);
    let doug = app.team_settings.member_mut(10).unwrap();
    doug.first_work_day = None;
    load(&mut app).await;
    assert_eq!(lines(&app), [line_of("Cave")]);
    send(&mut app, Message::Team(TeamMsg::RemoveMember(11)));
    assert_eq!(lines(&app), [""; 0]);
}

#[tokio::test]
async fn a_closed_line_is_said_again_when_the_member_is_added_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = refused(dir.path(), 1).await;
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    assert_eq!(lines(&app), [""; 0]);
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    lead(&mut app, vec![member(9, "Wheatley", start())]);
    load(&mut app).await;
    assert_eq!(lines(&app), [line_of("Wheatley")]);
}

/// The user has read why.
#[tokio::test]
async fn a_closed_line_stays_closed_when_a_member_leaves_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = refused(dir.path(), 3).await;
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    tick_after(&mut app, 5);
    load(&mut app).await;
    assert!(!app.is_running(AccountRequest::PastYears(Person::Member(10))));
    assert_eq!(lines(&app), [""; 0]);
}

/// The clock asks again on its own, for one member after the other: how many have failed and who
/// they are changes with each answer.
#[tokio::test]
async fn a_closed_line_stays_closed_on_the_next_day_whoever_fails_then() {
    for closed_after in [1, 3] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = refused(dir.path(), closed_after).await;
        assert_eq!(lines(&app).len(), 1);
        send(&mut app, Message::NoticeClosed(Notice::Errors));
        tick(&mut app, d(2026, 12, 27), 7, 0);
        for _ in 0..3 {
            load(&mut app).await;
            assert_eq!(lines(&app), [""; 0], "closed after {closed_after}");
        }
        assert_eq!(app.years_progress(), None, "all have failed again");

        send(&mut app, Message::Team(TeamMsg::Refresh));
        load(&mut app).await;
        assert_eq!(lines(&app), [line_of("Wheatley")], "the user asks");
    }
}

/// One answer that comes ends it, so what fails after it is news.
#[tokio::test]
async fn a_closed_line_is_said_again_once_it_has_worked() {
    let dir = tempfile::tempdir().unwrap();
    let is_down = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&is_down);
    let (url, _) = stub(move |_, _| {
        if switch.load(Ordering::Relaxed) {
            (403, String::new())
        } else {
            no_entries()
        }
    });
    let mut app = app_since(dir.path(), &url, None);
    lead(&mut app, vec![member(9, "Wheatley", start())]);
    load(&mut app).await;
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    for (minutes, is_down_now, expected) in [(5, false, None), (6, true, Some(line_of("Wheatley")))]
    {
        is_down.store(is_down_now, Ordering::Relaxed);
        tick_after(&mut app, minutes);
        if is_down_now {
            app.account_requests.past_years.mark_due(WHEATLEY);
        }
        load(&mut app).await;
        assert_eq!(lines(&app), Vec::from_iter(expected));
    }
}

#[tokio::test]
async fn no_line_is_left_for_the_next_account() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = refused(dir.path(), 1).await;
    app.settings.first_work_day = Some(start());
    load(&mut app).await;
    assert_eq!(lines(&app).len(), 2);
    app.hosts = Hosts::Stub(NOBODY.to_owned());
    let accepted = accepted(&app, 2);
    send(&mut app, accepted);
    assert_eq!(lines(&app), [""; 0]);
}

/// Whoever is added again later is read anew.
#[tokio::test]
async fn nothing_stays_of_a_removed_member() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|_, _| no_entries());
    let mut app = app_since(dir.path(), &url, None);
    lead(&mut app, team());
    load(&mut app).await;
    assert_eq!(years_of(&app, WHEATLEY), [2024, 2025]);
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert_eq!(years_of(&app, WHEATLEY), [0; 0]);
}
