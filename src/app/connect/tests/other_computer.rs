//! Two computers with the same data folder: the account is in the common settings, the token on each
//! computer.

use super::*;
use crate::app::EntryMsg;
use crate::app::harvest_stub::{assignment, entry_msg, finish};

const BANNER: &str = "The Harvest account was changed on another computer. Connect here too.";
const STATUS: &str = "Connected as Chell Johnson · Account 10255";

/// Somebody who uses the account 10255 here, after another computer has written `account` into the
/// settings and the day page was opened.
async fn after_the_other_computer_wrote(account: &str, lookup: Reply) -> Case {
    let mut case = in_the_settings(lookup);
    let app = &mut case.app;
    app.client = app.hosts.harvest(&ApiToken::new("old"), "10255").ok();
    app.connect.connected_as = Some("Chell Johnson".into());
    app.save_settings().unwrap();
    let mut there = easy_harvest_store::settings::load(&app.settings.data_dir).0;
    assert_eq!(there.account_id, "10255");
    there.account_id = account.into();
    easy_harvest_store::settings::save(&there).unwrap();
    case.open(Page::Day).await;
    assert_eq!(case.app.settings.account_id, account);
    case
}

fn place(texts: &[String], text: &str) -> usize {
    let found = texts.iter().position(|t| t == text);
    found.unwrap_or_else(|| panic!("{text}: {texts:?}"))
}

#[tokio::test]
async fn a_change_of_the_account_elsewhere_is_told_and_blocks_nothing() {
    let lookup = accounts(&[SCIENCE, MESA]);
    let mut case = after_the_other_computer_wrote("10254", lookup).await;
    let texts = shown(&case.app).await;
    assert!(
        has(&texts, BANNER) && has(&texts, "Open settings"),
        "{texts:?}"
    );

    // Bookings still go to the account in use.
    let app = &mut case.app;
    app.assignments = vec![assignment(10, "Test chamber", 1)];
    app.recompute_project_options();
    for msg in [
        EntryMsg::ShowForm,
        EntryMsg::ProjectSelected(0),
        EntryMsg::HoursChanged("1:00".into()),
        EntryMsg::Submit,
    ] {
        let task = app.update(entry_msg(msg));
        finish(app, task).await;
    }
    assert_eq!(case.log.count("POST"), 1);

    // The button leads to the connection, which is at the end otherwise.
    drop(case.app.update(Message::Connect(ConnectMsg::OpenSettings)));
    assert_eq!(case.app.page, Page::Settings);
    let texts = shown(&case.app).await;
    assert!(has(&texts, STATUS), "{texts:?}");
    let is_first =
        |texts: &[String]| place(texts, "Connection") < place(texts, "Project Assignments");
    assert!(is_first(&texts), "{texts:?}");

    // A new token is taken for the account of the settings, without a question.
    case.type_token(TOKEN);
    case.submit().await;
    case.assert_connected("10254", "Chell Johnson, Aperture Science");
    // Without the profile step.
    case.open(Page::Day).await;
    case.open(Page::Settings).await;
    let texts = shown(&case.app).await;
    assert!(!has(&texts, BANNER) && !is_first(&texts), "{texts:?}");
}

/// What counts as the same person or the only account goes by the account in use.
#[tokio::test]
async fn after_a_change_elsewhere_the_account_in_use_can_be_kept() {
    let lookup = accounts(&[SCIENCE, MESA]);
    let mut case = after_the_other_computer_wrote("10254", lookup).await;
    case.open(Page::Settings).await;
    case.type_token(TOKEN);
    case.send(ConnectMsg::OtherAccount).await;
    case.send(ConnectMsg::Choose(10255)).await;
    case.assert_connected("10255", "Chell Johnson, Black Mesa");
    assert_eq!(case.app.setup.step, None, "nobody new");

    let lookup = accounts(&[MESA]);
    let mut case = after_the_other_computer_wrote("10254", lookup).await;
    case.open(Page::Settings).await;
    case.type_token(TOKEN);
    case.send(ConnectMsg::OtherAccount).await;
    assert_eq!(case.error(), NO_OTHER);
}

/// The token is still on this computer and goes on to work; only here it can be deleted.
#[tokio::test]
async fn after_a_log_out_elsewhere_the_connection_is_still_shown() {
    let mut case = after_the_other_computer_wrote("", nothing()).await;
    assert!(!has(&shown(&case.app).await, BANNER));
    case.open(Page::Settings).await;
    let texts = shown(&case.app).await;
    assert!(has(&texts, STATUS) && has(&texts, "Log out"), "{texts:?}");
}

/// Somebody who uses the account 10255 here and has not looked at the settings since another
/// computer has written the account 10254 there.
fn before_the_change_is_noticed(lookup: Reply) -> Case {
    let mut case = in_the_settings(lookup);
    let app = &mut case.app;
    app.client = app.hosts.harvest(&ApiToken::new("old"), "10255").ok();
    app.settings.harvest_web_address = Some("blackmesa.harvestapp.com".into());
    app.save_settings().unwrap();
    let mut there = case.saved();
    there.account_id = "10254".into();
    there.harvest_web_address = Some("aperture.harvestapp.com".into());
    easy_harvest_store::settings::save(&there).unwrap();
    assert_eq!(case.app.settings.account_id, "10255");
    case
}

#[tokio::test]
async fn right_after_a_connect_nobody_is_asked_to_connect() {
    for (lookup, account) in [
        (accounts(&[SCIENCE, MESA]), "10254"),
        (accounts(&[MESA]), "10255"),
    ] {
        let mut case = before_the_change_is_noticed(lookup);
        case.submit().await;
        assert_eq!(case.app.account_id_in_use(), account);
        assert_eq!(case.saved().account_id, account);
        let texts = shown(&case.app).await;
        assert!(!has(&texts, BANNER), "{account}: {texts:?}");
    }
}

#[tokio::test]
async fn a_log_out_leaves_the_account_of_another_computer() {
    for is_noticed in [true, false] {
        let mut case = before_the_change_is_noticed(nothing());
        if is_noticed {
            case.open(Page::Day).await;
            assert_eq!(case.app.settings.account_id, "10254");
        }
        drop(case.app.update(Message::Settings(SettingsMsg::Disconnect)));
        let saved = case.saved();
        assert_eq!(saved.account_id, "10254", "noticed: {is_noticed}");
        let address = saved.harvest_web_address.as_deref();
        assert_eq!(address, Some("aperture.harvestapp.com"));
        assert!(case.app.client.is_none());
        assert!(!has(&shown(&case.app).await, BANNER));
    }
}

/// Another computer writes the account 10254 with its web address, before or after the user of
/// 10255 was shown the accounts to choose from. Then they choose `account`.
async fn choose_around_a_change_elsewhere(account: i64, is_before: bool) -> Case {
    let mut case = in_the_settings(accounts(&[SCIENCE, MESA]));
    let app = &mut case.app;
    app.client = app.hosts.harvest(&ApiToken::new("old"), "10255").ok();
    app.settings.harvest_web_address = Some("blackmesa.harvestapp.com".into());
    app.save_settings().unwrap();
    let mut there = case.saved();
    there.account_id = "10254".into();
    there.harvest_web_address = Some("aperture.harvestapp.com".into());
    if is_before {
        easy_harvest_store::settings::save(&there).unwrap();
    }
    case.send(ConnectMsg::OtherAccount).await;
    assert_eq!(case.app.connect.choices.len(), 2);
    if !is_before {
        easy_harvest_store::settings::save(&there).unwrap();
    }
    case.send(ConnectMsg::Choose(account)).await;
    assert_eq!(case.app.account_id_in_use(), account.to_string());
    case
}

#[tokio::test]
async fn a_choice_after_a_change_elsewhere_counts_for_all_computers() {
    let case = choose_around_a_change_elsewhere(10255, true).await;
    assert_eq!(case.saved().account_id, "10255");
    assert!(!has(&shown(&case.app).await, BANNER));

    let case = choose_around_a_change_elsewhere(10254, true).await;
    let address = case.saved().harvest_web_address;
    assert_eq!(address.as_deref(), Some("aperture.harvestapp.com"));
}

/// The list can stand there for long, and the user has just said which account it is.
#[tokio::test]
async fn a_choice_counts_although_the_account_changed_elsewhere_while_the_list_was_open() {
    let case = choose_around_a_change_elsewhere(10255, false).await;
    let texts = shown(&case.app).await;
    assert!(!has(&texts, BANNER), "{texts:?}");
    assert_eq!(case.saved().account_id, "10255");
}

/// The address is the one of the account that both computers use now.
#[tokio::test]
async fn a_choice_keeps_the_web_address_that_came_from_elsewhere_while_the_list_was_open() {
    let case = choose_around_a_change_elsewhere(10254, false).await;
    let saved = case.saved();
    assert_eq!(saved.account_id, "10254");
    let address = saved.harvest_web_address.as_deref();
    assert_eq!(address, Some("aperture.harvestapp.com"));
}

/// The banner asks to connect here too, and the lookup is blocked. Whoever only presses "Connect"
/// again has not typed the old account.
#[tokio::test]
async fn without_the_lookup_the_account_of_the_other_computer_is_offered() {
    let mut case = after_the_other_computer_wrote("10254", NO_ANSWER).await;
    case.open(Page::Settings).await;
    case.type_token(TOKEN);
    case.submit().await;
    assert!(has(&shown(&case.app).await, "Account ID"));
    case.submit().await;
    assert_eq!(case.error(), "");
    assert_eq!(case.saved().account_id, "10254");
}

/// The other computer logs out and connects with another account; each time this one reads it.
#[tokio::test]
async fn the_field_for_the_id_follows_an_account_that_comes_after_a_log_out_elsewhere() {
    let mut case = after_the_other_computer_wrote("", nothing()).await;
    assert_eq!(case.app.connect.account_input, "10255", "it is in use here");
    let mut there = case.saved();
    there.account_id = "10254".into();
    easy_harvest_store::settings::save(&there).unwrap();
    case.open(Page::Settings).await;
    assert_eq!(case.app.settings.account_id, "10254");
    assert_eq!(case.app.connect.account_input, "10254");
}

#[tokio::test]
async fn an_id_that_was_typed_stays_when_the_account_changes_elsewhere() {
    let mut case = before_the_change_is_noticed(nothing());
    drop(
        case.app
            .update(Message::Connect(ConnectMsg::AccountChanged("10256".into()))),
    );
    case.open(Page::Day).await;
    assert_eq!(case.app.settings.account_id, "10254");
    assert_eq!(case.app.connect.account_input, "10256");
}

/// Nobody has chosen the account: the app took the one of the settings, which are changed before the
/// token is accepted. So the other computer keeps its account, and the banner asks.
#[tokio::test]
async fn an_account_the_app_took_by_itself_does_not_undo_a_change_elsewhere() {
    let mut case = in_the_settings(accounts(&[SCIENCE, MESA]));
    let app = &mut case.app;
    app.client = app.hosts.harvest(&ApiToken::new("old"), "10255").ok();
    app.settings.harvest_web_address = Some("blackmesa.harvestapp.com".into());
    app.save_settings().unwrap();
    case.type_token(TOKEN);
    let lookup = case.app.update(Message::Connect(ConnectMsg::Submit));
    let mut there = case.saved();
    there.account_id = "10254".into();
    there.harvest_web_address = Some("aperture.harvestapp.com".into());
    easy_harvest_store::settings::save(&there).unwrap();
    finish(&mut case.app, lookup).await;

    assert_eq!(case.app.account_id_in_use(), "10255");
    let saved = case.saved();
    assert_eq!(saved.account_id, "10254");
    let address = saved.harvest_web_address.as_deref();
    assert_eq!(address, Some("aperture.harvestapp.com"));
    case.open(Page::Day).await;
    assert!(has(&shown(&case.app).await, BANNER));
}
