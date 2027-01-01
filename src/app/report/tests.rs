use super::*;
use crate::app::harvest_stub::{NOBODY, connected, names_refusal, run, stub};
use crate::app::{EasyHarvest, Message, NavMsg, Page, TeamMsg};
use crate::logging::capture::capture_log;

const NOT_REACHED: &str =
    "Harvest cannot be reached. Check your internet connection, VPN or proxy.";

/// Runs `message` in an app of user 471147114711 that talks to `url`; returns the app and the log.
fn after(dir: &std::path::Path, url: &str, page: Page, message: Message) -> (EasyHarvest, String) {
    let mut app = connected(dir, url);
    app.harvest_user_id = Some(471_147_114_711);
    app.page = page;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let log = capture_log(|| runtime.block_on(run(&mut app, message)));
    (app, log)
}

fn open(page: Page) -> Message {
    Message::Nav(NavMsg::PageChanged(page))
}

#[test]
fn a_banner_without_a_connection_names_no_address_and_the_log_no_user() {
    for (page, what) in [
        (Page::Day, "the day"),
        (Page::Stats, "the overtime"),
        (Page::Vacation, "the vacation"),
        (Page::Billable, "the billable hours"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (app, log) = after(dir.path(), NOBODY, Page::Settings, open(page));
        let told = format!("Could not load {what}: {NOT_REACHED}");
        let banner = app.notices.text().unwrap();
        assert!(banner.lines().any(|line| line == told), "{banner}");
        assert!(log.contains("http://127.0.0.1:9/time_entries"), "{log}");
        assert!(names_refusal(&log), "the cause: {log}");
        assert!(!log.contains("471147114711"), "{log}");
        assert!(!log.contains("from="), "{log}");
    }
}

#[test]
fn the_profile_and_the_company_list_say_it_too() {
    let dir = tempfile::tempdir().unwrap();
    let (app, _) = after(dir.path(), NOBODY, Page::Day, Message::LoadProfile);
    let banner = app.notices.text().unwrap();
    assert_eq!(
        banner,
        format!("Could not load user profile: {NOT_REACHED}")
    );

    let mut app = connected(dir.path(), NOBODY);
    app.harvest_user_is_admin = true;
    app.settings.team_lead_mode = true;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let load = Message::Team(TeamMsg::DirectoryRefresh);
    runtime.block_on(run(&mut app, load));
    assert_eq!(app.team.directory_error.as_deref(), Some(NOT_REACHED));
}

/// The account stands in the common settings, the token does not.
#[test]
fn a_token_that_is_refused_for_the_account_names_the_other_computer() {
    for (status, is_refused) in [(401, true), (403, true), (404, true), (503, false)] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _) = stub(move |_, _| (status, "{}".into()));
        let (app, _) = after(dir.path(), &url, Page::Day, Message::LoadProfile);
        let banner = app.notices.text().unwrap();
        let hint = " If the Harvest account was changed on another computer, connect here too.";
        assert_eq!(banner.ends_with(hint), is_refused, "{banner}");
    }
}

#[test]
fn an_error_of_harvest_is_told_by_its_status() {
    for (status, text) in [
        (
            401,
            "Authentication failed. Please check your API token and Account ID.",
        ),
        (403, "Your Harvest account has no permission for this."),
        (503, "Harvest reports a problem on its side: error 503."),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let (url, _) = stub(move |_, _| (status, "{}".into()));
        let (app, log) = after(dir.path(), &url, Page::Settings, open(Page::Billable));
        let told = format!("Could not load the billable hours: {text}");
        assert_eq!(app.notices.text(), Some(told));
        assert!(log.contains(text), "{log}");
    }
}

/// The text of a failed download is on screen too.
#[tokio::test]
async fn a_failed_download_names_no_address() {
    let url = format!("{NOBODY}/release?signature=abc");
    let e = crate::app::tasks::download_update(&url, None)
        .await
        .unwrap_err();
    assert_eq!(
        report(&e),
        "GitHub cannot be reached. Check your internet connection, VPN or proxy."
    );
    let log = full_text(&e);
    assert!(log.contains("http://127.0.0.1:9/release"), "{log}");
    assert!(!log.contains("signature"), "{log}");
}
