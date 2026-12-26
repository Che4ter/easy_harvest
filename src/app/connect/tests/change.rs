//! A new token of the same person changes nothing they see; another account or another person
//! starts afresh.

use super::*;
use crate::app::Topic;
use crate::app::entry_save::{CreatedEntry, SaveError, SaveRequest};
use crate::app::harvest_stub::{
    answer_to, assignment, entry, entry_json, entry_list, entry_msg, finish,
};
use crate::app::tests::team_member;
use crate::app::vacation_booking::VacationBookingError;
use crate::app::{
    AccountRequest, AdjustmentMsg, Clock, EntryMsg, ExtraVacationMsg, Group, ListEntry, PensumMsg,
    Person, VacationMsg, WorkDayMsg,
};
use easy_harvest_core::state::cache::ProjectCache;
use easy_harvest_core::state::project_budgets::{BudgetScope, ProjectBudget};
use easy_harvest_core::time::{Date, Timestamp};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

const PAGES: [Page; 7] = [
    Page::Day,
    Page::Vacation,
    Page::Stats,
    Page::Billable,
    Page::ProjectTracking,
    Page::Team,
    Page::Settings,
];

/// User 7 uses the account 10255, and types a token of `user` for the same account.
fn renewed_by(user: i64) -> Case {
    let mut case = in_the_settings(accounts(&[SCIENCE, MESA]));
    let me = chell().1.replace(r#""id":7"#, &format!(r#""id":{user}"#));
    let (url, log) = stub(move |request: &Request, _| match request.path.as_str() {
        "/accounts" => accounts(&[SCIENCE, MESA]),
        "/users/me" => (200, me.clone()),
        path if path.starts_with("/time_entries") => {
            entry_list(&[entry_json(1, "2025-01-10", 8.0, 1, false)])
        }
        _ => nothing(),
    });
    case.app.hosts = Hosts::Stub(url.clone());
    case.app.client = HarvestClient::for_stub(&ApiToken::new("old"), "10255", &url).ok();
    case.app.settings.holiday_task_ids = vec![1];
    case.log = log;
    case
}

/// Some pages keep what they loaded; they once waited for an answer nobody had asked for.
#[tokio::test]
async fn after_a_new_token_every_page_loads_to_the_end() {
    for page in PAGES {
        let mut case = renewed_by(7);
        case.open(page.clone()).await;
        case.open(Page::Settings).await;
        case.submit().await;
        let before = case.log.all().len();
        case.open(page.clone()).await;
        assert!(!case.app.is_loading(&page), "{page:?}");
        let texts = shown(&case.app).await;
        let waits = |t: &String| t.starts_with("Loading");
        assert!(!texts.iter().any(waits), "{page:?}: {texts:?}");
        if matches!(page, Page::Vacation | Page::Billable) {
            assert!(case.log.all().len() > before, "{page:?} is read again");
        }
    }
}

/// Everybody in a company has the same account, so only the user tells who it is.
#[tokio::test]
async fn the_profile_is_asked_unless_the_same_person_connects_again() {
    for (known, new, step) in [
        (Some(7), 7, None),
        (Some(7), 8, WORK),
        // Nobody knows who used the app: an expired token, or no network since the start.
        (None, 7, WORK),
    ] {
        let mut case = renewed_by(new);
        case.app.harvest_user_id = known;
        case.app.settings.harvest_web_address = Some("https://aperture.example".into());
        case.app.entries = vec![entry(1, "2025-01-15", 8.0, 1, false)];
        case.submit().await;
        case.assert_connected("10255", "Chell Johnson, Black Mesa");
        assert_eq!(case.app.setup.step, step, "{known:?} {new}");
        assert_eq!(case.app.entries.is_empty(), step == WORK, "{known:?} {new}");
        assert_eq!(case.app.harvest_user_id, Some(new));
        // It is still the same company.
        let address = case.app.settings.harvest_web_address.as_deref();
        assert_eq!(address, Some("https://aperture.example"));
    }
}

/// The token had expired before the start, so nobody asked for the user: whose projects are in the
/// cache tells who it was.
#[tokio::test]
async fn vacation_with_the_old_hours_stays_listed_when_the_last_user_connects_again() {
    for (used, account, last, new, stays) in [
        ("10255", "10255", Some(7), 7, true),
        ("10255", "10255", Some(7), 8, false),
        ("10255", "10254", Some(7), 7, false),
        ("10255", "10255", None, 7, false),
        // Another computer changed the account and wrote the cache.
        ("10254", "10255", Some(7), 7, false),
    ] {
        let what = format!("{used} {account} {last:?} {new}");
        let mut case = renewed_by(new);
        let app = &mut case.app;
        app.client = app.hosts.harvest(&ApiToken::new("old"), used).ok();
        app.harvest_user_id = None;
        app.settings.total_weekly_hours = 40.0;
        app.settings.first_work_day = Date::new(2024, 1, 1);
        let cache_of_last_user = |app: &EasyHarvest| {
            let account_id = account.to_owned();
            let owner = last.map(|user_id| CacheOwner {
                account_id,
                user_id,
            });
            let cache = ProjectCache {
                assignments: Vec::new(),
                fetched_at: app.now_stamp,
                owner,
            };
            easy_harvest_store::cache::save_projects(&cache, &app.settings.data_dir).unwrap();
        };
        cache_of_last_user(app);
        for change in [
            PensumMsg::AddOpen(Person::Own),
            PensumMsg::DateChanged("01.01.2025".into()),
            PensumMsg::PercentageChanged("80".into()),
            PensumMsg::Save,
        ] {
            drop(app.update(Message::Pensum(change)));
        }
        assert!(app.pensum_follow_up(Person::Own).is_some());

        case.submit().await;
        case.assert_connected("10255", "Chell Johnson, Black Mesa");
        assert_eq!(case.app.setup.step, WORK, "{what}");
        let is_listed = case.app.pensum_follow_up(Person::Own).is_some();
        assert_eq!(is_listed, stays, "{what}");
        if !stays {
            continue;
        }
        let app = &mut case.app;
        let again = PensumMsg::ReadBookingsAgain(Person::Own);
        run(app, Message::Pensum(again)).await;
        let listed = app.pensum_follow_up(Person::Own).unwrap();
        // The stub has the booking in each year.
        assert_eq!(listed.bookings[0], "10.01.2025: 8.00 h, now 6.40 h");
        // Harvest's answer to the correction cannot be read, so its outcome stays open.
        run(
            app,
            Message::Pensum(PensumMsg::CorrectBookings(Group::Sure)),
        )
        .await;
        assert!(!app.pensum.booked_parts.is_empty());
        app.harvest_user_id = None;
        cache_of_last_user(app);
        case.submit().await;
        assert!(!case.app.pensum.booked_parts.is_empty());
        assert!(case.app.pensum_follow_up(Person::Own).is_some());
    }
}

/// Whose projects are in the cache is read with the check: on a slow OneDrive the window would stop
/// for it. So a cache that goes away afterwards changes nothing.
#[tokio::test]
async fn the_cache_is_read_before_the_answer_and_not_with_it() {
    let mut case = renewed_by(7);
    let app = &mut case.app;
    app.client = None;
    app.harvest_user_id = None;
    app.settings.account_id = "10255".into();
    let owner = CacheOwner {
        account_id: "10255".into(),
        user_id: 8,
    };
    let cache = ProjectCache {
        assignments: Vec::new(),
        fetched_at: app.now_stamp,
        owner: Some(owner),
    };
    easy_harvest_store::cache::save_projects(&cache, &app.settings.data_dir).unwrap();
    let mut message = Message::Connect(ConnectMsg::Submit);
    while !matches!(message, Message::Connect(ConnectMsg::Checked(..))) {
        let task = app.update(message);
        message = messages(task).await.pop().unwrap();
    }
    std::fs::remove_dir_all(app.settings.data_dir.join("cache")).unwrap();
    drop(app.update(message));
    // The projects were those of somebody else, so the values are confirmed.
    assert_eq!(app.setup.step, WORK);
}

/// A Harvest with two accounts. User 3 of the old one has bookings, projects, a budget and
/// colleagues, all with "Old" in the name; user 7 of the new one has nothing. `is_new` says whose
/// token it is, for the requests that name no user.
fn two_accounts(is_new: Arc<AtomicBool>) -> (String, Log) {
    stub(move |request: &Request, _| {
        let is_old = !is_new.load(Ordering::SeqCst);
        let path = request.path.as_str();
        let value = |name: &str| path.split(['?', '&']).find_map(|p| p.strip_prefix(name));
        let list = |name: &str, item: &str| {
            let item = if is_old { item } else { "" };
            (200, format!(r#"{{"{name}":[{item}],"total_pages":1}}"#))
        };
        match path.split('?').next().unwrap() {
            "/accounts" => accounts(&[SCIENCE]),
            "/users/me" => {
                let id = if is_old { 3 } else { 7 };
                let id = format!(r#""id":{id},"is_admin":true"#);
                (200, chell().1.replace(r#""id":7"#, &id))
            }
            "/time_entries" => {
                let date = value("from=").unwrap_or("2025-01-15");
                let booked = entry_json(1, date, 7.25, 1, false)
                    .replace("Alpha", "Old Aperture")
                    .replace("old note", "Old note");
                let has_booked = is_old || value("user_id=") == Some("3");
                entry_list(&if has_booked { vec![booked] } else { Vec::new() })
            }
            "/users/me/project_assignments" => list(
                "project_assignments",
                r#"{"id":10,"project":{"id":10,"name":"Old Aperture","code":null},"client":{"id":1,"name":"Old Client"},"is_active":true,"is_project_manager":true,"task_assignments":[{"id":10,"task":{"id":1,"name":"Old Vacation"},"is_active":true,"billable":false}]}"#,
            ),
            "/reports/project_budget" => list(
                "results",
                r#"{"project_id":10,"project_name":"Old Aperture","client_name":"Old Client","budget_is_monthly":false,"budget_by":"project","is_active":true,"budget":400.0,"budget_spent":312.0,"budget_remaining":88.0}"#,
            ),
            "/users" => list(
                "users",
                r#"{"id":9,"first_name":"Old","last_name":"Colleague","email":"old@aperture.example","weekly_capacity":0,"is_admin":false,"is_active":true}"#,
            ),
            _ => nothing(),
        }
    })
}

/// Somebody who leads a team in the old account and has opened every page.
async fn in_the_old_account() -> (Case, Arc<AtomicBool>) {
    let is_new = Arc::new(AtomicBool::new(false));
    let mut case = in_the_settings(accounts(&[]));
    let (url, log) = two_accounts(Arc::clone(&is_new));
    let app = &mut case.app;
    app.client = HarvestClient::for_stub(&ApiToken::new("old"), "10255", &url).ok();
    app.hosts = Hosts::Stub(url);
    app.harvest_user_id = None;
    app.settings.holiday_task_ids = vec![1];
    app.settings.team_lead_mode = true;
    app.settings.harvest_web_address = Some("https://old.example".into());
    app.settings_form.web_address_input = "https://old.example".into();
    app.team_settings.members.push(team_member(42, "Wheatley"));
    // Typed by the user, so it stays; the hours booked on it do not.
    let budget = ProjectBudget {
        id: 1,
        name: "Portal device".into(),
        budget_hours: 100.0,
        project_ids: vec![10],
        task_ids: Vec::new(),
        scope: BudgetScope::Me,
    };
    let budgets = &mut app.project_tracking.budgets;
    budgets.budgets_for_mut(2025).push(budget);
    let dir = app.settings.data_dir.clone();
    budgets.save(&dir).unwrap();
    case.log = log;
    for page in PAGES {
        case.open(page).await;
    }
    (case, is_new)
}

/// What of `texts` comes from the old account: names, hours and addresses, and the balance of the
/// member with the one booking.
fn old_texts(texts: &[String]) -> Vec<&String> {
    let known = ["Old", "7.2", "7:15", "old.example", "-74.75h"];
    let is_old = |t: &&String| known.iter().any(|k| t.contains(k));
    texts.iter().filter(is_old).collect()
}

#[tokio::test]
async fn nothing_of_the_old_account_is_shown_saved_or_asked_for_after_a_change() {
    let (mut case, is_new) = in_the_old_account().await;
    for page in PAGES {
        case.open(page.clone()).await;
        let texts = shown(&case.app).await;
        assert!(!old_texts(&texts).is_empty(), "{page:?}: {texts:?}");
    }
    assert!(case.app.team.directory.is_some());
    let data_dir = case.app.settings.data_dir.clone();
    let cache = data_dir.join("cache").join("project_assignments.json");
    assert!(cache.exists());

    is_new.store(true, Ordering::SeqCst);
    let before = case.log.all().len();
    let connected = accepted(&case.app, 10254);
    let mut task = case.app.update(connected);
    assert!(!cache.exists());
    assert_eq!(case.app.settings.harvest_web_address, None);
    // Each page before its answers and after them.
    for page in PAGES {
        finish(&mut case.app, task).await;
        task = case
            .app
            .update(Message::Nav(NavMsg::PageChanged(page.clone())));
        let texts = shown(&case.app).await;
        assert!(old_texts(&texts).is_empty(), "{page:?}: {texts:?}");
        finish(&mut case.app, task).await;
        let texts = shown(&case.app).await;
        assert!(old_texts(&texts).is_empty(), "{page:?}: {texts:?}");
        task = Task::none();
    }
    let asked = case.log.all().split_off(before);
    let of_old = asked.iter().filter(|r| r.path.contains("user_id=3&"));
    assert_eq!(of_old.count(), 0);
    let cached = std::fs::read_to_string(&cache).unwrap();
    assert!(!cached.contains("Old"), "{cached}");
    // What the user entered stays, as after a log out.
    assert_eq!(case.app.team_settings.members.len(), 1);
    assert_eq!(case.app.settings.holiday_task_ids, [1]);
    let budgets = &case.app.project_tracking.budgets;
    assert_eq!(budgets.budgets_for(2025).len(), 1);
}

/// Requests of the old account that were sent before the change, or before a log out, and are
/// answered after it.
#[tokio::test]
async fn an_answer_to_the_old_account_changes_nothing_in_the_new_one() {
    for is_logout in [false, true] {
        let (mut case, _) = in_the_old_account().await;
        case.open(Page::Day).await;
        let (url, _) = stub(|request: &Request, _| {
            let created = entry_json(77, "2025-01-15", 7.25, 1, false);
            match request.method.as_str() {
                "DELETE" => (200, String::new()),
                "PATCH" => (200, entry_json(1, "2025-01-15", 7.25, 1, true)),
                "POST" => (200, created),
                _ if request.path.contains("user_id=43") => entry_list(&[created]),
                _ => nothing(),
            }
        });
        let app = &mut case.app;
        app.client = HarvestClient::for_stub(&ApiToken::new("old"), "10255", &url).ok();
        app.assignments = vec![assignment(10, "Old Aperture", 1)];
        app.recompute_project_options();
        app.team_settings.members.push(team_member(43, "GLaDOS"));
        let mut late = Vec::new();
        for start in [
            entry_msg(EntryMsg::SyncAssignments),
            entry_msg(EntryMsg::Delete(5)),
            entry_msg(EntryMsg::TimerStart(1)),
            entry_msg(EntryMsg::TimerStop(1)),
            Message::Vacation(VacationMsg::DeleteEntry(6)),
            entry_msg(EntryMsg::ShowForm),
            entry_msg(EntryMsg::ProjectSelected(0)),
            entry_msg(EntryMsg::HoursChanged("7:15".into())),
            entry_msg(EntryMsg::Submit),
        ] {
            late.push(app.update(start));
        }
        late.push(app.detect_member_first_work_day(43));

        drop(app.update(if is_logout {
            Message::Settings(SettingsMsg::Disconnect)
        } else {
            accepted(app, 10254)
        }));
        app.entries = vec![entry(1, "2025-01-15", 2.0, 1, false)];
        for task in late {
            finish(app, task).await;
        }
        assert_eq!(app.notices.text(), None, "log out: {is_logout}");
        assert_eq!(app.entries.len(), 1, "log out: {is_logout}");
        assert!(!app.entries[0].is_running, "log out: {is_logout}");
        let member = app.team_settings.member(43).unwrap();
        assert_eq!(member.first_work_day, None, "log out: {is_logout}");
        let cache = app.settings.data_dir.join("cache");
        let cache = cache.join("project_assignments.json");
        assert!(!cache.exists(), "log out: {is_logout}");
    }
}

/// The user took the change for done and would find out in Harvest only.
#[tokio::test]
async fn a_change_that_fails_after_its_account_was_left_is_reported() {
    let day = |day| Date::new(2025, 1, day).unwrap();
    let request = SaveRequest {
        number: 1,
        date: day(15),
    };
    let refused = || SaveError::Refused("API error (422)".into());
    let unsure = || SaveError::Unconfirmed("API error (500)".into());
    let error = || String::from("API error (404)");
    let timer = |timer_error| {
        let entry = entry(1, "2025-01-15", 7.25, 1, false);
        let created = CreatedEntry { entry, timer_error };
        entry_msg(EntryMsg::Created(request, Ok(created)))
    };
    let vacation = |e| Message::Vacation(VacationMsg::EntriesCreated(Err(e)));
    let changes = [
        (
            entry_msg(EntryMsg::Created(request, Err(refused()))),
            "The entry of 15.01.2025 was not saved: API error (422)",
        ),
        (
            entry_msg(EntryMsg::Updated(request, Err(unsure()))),
            "Harvest did not confirm the entry of 15.01.2025, so it may already be saved. Check that day before you book it again. (API error (500))",
        ),
        (
            timer(Some(refused())),
            "The entry was saved, but its timer did not start: API error (422)",
        ),
        (
            timer(Some(unsure())),
            "The entry was saved, but its timer may not be running. (API error (500))",
        ),
        (
            entry_msg(EntryMsg::Deleted(5, Err(SaveError::Refused(error())))),
            "A booking was not deleted: API error (404)",
        ),
        (
            Message::Vacation(VacationMsg::EntryDeleted(
                6,
                Err(SaveError::Refused(error())),
            )),
            "A booking was not deleted: API error (404)",
        ),
        (
            entry_msg(EntryMsg::TimerStarted(5, Err(SaveError::Refused(error())))),
            "The timer was not started: API error (404)",
        ),
        (
            entry_msg(EntryMsg::TimerStopped(5, Err(unsure()))),
            "Harvest did not confirm that the timer stopped, so it may have stopped. (API error (500))",
        ),
        (
            vacation(VacationBookingError::NotBooked("API error (422)".into())),
            "The vacation was not booked: API error (422)",
        ),
        (
            vacation(VacationBookingError::AlreadyBooked(vec![day(20)])),
            "The vacation was not booked: there is vacation on 20.01.2025 already.",
        ),
        (
            vacation(VacationBookingError::Leftovers {
                reason: "API error (422)".into(),
                days: vec![day(20), day(21)],
            }),
            "The vacation was not booked completely: API error (422). Still booked: 20.01.2025, 21.01.2025. Delete these days in Harvest, then try again.",
        ),
        (
            vacation(VacationBookingError::Unchecked {
                reason: "API error (500)".into(),
                days: vec![day(20)],
            }),
            "The vacation was not booked completely: API error (500). These days may still be booked: 20.01.2025. Check them in Harvest before you try again.",
        ),
    ];
    for (answer, text) in changes {
        let mut case = renewed_by(8);
        let app = &mut case.app;
        app.harvest_user_id = Some(7);
        let late = app.answer_for_account(Task::done(answer));
        drop(app.update(accepted(app, 10254)));
        app.notices.add(Topic::Files, "Another problem");
        finish(app, late).await;
        let banner = app.notices.text();
        let expected =
            format!("Another problem\nThis is about the account you used before. {text}");
        assert_eq!(banner.as_deref(), Some(expected.as_str()));
    }
}

/// Forms, questions and a deletion on its way belong to the account they were started in.
#[tokio::test]
async fn nothing_is_open_or_on_its_way_after_a_change() {
    let wheatley = Person::Member(42);
    for is_logout in [false, true] {
        for open in [
            Message::Pensum(PensumMsg::DeleteAsk(Person::Own, ListEntry::Booking(1))),
            Message::Pensum(PensumMsg::DeleteAsk(wheatley, ListEntry::Member)),
            Message::Pensum(PensumMsg::AddOpen(wheatley)),
            Message::ExtraVacation(ExtraVacationMsg::Open(Person::Own)),
            Message::Adjustment(Person::Own, AdjustmentMsg::Open),
            Message::Adjustment(Person::Member(42), AdjustmentMsg::Open),
        ] {
            let what = format!("{open:?}, log out: {is_logout}");
            let (mut case, _) = in_the_old_account().await;
            let app = &mut case.app;
            app.vacation.entries = vec![entry(1, "2025-01-16", 8.0, 1, false)];
            let is_open = |app: &EasyHarvest| {
                app.pensum.question.is_some()
                    || app.pensum.edit.is_some()
                    || !app.adjustment_forms.is_empty()
            };
            drop(app.update(open));
            assert!(is_open(app), "{what}");
            let deletion = app.update(entry_msg(EntryMsg::Delete(5)));
            assert!(app.is_deleting_entry(5));

            drop(app.update(if is_logout {
                Message::Settings(SettingsMsg::Disconnect)
            } else {
                accepted(app, 10254)
            }));
            assert!(!is_open(app), "{what}");
            assert!(!app.is_deleting_entry(5), "{what}");
            finish(app, deletion).await;
            assert!(!app.is_deleting_entry(5), "{what}");
        }
    }
}

/// The day failed with the old token. While Harvest takes its time to say who the new one belongs
/// to, the clock does not ask again.
#[tokio::test]
async fn the_clock_leaves_a_running_profile_request_alone() {
    let mut case = renewed_by(7);
    let app = &mut case.app;
    app.harvest_user_id = Some(7);
    let day = || Message::Nav(NavMsg::PageChanged(Page::Day));
    drop(app.update(day()));
    let failed = entry_msg(EntryMsg::Loaded(Err("The token has expired.".into())));
    drop(app.update(answer_to(app, AccountRequest::Day, failed)));
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    let mut waiting = vec![Message::Connect(ConnectMsg::Submit)];
    while let Some(message) = waiting.pop() {
        let task = app.update(message);
        if !app.is_running(AccountRequest::User) {
            waiting.extend(messages(task).await);
        }
    }
    drop(app.update(day()));

    let number = app.account_requests.reads.number_of(AccountRequest::User);
    assert!(number.is_some());
    let mut tick = |minute: i64| {
        let now = 1_736_942_400 + minute * 60;
        app.clock = Clock::Fixed(Timestamp::from_unix_seconds(now).unwrap());
        drop(app.update(Message::WorkDay(WorkDayMsg::Tick)));
        app.account_requests.reads.number_of(AccountRequest::User)
    };
    assert_eq!([1, 2, 3].map(&mut tick), [number; 3]);
}
