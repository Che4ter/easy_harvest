use super::super::harvest_stub::{answer_to, overtime_arrives, shown_year};
use super::super::tests::zero_year;
use super::super::{CurrentUserInfo, NavMsg, SettingsMsg};
use super::*;
use easy_harvest_core::models::{ClientRef, ProjectRef, TaskRef, TimeEntry, UserRef};
use easy_harvest_core::state::cache::test_data::owner as cache_owner;

mod clock;
mod late;
mod older_answer;

fn signed_in(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    // Nothing listens there, and no test runs the tasks.
    app.client = HarvestClient::for_stub(&ApiToken::new("t"), "1", "http://127.0.0.1:9").ok();
    app
}

fn send(app: &mut EasyHarvest, msg: Message) {
    drop(app.update(msg));
}

fn user(id: i64, is_admin: bool) -> Message {
    Message::CurrentUserLoaded(Ok(CurrentUserInfo {
        id,
        is_admin,
        name: "Chell Johnson".into(),
    }))
}

/// The request of `kind` that runs.
fn request(app: &EasyHarvest, kind: AccountRequest) -> iced::task::Handle {
    app.account_requests.reads.handle_of(kind).unwrap()
}

fn entry(id: i64) -> TimeEntry {
    TimeEntry {
        id,
        spent_date: "2025-01-15".into(),
        hours: 8.0,
        notes: None,
        is_locked: false,
        is_running: false,
        is_billed: false,
        approval_status: None,
        billable: false,
        project: ProjectRef {
            id: 1,
            name: "P".into(),
            code: None,
        },
        task: TaskRef {
            id: 1,
            name: "T".into(),
        },
        client: ClientRef {
            id: 1,
            name: "C".into(),
        },
        user: UserRef { id: 1, name: None },
    }
}

#[test]
fn an_answer_for_the_old_account_is_dropped_after_logout() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = signed_in(dir.path());
    send(&mut app, user(1, true));
    let answer = EntryMsg::Loaded(Ok(vec![entry(1)]));
    let old = answer_to(&app, AccountRequest::Day, Message::Entry(Box::new(answer)));
    send(&mut app, Message::Settings(SettingsMsg::Disconnect));
    assert!(!app.is_running(AccountRequest::Day));
    app.client = signed_in(dir.path()).client;
    app.page = Page::Day;
    send(&mut app, user(2, false));
    assert!(app.is_running(AccountRequest::Day));
    send(&mut app, old);
    assert!(app.entries.is_empty());
}

/// Also with a failure, and the same answer a second time counts for nothing.
#[test]
fn a_request_is_over_with_its_answer() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = signed_in(dir.path());
    send(&mut app, Message::LoadProfile);
    let failed = Message::CurrentUserLoaded(Err("The lift is stuck.".into()));
    let failed = answer_to(&app, AccountRequest::User, failed);
    send(&mut app, failed.clone());
    assert!(!app.is_running(AccountRequest::User));
    assert!(app.notices.text().is_some());
    app.notices.clear();
    send(&mut app, failed);
    assert_eq!(app.notices.text(), None);
}

/// A booking asks for the day again without a word; whoever waits for the day goes on waiting.
#[test]
fn a_quiet_request_does_not_end_the_wait_for_the_one_it_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = signed_in(dir.path());
    send(&mut app, user(1, false));
    assert!(app.is_loading(&Page::Day));
    drop(app.reload_day());
    assert!(app.is_loading(&Page::Day));

    let answer = Message::Entry(Box::new(EntryMsg::Loaded(Ok(vec![entry(1)]))));
    let answer = answer_to(&app, AccountRequest::Day, answer);
    send(&mut app, answer);
    assert!(!app.is_loading(&Page::Day));
    drop(app.reload_day());
    assert!(app.is_running(AccountRequest::Day) && !app.is_loading(&Page::Day));
}

/// A page load without a known user asks for the profile; that request ends with the account too.
#[test]
fn logout_stops_a_profile_request_of_a_page_load() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = signed_in(dir.path());
    send(&mut app, Message::LoadProfile);
    let first = request(&app, AccountRequest::User);
    send(&mut app, Message::LoadProfile);
    assert!(first.is_aborted(), "only the newest one answers");
    let second = request(&app, AccountRequest::User);
    send(&mut app, Message::Settings(SettingsMsg::Disconnect));
    assert!(second.is_aborted());
}

#[test]
fn logout_stops_requests_and_forgets_what_the_account_could_see() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = signed_in(dir.path());
    send(&mut app, user(1, true));
    let company = request(&app, AccountRequest::Company);
    assert!(!company.is_aborted());
    send(&mut app, Message::Nav(NavMsg::PageChanged(Page::Stats)));
    overtime_arrives(&mut app, zero_year());
    assert!(shown_year(&app).is_some());
    app.impersonating = Some(99);
    app.team.directory_query = "someone".into();
    easy_harvest_store::cache::save_projects(
        &super::super::ProjectCache::new(Vec::new(), cache_owner(), app.now_stamp),
        dir.path(),
    )
    .unwrap();

    send(&mut app, Message::Settings(SettingsMsg::Disconnect));
    assert!(company.is_aborted());
    assert_eq!(app.impersonating, None);
    assert!(!app.harvest_user_is_admin);
    assert!(shown_year(&app).is_none());
    assert!(app.team.directory_query.is_empty());
    let cache = dir.path().join("cache").join("project_assignments.json");
    assert!(!cache.exists());
}

#[test]
fn templates_stay_after_logout() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = signed_in(dir.path());
    let template = easy_harvest_core::state::templates::EntryTemplate {
        label: "Standup".into(),
        project_id: 1,
        task_id: 1,
        hours: String::new(),
        notes: String::new(),
    };
    app.templates.entries.push(template);
    send(&mut app, Message::Settings(SettingsMsg::Disconnect));
    assert_eq!(app.templates.entries.len(), 1);
}
