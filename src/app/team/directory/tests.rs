use std::path::Path;

use super::DirectoryUser;
use crate::app::account::AccountRequest;
use crate::app::harvest_stub::{Log, connected, run, stub};
use crate::app::startup::StartupStores;
use crate::app::team::TeamMemberForm;
use crate::app::tests::team_member;
use crate::app::{
    AdjustmentMsg, ConnectMsg, EasyHarvest, Message, NavMsg, Page, Person, SettingsMsg, TeamMsg,
    TeamPageState,
};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_store::token::fake::MemoryStore;

/// A Harvest with an active and a former user.
fn company() -> (String, Log) {
    stub(|request, _| {
        let body = if request.path.starts_with("/users?") {
            r#"{"users":[
                {"id":42,"first_name":"Grace","last_name":"Hopper","email":"grace@example.org","weekly_capacity":144123,"is_admin":true,"is_active":true},
                {"id":43,"first_name":"Left","last_name":"Long Ago","email":"left@example.org","weekly_capacity":144123,"is_admin":false,"is_active":false}
            ],"total_pages":1}"#
        } else {
            r#"{"time_entries":[],"project_assignments":[],"total_pages":1}"#
        };
        (200, body.into())
    })
}

/// An administrator of that company, on the day page.
fn admin(dir: &Path, url: &str, is_team_lead: bool) -> EasyHarvest {
    let mut app = connected(dir, url);
    app.off_thread.credentials = std::sync::Arc::new(MemoryStore::with_token("t"));
    app.harvest_user_is_admin = true;
    app.settings.team_lead_mode = is_team_lead;
    app
}

async fn open(app: &mut EasyHarvest, page: Page) {
    run(app, Message::Nav(NavMsg::PageChanged(page))).await;
}

/// How often the list was asked for.
fn asked(log: &Log) -> usize {
    let all = log.all();
    all.iter().filter(|r| r.path.starts_with("/users?")).count()
}

/// What the app knows about the company's users.
fn known(app: &EasyHarvest) -> String {
    let users = app.team.directory.iter().flatten();
    let lines = users.map(|user| format!("{} {} {}", user.id, user.name, user.email));
    lines.collect::<Vec<_>>().join("\n")
}

#[tokio::test]
async fn without_team_lead_mode_the_list_is_not_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = company();
    let mut app = admin(dir.path(), &url, false);
    for page in [Page::Settings, Page::Team, Page::Settings] {
        open(&mut app, page).await;
    }
    run(&mut app, Message::Team(TeamMsg::DirectoryRefresh)).await;
    assert_eq!(asked(&log), 0);
}

#[tokio::test]
async fn only_the_settings_ask_for_the_list_and_only_once() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = company();
    let mut app = admin(dir.path(), &url, true);
    open(&mut app, Page::Day).await;
    open(&mut app, Page::Team).await;
    assert_eq!(asked(&log), 0, "these pages do not use it");
    open(&mut app, Page::Settings).await;
    assert_eq!(asked(&log), 1);
    open(&mut app, Page::Day).await;
    open(&mut app, Page::Settings).await;
    assert_eq!(asked(&log), 1, "opened again");
    run(&mut app, Message::Team(TeamMsg::DirectoryRefresh)).await;
    assert_eq!(asked(&log), 2, "the button asks again");
}

/// The page is opened, left and opened again before Harvest answers.
#[test]
fn a_request_on_its_way_is_not_sent_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = admin(dir.path(), crate::app::harvest_stub::NOBODY, true);
    let page = |page| Message::Nav(NavMsg::PageChanged(page));
    drop(app.update(page(Page::Settings)));
    assert!(app.is_running(AccountRequest::Directory));
    drop(app.update(page(Page::Day)));
    assert_eq!(app.update(page(Page::Settings)).units(), 0);
}

#[tokio::test]
async fn only_what_the_search_uses_is_kept_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = company();
    let mut app = admin(dir.path(), &url, true);
    open(&mut app, Page::Settings).await;
    let known = known(&app);
    for used in ["Grace Hopper", "grace@example.org", "42"] {
        assert!(known.contains(used), "{used}: {known}");
    }
    for unused in ["Long Ago", "left@", "144123", "admin"] {
        assert!(!known.contains(unused), "{unused}: {known}");
    }
    assert!(!dir.path().join("cache").exists());

    run(&mut app, Message::Team(TeamMsg::DirectoryPick(42))).await;
    assert_eq!(app.team.add_form.name_input, "Grace Hopper");
    assert_eq!(app.team.add_form.id_input, "42");

    let query = TeamMsg::DirectoryQueryChanged("gra".into());
    run(&mut app, Message::Team(query)).await;
    run(&mut app, Message::Team(TeamMsg::DirectoryPick(999))).await;
    assert_eq!(app.team.add_form.id_input, "42", "nobody has this number");
    assert_eq!(app.team.directory_query, "");
}

#[tokio::test]
async fn switching_team_lead_mode_off_and_logging_out_forget_the_list() {
    let toggle = || Message::Settings(SettingsMsg::TeamLeadModeToggle);
    for leave in [toggle(), Message::Settings(SettingsMsg::Disconnect)] {
        let dir = tempfile::tempdir().unwrap();
        let (url, log) = company();
        let mut app = admin(dir.path(), &url, false);
        open(&mut app, Page::Settings).await;
        run(&mut app, toggle()).await;
        assert_eq!(asked(&log), 1, "the page that uses it is open");
        assert!(known(&app).contains("Grace"));
        run(
            &mut app,
            Message::Team(TeamMsg::DirectoryQueryChanged("gra".into())),
        )
        .await;

        run(&mut app, leave).await;
        assert!(!known(&app).contains("Grace"), "{}", known(&app));
        assert_eq!(app.team.directory_query, "");
    }
}

#[test]
fn switching_team_lead_mode_off_stops_the_request() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = admin(dir.path(), crate::app::harvest_stub::NOBODY, true);
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    let request = app
        .account_requests
        .reads
        .handle_of(AccountRequest::Directory)
        .unwrap();
    assert!(!request.is_aborted());
    drop(app.update(Message::Settings(SettingsMsg::TeamLeadModeToggle)));
    assert!(request.is_aborted());
}

/// An answer that was on its way when the mode was switched off.
#[tokio::test]
async fn an_answer_that_comes_too_late_is_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = company();
    let mut app = admin(dir.path(), &url, true);
    let page = Message::Nav(NavMsg::PageChanged(Page::Settings));
    let answers = crate::app::harvest_stub::messages(app.update(page)).await;
    assert_eq!(answers.len(), 1, "{answers:?}");
    drop(app.update(Message::Settings(SettingsMsg::TeamLeadModeToggle)));
    for answer in answers {
        drop(app.update(answer));
    }
    assert!(!known(&app).contains("Grace"), "{}", known(&app));
    assert!(!app.is_running(AccountRequest::Directory));
}

/// Without a limit every message would send the request again.
#[tokio::test]
async fn a_failure_is_shown_and_tried_again_when_the_page_opens() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = stub(|_, _| (403, "{}".into()));
    let mut app = admin(dir.path(), &url, true);
    open(&mut app, Page::Settings).await;
    let error = "Your Harvest account has no permission for this.";
    assert_eq!(app.team.directory_error.as_deref(), Some(error));
    run(&mut app, Message::Team(TeamMsg::NameChanged("x".into()))).await;
    assert_eq!(asked(&log), 1);
    open(&mut app, Page::Settings).await;
    assert_eq!(asked(&log), 2);
}

#[tokio::test]
async fn a_user_who_is_no_administrator_never_asks() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = company();
    let mut app = admin(dir.path(), &url, true);
    app.harvest_user_is_admin = false;
    open(&mut app, Page::Settings).await;
    run(&mut app, Message::Team(TeamMsg::DirectoryRefresh)).await;
    assert_eq!(asked(&log), 0);
    assert_eq!(app.team.directory_error, None);
}

/// The page with the values covers the settings until they are confirmed.
#[tokio::test]
async fn the_page_with_the_values_does_not_ask_for_the_list() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = company();
    let mut app = admin(dir.path(), &url, true);
    app.page = Page::Settings;
    app.setup.step = Some(crate::app::SetupStep::Work);
    let typed = ApiToken::new("x");
    run(&mut app, Message::Connect(ConnectMsg::TokenChanged(typed))).await;
    assert_eq!(asked(&log), 0);
    app.setup.step = None;
    open(&mut app, Page::Settings).await;
    assert_eq!(asked(&log), 1);
}

/// A file with the list, as versions up to 1.13 wrote it, and what the app and a sync program
/// make of it.
fn write_old_lists(data_dir: &Path) {
    let cache = data_dir.join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    for name in [
        "company_users.json",
        "company_users.json.corrupt",
        "company_users-PC2.json",
        "project_assignments.json",
    ] {
        std::fs::write(cache.join(name), "{}").unwrap();
    }
}

fn cached(data_dir: &Path) -> Vec<String> {
    let files = std::fs::read_dir(data_dir.join("cache")).unwrap();
    files
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect()
}

fn start(data_dir: &Path) -> StartupStores {
    let bootstrap = easy_harvest_store::bootstrap::BootstrapConfig {
        data_dir: data_dir.to_path_buf(),
    };
    let now = easy_harvest_core::time::Timestamp::from_unix_seconds(1_736_942_400).unwrap();
    let at = (now, &easy_harvest_core::time::Zone::utc());
    crate::app::load_startup_stores(&bootstrap, None, at, false)
}

#[test]
fn a_file_with_the_list_is_gone_after_a_start() {
    let dir = tempfile::tempdir().unwrap();
    write_old_lists(dir.path());
    let stores = start(dir.path());
    assert!(!stores.settings.team_lead_mode);
    assert_eq!(cached(dir.path()), ["project_assignments.json"]);
}

/// v1.13 on another computer may have written it since the start.
#[test]
fn a_file_with_the_list_is_gone_after_logging_out() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = admin(dir.path(), crate::app::harvest_stub::NOBODY, true);
    write_old_lists(dir.path());
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert!(cached(dir.path()).is_empty(), "{:?}", cached(dir.path()));
}

#[test]
fn a_file_that_cannot_be_deleted_is_logged_and_not_shown() {
    let dir = tempfile::tempdir().unwrap();
    // A folder of that name cannot be deleted like a file.
    let stuck = dir.path().join("cache").join("company_users.json");
    std::fs::create_dir_all(&stuck).unwrap();
    let mut banner = None;
    let log = crate::logging::capture::capture_log(|| banner = start(dir.path()).notices.text());
    assert_eq!(banner, None);
    assert!(
        log.contains("could not remove a list of company users"),
        "{log}"
    );
}

#[test]
fn a_file_with_the_list_is_gone_after_a_change_to_its_folder() {
    let root = tempfile::tempdir().unwrap();
    let [old, new] = ["old", "new"].map(|name| root.path().join(name));
    let mut app = EasyHarvest::test_instance(&old);
    let mut settings = easy_harvest_core::state::settings::Settings::new(new.clone());
    settings.team_lead_mode = true;
    easy_harvest_store::settings::save(&settings).unwrap();
    write_old_lists(&new);
    app.settings_form.data_dir_input = new.display().to_string();
    let pointer = root.path().join("bootstrap.json");
    assert!(app.change_data_folder_now(&pointer).is_some());
    assert_eq!(app.settings.data_dir, new);
    assert_eq!(cached(&new), ["project_assignments.json"]);
}

/// They are in the state and the messages of the app, which somebody may log.
#[test]
fn debug_texts_of_the_team_name_nobody() {
    const PARTS: [&str; 3] = ["Chell", "Johnson", "aperture"];
    let (name, email) = ("Chell Johnson", "chell@aperture.example");
    let user = DirectoryUser {
        id: 11,
        name: name.into(),
        email: email.into(),
    };
    let mut member = team_member(11, name);
    let adjustment = OvertimeAdjustment {
        id: 1,
        date: "2026-01-15".into(),
        hours: 1.0,
        reason: format!("for {name}"),
    };
    let adjustments = &mut member.overtime_adjustments;
    adjustments.adjustments_for_mut(2026).push(adjustment);
    let team = TeamSettings {
        members: vec![member.clone()],
        ..TeamSettings::default()
    };
    let form = TeamMemberForm {
        name_input: name.into(),
        id_input: email.into(),
        error: Some(format!("{name} is in the team")),
        ..TeamMemberForm::default()
    };
    let mut page = TeamPageState::new();
    page.add_form = form.clone();
    page.directory = Some(vec![user.clone()]);
    page.directory_query = name.into();
    let mut texts = vec![
        format!("{user:?}"),
        format!("{member:?}"),
        format!("{team:?}"),
        format!("{form:?}"),
        format!("{page:?}"),
    ];
    for msg in [
        TeamMsg::NameChanged(name.into()),
        TeamMsg::HarvestIdChanged(email.into()),
        TeamMsg::DirectoryQueryChanged(name.into()),
        TeamMsg::DirectoryLoaded(Ok(vec![user])),
    ] {
        texts.push(format!("{:?}", Message::Team(msg)));
    }
    let reason = AdjustmentMsg::ReasonChanged(format!("for {name}"));
    let reason = Message::Adjustment(Person::Member(11), reason);
    texts.push(format!("{reason:?}"));
    let named: Vec<_> = texts
        .iter()
        .filter(|text| PARTS.iter().any(|part| text.contains(part)))
        .collect();
    assert!(named.is_empty(), "{named:#?}");
}

/// As in every other search of the app: the words in any order, without accents and in any case.
#[tokio::test]
async fn the_search_finds_words_in_any_order_and_without_accents() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = company();
    let mut app = admin(dir.path(), &url, true);
    open(&mut app, Page::Settings).await;
    let user = |id, name: &str, email: &str| DirectoryUser {
        id,
        name: name.into(),
        email: email.into(),
    };
    app.team.directory = Some(vec![
        user(11, "Chéll Jöhnson", "c.j@aperture.example"),
        user(12, "Doug Rattmann", "rat@aperture.example"),
    ]);
    for (query, found) in [
        ("johnson chell", vec![11]),
        ("RATT", vec![12]),
        ("rat@", vec![12]),
        ("aperture", vec![11, 12]),
        ("12", vec![12]),
        ("chell doug", vec![]),
        ("  ", vec![]),
    ] {
        app.team.directory_query = query.into();
        let ids: Vec<_> = app.team.found_in_directory().map(|user| user.id).collect();
        assert_eq!(ids, found, "{query}");
    }
}
