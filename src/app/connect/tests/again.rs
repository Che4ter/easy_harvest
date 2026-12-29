//! A second try, a try that is given up, and what counts as typed after it.

use super::*;
use easy_harvest_store::token::legacy_file_path;

const OLD: &str = "GLaDOS-0";

fn connect(app: &mut EasyHarvest, msg: ConnectMsg) -> Task<Message> {
    app.update(Message::Connect(msg))
}

/// The only message of `task`.
async fn answer(task: Task<Message>) -> Message {
    let mut all = messages(task).await;
    assert_eq!(all.len(), 1, "{all:?}");
    all.remove(0)
}

/// [`in_the_settings`] with the old token in the credential store.
fn with_old_token(lookup: Reply) -> Case {
    let mut case = in_the_settings(lookup);
    case.store = MemoryStore::with_token(OLD);
    case.app.off_thread.credentials = Arc::new(case.store.clone());
    case
}

/// Two accounts are known for the token in use. Another token with one account is given up before
/// Harvest has accepted it, so the button must still lead to the second account.
#[tokio::test]
async fn a_token_that_was_given_up_does_not_hide_the_other_account() {
    let lookups = vec![accounts(&[SCIENCE, MESA]), accounts(&[MESA])];
    let mut case = Case::with_lookups(lookups, chell());
    case.submit().await;
    case.send(ConnectMsg::Choose(10255)).await;
    case.open(Page::Day).await;
    case.open(Page::Settings).await;
    assert!(has(&shown(&case.app).await, OTHER));

    case.type_token("GLaDOS-2");
    let lookup = connect(&mut case.app, ConnectMsg::Submit);
    let found = answer(lookup).await;
    drop(case.app.update(found));
    assert!(case.app.connect.connecting, "the token is being tried");
    case.type_token("");
    assert!(!case.app.connect.connecting);
    assert_eq!(case.store.stored().as_deref(), Some(TOKEN));
    let texts = shown(&case.app).await;
    assert!(has(&texts, OTHER), "{texts:?}");
}

/// The VPN is up at the second try: the account is found, so nobody has to type its ID.
#[tokio::test]
async fn the_field_for_the_id_goes_when_a_second_lookup_finds_the_accounts() {
    let lookups = vec![NO_ANSWER, accounts(&[SCIENCE, MESA])];
    let mut case = Case::with_lookups(lookups, chell());
    case.submit().await;
    assert!(has(&shown(&case.app).await, "Account ID"));
    case.submit().await;
    let texts = shown(&case.app).await;
    assert!(has(&texts, QUESTION), "{texts:?}");
    assert!(!has(&texts, "Account ID"), "{texts:?}");
}

/// The same with one account: no ID was typed, so there is none to check.
#[tokio::test]
async fn a_refusal_after_a_second_lookup_does_not_name_an_id_nobody_typed() {
    let lookups = vec![NO_ANSWER, accounts(&[SCIENCE])];
    let mut case = Case::with_lookups(lookups, (401, String::new()));
    case.submit().await;
    case.submit().await;
    assert_eq!(case.asked(0), ["/accounts", "/accounts", "/users/me"]);
    assert_eq!(case.app.connect.account_input, "");
    assert_eq!(case.error(), REFUSED);
}

/// It is only in memory, so a restart for an update would lose it.
#[tokio::test]
async fn a_token_that_could_not_be_stored_counts_as_not_saved() {
    let mut case = in_the_settings(accounts(&[MESA]));
    case.app.off_thread.credentials = Arc::new(MemoryStore::broken());
    case.submit().await;
    assert!(case.app.client.is_some() && case.app.token_notice.is_some());
    assert!(case.app.is_connect_typed());
}

/// The token is in the credential store; only the file of an older version could not be deleted.
#[tokio::test]
async fn a_stored_token_counts_as_saved_although_the_old_file_stays() {
    let mut case = in_the_settings(accounts(&[MESA]));
    // A folder of that name cannot be deleted as a file.
    std::fs::create_dir_all(legacy_file_path(&case.app.settings.data_dir)).unwrap();
    case.submit().await;
    let notice = case.app.token_notice.clone().unwrap_or_default();
    assert!(notice.contains("could not be deleted"), "{notice}");
    assert_eq!(case.store.stored().as_deref(), Some(TOKEN));
    assert!(!case.app.is_connect_typed(), "nothing is left to save");
}

/// A blank is no token, and the field hides what is in it.
#[tokio::test]
async fn a_blank_in_the_field_does_not_hide_the_stored_token() {
    for typed in ["", " "] {
        let mut case = with_old_token(accounts(&[SCIENCE, MESA]));
        case.type_token(typed);
        assert!(!case.app.is_connect_typed(), "{typed:?}");
        case.send(ConnectMsg::OtherAccount).await;
        assert_eq!(case.error(), "", "{typed:?}");
        assert_eq!(case.app.connect.choices.len(), 2, "{typed:?}");
    }
}

/// The same after the answer: the other token has only the account in use, so there was no choice.
#[tokio::test]
async fn a_token_without_another_account_does_not_hide_the_one_of_the_token_in_use() {
    let lookups = vec![accounts(&[SCIENCE, MESA]), accounts(&[MESA])];
    let mut case = Case::with_lookups(lookups, chell());
    case.submit().await;
    case.send(ConnectMsg::Choose(10255)).await;
    case.open(Page::Day).await;
    case.open(Page::Settings).await;
    case.type_token("GLaDOS-2");
    case.send(ConnectMsg::OtherAccount).await;
    assert_eq!(case.error(), NO_OTHER);
    case.type_token("");
    let texts = shown(&case.app).await;
    assert!(has(&texts, OTHER), "{texts:?}");
}
