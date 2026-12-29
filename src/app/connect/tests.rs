use super::*;
use crate::app::drawn::{draw, drawn_on, shown};
use crate::app::harvest_stub::{Log, NO_ANSWER, Request, messages, run, stub};
use crate::app::leaving::tests::download;
use crate::app::setup::tests::CARD;
use crate::app::{NavMsg, Page, SettingsMsg, SetupMsg, SetupStep};
use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::token::fake::MemoryStore;

mod again;
mod change;
mod other_computer;

pub(in crate::app) const TOKEN: &str = "GLaDOS-1";
const WORK: Option<SetupStep> = Some(SetupStep::Work);
const NOT_FOUND: &str =
    "Enter the account ID too. It is on the same page as the token, under Harvest, not Forecast.";
const REFUSED: &str = "Harvest does not accept this. Copy the token again, or create a new one.";
const QUESTION: &str = "Which account do you use for work?";

/// The message that Harvest accepted the token of `app` for the account `id`.
pub(in crate::app) fn accepted(app: &EasyHarvest, id: i64) -> Message {
    let connected = Connected {
        user_id: 7,
        user_name: "Chell Johnson".into(),
        account: HarvestAccount {
            id,
            name: "Aperture Science".into(),
        },
        cached: None,
    };
    Message::Connect(ConnectMsg::Checked(app.connect.request, Ok(connected)))
}

pub(in crate::app) type Reply = (u16, String);

/// The answer with `accounts`: ID, name and product of each.
pub(in crate::app) fn accounts(accounts: &[(i64, &str, &str)]) -> Reply {
    let accounts: Vec<_> = accounts
        .iter()
        .map(|(id, name, product)| serde_json::json!({"id": id, "name": name, "product": product}))
        .collect();
    let user = serde_json::json!({"id": 1, "first_name": "Chell", "last_name": "Johnson",
        "email": "chell@aperture.example"});
    let answer = serde_json::json!({"user": user, "accounts": accounts});
    (200, answer.to_string())
}

pub(in crate::app) fn chell() -> Reply {
    let user =
        r#"{"id":7,"first_name":"Chell","last_name":"Johnson","email":"chell@aperture.example"}"#;
    (200, user.into())
}

pub(in crate::app) const SCIENCE: (i64, &str, &str) = (10254, "Aperture Science", "harvest");
pub(in crate::app) const MESA: (i64, &str, &str) = (10255, "Black Mesa", "harvest");

/// The answer to a page load of somebody who has booked nothing.
pub(in crate::app) fn nothing() -> Reply {
    let lists =
        r#"{"time_entries":[],"project_assignments":[],"results":[],"users":[],"total_pages":1}"#;
    (200, lists.into())
}

/// An app that asks for the token, with one in its field. Harvest answers the two questions with
/// `accounts` and `user`.
struct Case {
    app: EasyHarvest,
    log: Log,
    /// How many requests came before the app was connected and loaded its pages.
    questions: usize,
    store: MemoryStore,
    _dir: tempfile::TempDir,
}

impl Case {
    fn new(accounts: Reply, user: Reply) -> Self {
        Self::with_lookups(vec![accounts], user)
    }

    /// Harvest answers one question for the accounts after the other, and all later ones like the
    /// last.
    fn with_lookups(lookups: Vec<Reply>, user: Reply) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let asked = std::sync::atomic::AtomicUsize::new(0);
        let (url, log) = stub(move |request: &Request, _| match request.path.as_str() {
            "/accounts" => {
                let n = asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                lookups[n.min(lookups.len() - 1)].clone()
            }
            "/users/me" => user.clone(),
            _ => nothing(),
        });
        let store = MemoryStore::default();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.page = Page::Settings;
        app.hosts = Hosts::Stub(url);
        app.off_thread.credentials = std::sync::Arc::new(store.clone());
        let mut case = Self {
            app,
            log,
            questions: 0,
            store,
            _dir: dir,
        };
        case.type_token(TOKEN);
        case
    }

    fn type_token(&mut self, token: &str) {
        let token = ConnectMsg::TokenChanged(ApiToken::new(token));
        drop(self.app.update(Message::Connect(token)));
    }

    fn type_account(&mut self, id: &str) {
        let id = ConnectMsg::AccountChanged(id.into());
        drop(self.app.update(Message::Connect(id)));
    }

    /// Sends `msg` and everything that follows from it, to the end.
    async fn send(&mut self, msg: ConnectMsg) {
        let mut waiting = vec![Message::Connect(msg)];
        while let Some(message) = waiting.pop() {
            if matches!(message, Message::Connect(_)) {
                self.questions = self.log.all().len();
            }
            waiting.extend(messages(self.app.update(message)).await);
        }
        assert!(!self.app.connect.connecting && !self.app.is_loading(&self.app.page));
    }

    /// The settings in their file.
    fn saved(&self) -> Settings {
        easy_harvest_store::settings::load(&self.app.settings.data_dir).0
    }

    async fn open(&mut self, page: Page) {
        run(&mut self.app, Message::Nav(NavMsg::PageChanged(page))).await;
    }

    async fn submit(&mut self) {
        self.send(ConnectMsg::Submit).await;
    }

    /// The paths Harvest was asked for to connect, without the first `before` ones.
    fn asked(&self, before: usize) -> Vec<String> {
        let all = self.log.all();
        all[before..self.questions]
            .iter()
            .map(|r| r.path.clone())
            .collect()
    }

    fn error(&self) -> &str {
        self.app.connect.error.as_deref().unwrap_or_default()
    }

    /// Nothing is kept of a token Harvest did not accept.
    fn assert_nothing_saved(&self) {
        assert_eq!(self.store.stored(), None);
        assert_eq!(self.app.settings.account_id, "");
        assert!(self.app.client.is_none());
        assert_eq!(self.app.setup.step, None);
    }

    fn assert_connected(&self, account: &str, names: &str) {
        assert_eq!(self.error(), "");
        assert_eq!(self.store.stored().as_deref(), Some(TOKEN));
        assert_eq!(self.saved().account_id, account);
        assert_eq!(self.app.connect.connected_as.as_deref(), Some(names));
        assert!(self.app.client.is_some());
    }
}

pub(in crate::app) fn has(texts: &[String], text: &str) -> bool {
    texts.iter().any(|t| t == text)
}

#[tokio::test]
async fn one_account_is_taken_without_a_question() {
    let forecast = (88888, "Aperture Science", "forecast");
    let mut case = Case::new(accounts(&[SCIENCE, forecast]), chell());
    assert!(!has(&shown(&case.app).await, "Account ID"));
    case.submit().await;
    assert_eq!(case.asked(0), ["/accounts", "/users/me"]);
    case.assert_connected("10254", "Chell Johnson, Aperture Science");
    assert_eq!(case.app.setup.step, WORK, "the profile comes next");
}

#[tokio::test]
async fn several_accounts_are_a_question() {
    let mut case = Case::new(accounts(&[SCIENCE, MESA]), chell());
    case.submit().await;
    case.assert_nothing_saved();
    let texts = shown(&case.app).await;
    for text in [QUESTION, "Aperture Science", "Black Mesa"] {
        assert!(has(&texts, text), "{text}: {texts:?}");
    }
    // The names are the buttons.
    assert!(!has(&texts, "Connect"), "{texts:?}");

    case.send(ConnectMsg::Choose(10255)).await;
    assert_eq!(case.asked(0), ["/accounts", "/users/me"]);
    case.assert_connected("10255", "Chell Johnson, Black Mesa");
}

#[tokio::test]
async fn accounts_of_the_same_name_show_their_number() {
    let twin = (10255, "Aperture Science", "harvest");
    let other = (3, "Black Mesa", "harvest");
    let mut case = Case::new(accounts(&[SCIENCE, twin, other]), chell());
    case.submit().await;
    let texts = shown(&case.app).await;
    for text in [
        "Aperture Science (10254)",
        "Aperture Science (10255)",
        "Black Mesa",
    ] {
        assert!(has(&texts, text), "{text}: {texts:?}");
    }
}

/// The names of the products are known from the documentation of Harvest only, so nobody may be
/// stuck when they are others.
#[tokio::test]
async fn without_a_harvest_account_the_account_id_is_typed() {
    let ask = "No Harvest account was found for this token. Do you know your account ID? Enter it here. It is on the same page as the token, under Harvest, not Forecast.";
    let forecast = "This token belongs to an account without Harvest, for example Forecast only. Log in to Harvest with your work address and create the token there.";
    let both = format!("{forecast} {ask}");
    let only_forecast = (88888, "Aperture Science", "forecast");
    let unknown = (10254, "Aperture Science", "harvest-2");
    for (found, text) in [
        (&[only_forecast][..], both.as_str()),
        (&[unknown], ask),
        (&[], ask),
        (&[unknown, only_forecast], &both),
    ] {
        let mut case = Case::new(accounts(found), chell());
        case.submit().await;
        assert_eq!(case.error(), text);
        assert_eq!(case.asked(0), ["/accounts"]);
        case.assert_nothing_saved();
        let texts = shown(&case.app).await;
        assert!(has(&texts, text) && has(&texts, "Account ID"), "{texts:?}");
        assert!(!has(&texts, "Aperture Science"), "{texts:?}");

        case.type_account("10254");
        case.submit().await;
        assert_eq!(case.asked(1), ["/users/me"]);
        case.assert_connected("10254", "Chell Johnson");
    }
}

/// The text tells the user to make another token: that one has its account.
#[tokio::test]
async fn another_token_is_looked_up_after_one_without_harvest() {
    let mut case = Case::new(
        accounts(&[(88888, "Aperture Science", "forecast")]),
        chell(),
    );
    case.submit().await;
    case.type_token("GLaDOS-2");
    assert!(!has(&shown(&case.app).await, "Account ID"));
    case.submit().await;
    assert_eq!(case.asked(0), ["/accounts", "/accounts"]);
}

/// The VPN was not up yet. The ID in the field is the one in use, not one the user typed.
#[tokio::test]
async fn another_token_is_looked_up_after_a_failed_lookup() {
    let lookups = vec![NO_ANSWER, accounts(&[SCIENCE])];
    let mut case = Case::with_lookups(lookups, chell());
    case.app.settings.account_id = "10255".into();
    case.app.connect = ConnectForm::new("10255");
    case.type_token("GLaDOS-2");
    case.submit().await;
    case.type_token(TOKEN);
    case.submit().await;
    assert_eq!(case.asked(0), ["/accounts", "/accounts", "/users/me"]);
    case.assert_connected("10254", "Chell Johnson, Aperture Science");
}

/// Only Harvest or a proxy that opens TLS could send this; the window stays usable.
#[tokio::test]
async fn every_button_of_the_setup_can_be_reached_with_many_accounts() {
    let names: Vec<String> = (1..=12).map(|n| format!("Test chamber {n}")).collect();
    let many = (1..)
        .zip(&names)
        .map(|(id, name)| (id, name.as_str(), "harvest"));
    let many: Vec<_> = many.collect();
    let mut case = Case::new(accounts(&many), chell());
    case.submit().await;
    let window = iced::Size::new(480.0, 480.0);
    let view = case.app.view(iced::window::Id::unique());
    let drawn = draw(view, window).await;
    let card = drawn.card("Test chamber 12", window.width);
    assert_eq!(card.width, CARD, "{card:?}");
    let texts = drawn.texts;
    let find = |part: &str| texts.iter().find(|(text, _)| text.contains(part));
    let (last, back) = (find("Test chamber 12"), find("Back"));
    let (last, back) = (last.unwrap().1, back.unwrap().1);
    assert!(
        last.height > 10.0 && back.height > 10.0,
        "{last:?} {back:?}"
    );
    assert!(back.y > last.y + last.height, "{last:?} {back:?}");
    // So many accounts leave the card where it is with two of them.
    let mut two = Case::new(accounts(&many[..2]), chell());
    two.submit().await;
    let view = two.app.view(iced::window::Id::unique());
    let few = drawn_on(view, window).await.0;
    let few = few.iter().find(|(text, _)| text.contains("Back")).unwrap();
    assert_eq!(back.x, few.1.x);
}

/// Without this line nobody would know why the account is not found.
#[test]
fn accounts_of_an_unknown_product_are_counted_in_the_log() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let endless = format!("crystal\nERROR {}", "é".repeat(500));
    let mut case = Case::new(
        accounts(&[
            SCIENCE,
            (3, "Black Mesa", "portal"),
            (4, "Black Mesa", "portal"),
            (5, "Black Mesa", &endless),
        ]),
        chell(),
    );
    // A settings file that is missing would be another line.
    case.app.save_settings().unwrap();
    let log = crate::logging::capture::capture_log(|| runtime.block_on(case.submit()));
    assert!(log.contains("accounts=3"), "{log}");
    assert!(
        log.contains("crystal\\nERROR é") && log.contains('…'),
        "{log}"
    );
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.chars().count() < 300, "{log}");
    for known in [TOKEN, "Chell", "chell", "Mesa", "Aperture", "10254"] {
        assert!(!log.contains(known), "{known}: {log}");
    }
    case.assert_connected("10254", "Chell Johnson, Aperture Science");

    let mut case = Case::new(accounts(&[SCIENCE, (3, "Black Mesa", "forecast")]), chell());
    case.app.save_settings().unwrap();
    let log = crate::logging::capture::capture_log(|| runtime.block_on(case.submit()));
    assert_eq!(log, "", "both products are known");
}

/// The company can block the address, and Harvest does not document it for personal tokens: the
/// app then works as it did before it knew the address.
#[tokio::test]
async fn without_the_lookup_the_account_id_is_typed() {
    for (answer, cause) in [
        (NO_ANSWER, "The connection to Harvest broke off"),
        ((401, String::new()), "API error (401)"),
        ((404, String::new()), "API error (404)"),
        ((302, String::new()), "API error (302)"),
        (
            (200, "<html>Blocked</html>".into()),
            "Harvest sent an answer the app cannot read (line 1, column 1)",
        ),
    ] {
        let mut case = Case::new(answer, chell());
        case.submit().await;
        let error = format!("The app could not find your account by itself: {cause}. {NOT_FOUND}");
        assert_eq!(case.error(), error);
        case.assert_nothing_saved();
        let texts = shown(&case.app).await;
        assert!(
            has(&texts, &error) && has(&texts, "Account ID"),
            "{texts:?}"
        );

        // Without an ID there is only the lookup to try again.
        case.submit().await;
        assert_eq!(case.error(), error);
        assert_eq!(case.asked(0), ["/accounts", "/accounts"]);

        case.type_account("Aperture");
        case.submit().await;
        assert!(case.error().starts_with("Enter the account ID."));

        case.type_account(" 10254 ");
        case.submit().await;
        assert_eq!(case.asked(2), ["/users/me"]);
        case.assert_connected("10254", "Chell Johnson");
    }
}

/// What the real Harvest answers to a wrong ID is not known, so each refusal names both.
#[tokio::test]
async fn a_refusal_says_what_to_check() {
    for (status, is_refusal) in [(401, true), (403, true), (404, true), (500, false)] {
        for is_typed in [false, true] {
            let found = if is_typed {
                NO_ANSWER
            } else {
                accounts(&[SCIENCE])
            };
            let mut case = Case::new(found, (status, String::new()));
            case.submit().await;
            if is_typed {
                case.type_account("10254");
                case.submit().await;
            }
            let expected = match (is_refusal, is_typed) {
                (true, true) => format!("{REFUSED} Check the token and the account ID."),
                (true, false) => REFUSED.to_owned(),
                (false, _) => "Harvest reports a problem on its side: error 500.".to_owned(),
            };
            assert_eq!(case.error(), expected, "{status}, typed: {is_typed}");
            case.assert_nothing_saved();
        }
    }
}

#[tokio::test]
async fn a_token_that_can_be_none_is_not_sent() {
    let mut case = Case::new(accounts(&[SCIENCE]), chell());
    for (typed, text) in [
        (
            "1234567",
            "This looks like the account ID. Paste the token.",
        ),
        (
            " 1234567\n",
            "This looks like the account ID. Paste the token.",
        ),
        ("  ", "Paste the token."),
    ] {
        case.type_token(typed);
        case.submit().await;
        assert_eq!(case.error(), text);
    }
    assert_eq!(case.log.all().len(), 0);

    case.type_token(" GLaDOS-1 \r\n");
    case.submit().await;
    case.assert_connected("10254", "Chell Johnson, Aperture Science");
}

/// Enter twice, or Enter and the button.
#[tokio::test]
async fn a_second_submit_does_not_ask_again() {
    let mut case = Case::new(accounts(&[SCIENCE]), chell());
    let first = case.app.update(Message::Connect(ConnectMsg::Submit));
    let second = case.app.update(Message::Connect(ConnectMsg::Submit));
    assert_eq!(second.units(), 0);
    drop(first);
}

/// The answer to an old token must not connect with the new one, and nobody is connected who has
/// left the page: after "Back" that would write into the folder they are about to change.
#[tokio::test]
async fn a_late_answer_changes_nothing() {
    for change in [
        Message::Connect(ConnectMsg::TokenChanged(ApiToken::new("GLaDOS-2"))),
        Message::Connect(ConnectMsg::AccountChanged("3".into())),
        Message::Settings(SettingsMsg::Disconnect),
        // Every way out of the page.
        Message::Setup(SetupMsg::Back),
        Message::Nav(NavMsg::PageChanged(Page::Day)),
        Message::WindowCloseRequested(iced::window::Id::unique()),
    ] {
        let mut case = Case::new(accounts(&[SCIENCE, MESA]), chell());
        case.app.window.tray_available = true;
        let lookup = case.app.update(Message::Connect(ConnectMsg::Submit));
        drop(case.app.update(change.clone()));
        for late in messages(lookup).await {
            drop(case.app.update(late));
        }
        assert!(case.app.connect.choices.is_empty(), "{change:?}");
        assert!(!case.app.connect.connecting);

        case.type_token(TOKEN);
        case.submit().await;
        let check = case.app.update(Message::Connect(ConnectMsg::Choose(10254)));
        drop(case.app.update(change.clone()));
        let step = case.app.setup.step;
        for late in messages(check).await {
            drop(case.app.update(late));
        }
        assert_eq!(case.store.stored(), None, "{change:?}");
        assert!(case.app.client.is_none());
        assert_eq!(case.app.setup.step, step, "{change:?}");
    }
}

#[tokio::test]
async fn logging_out_forgets_the_token_and_the_names() {
    let mut case = Case::new(accounts(&[SCIENCE]), chell());
    case.submit().await;
    drop(case.app.update(Message::Settings(SettingsMsg::Disconnect)));
    let form = &case.app.connect;
    assert!(form.token_input.is_empty());
    assert_eq!(
        (form.account_input.as_str(), &form.connected_as),
        ("", &None)
    );
}

/// Neither the token nor what Harvest knows about the person is for the log.
#[tokio::test]
async fn debug_texts_hold_neither_the_token_nor_names() {
    let mut case = Case::new(accounts(&[SCIENCE, MESA]), chell());
    let mut texts = Vec::new();
    let mut waiting = vec![Message::Connect(ConnectMsg::Submit)];
    while let Some(message) = waiting.pop() {
        texts.push(format!("{message:?}"));
        waiting = messages(case.app.update(message)).await;
        texts.push(format!("{:?} {:?}", case.app.connect, case.app));
        if waiting.is_empty() && texts.len() < 5 {
            waiting.push(Message::Connect(ConnectMsg::Choose(10254)));
        }
        waiting.retain(|m| matches!(m, Message::Connect(_)));
    }
    case.assert_connected("10254", "Chell Johnson, Aperture Science");
    let user = CurrentUserInfo {
        id: 7,
        is_admin: false,
        name: "Chell Johnson".into(),
    };
    texts.push(format!(
        "{user:?} {:?}",
        ConnectMsg::TokenChanged(ApiToken::new(TOKEN))
    ));
    for text in texts {
        for known in [TOKEN, "Chell", "Aperture", "aperture", "Mesa"] {
            assert!(!text.contains(known), "{known}: {text}");
        }
    }
}

/// The failure goes to the log, without the token and the answer.
#[test]
fn a_failed_lookup_is_logged_without_personal_data() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let person =
        r#"{"user": {"first_name": "Chell"}, "accounts": [{"id": "chell@aperture.example"}]}"#;
    for (answer, cause) in [
        (NO_ANSWER, "/accounts"),
        ((200, person.to_owned()), "cannot read"),
    ] {
        let mut case = Case::new(answer, chell());
        let log = crate::logging::capture::capture_log(|| runtime.block_on(case.submit()));
        assert!(log.contains(cause), "{log}");
        for known in [TOKEN, "Chell", "chell"] {
            assert!(!log.contains(known), "{known}: {log}");
        }
    }
}

// ── In the settings ──────────────────────────────────────────────────────────

/// [`Case`] of somebody who uses the account 10255 already.
fn in_the_settings(accounts: Reply) -> Case {
    let mut case = Case::new(accounts, chell());
    case.app.settings.account_id = "10255".into();
    case.app.connect = ConnectForm::new("10255");
    case.app.harvest_user_id = Some(7);
    case.app.client =
        HarvestClient::for_stub(&ApiToken::new("old"), "10255", "http://127.0.0.1:9").ok();
    case.type_token(TOKEN);
    case
}

#[tokio::test]
async fn a_new_token_keeps_the_account_in_use() {
    let mut case = in_the_settings(accounts(&[SCIENCE, MESA]));
    case.app.settings_form.holidays_input = "27".into();
    case.submit().await;
    case.assert_connected("10255", "Chell Johnson, Black Mesa");
    // The settings stay open, with what was typed elsewhere.
    assert_eq!(case.app.setup.step, None);
    assert_eq!(case.app.settings_form.holidays_input, "27");
    let texts = shown(&case.app).await;
    let status = "Connected as Chell Johnson, Black Mesa · Account 10255";
    assert!(has(&texts, status), "{texts:?}");
    assert!(!has(&texts, "Account ID"), "{texts:?}");
}

#[tokio::test]
async fn a_token_of_another_account_changes_the_account() {
    let mut case = in_the_settings(accounts(&[SCIENCE]));
    case.submit().await;
    case.assert_connected("10254", "Chell Johnson, Aperture Science");
    assert_eq!(case.app.setup.step, WORK, "the profile may be another one");
}

#[tokio::test]
async fn the_field_for_the_id_holds_the_one_in_use() {
    let mut case = in_the_settings(NO_ANSWER);
    assert!(!has(&shown(&case.app).await, "Account ID"));
    case.submit().await;
    assert!(has(&shown(&case.app).await, "Account ID"));
    assert_eq!(case.app.connect.account_input, "10255");
    case.submit().await;
    assert_eq!(case.asked(0), ["/accounts", "/users/me"]);
    case.assert_connected("10255", "Chell Johnson");
}

const OTHER: &str = "Use another account";

/// Somebody who has chosen the wrong one could only log out, and that deletes the token.
#[tokio::test]
async fn a_wrong_choice_of_the_account_can_be_corrected() {
    let mut case = in_the_settings(accounts(&[SCIENCE, MESA]));
    case.submit().await;
    case.assert_connected("10255", "Chell Johnson, Black Mesa");
    let texts = shown(&case.app).await;
    assert!(has(&texts, OTHER) && !has(&texts, QUESTION), "{texts:?}");

    case.send(ConnectMsg::OtherAccount).await;
    let texts = shown(&case.app).await;
    for text in [QUESTION, "Aperture Science", "Black Mesa"] {
        assert!(has(&texts, text), "{text}: {texts:?}");
    }
    assert!(!has(&texts, OTHER), "{texts:?}");
    case.assert_connected("10255", "Chell Johnson, Black Mesa");

    case.send(ConnectMsg::Choose(10254)).await;
    case.assert_connected("10254", "Chell Johnson, Aperture Science");
    assert_eq!(case.app.setup.step, WORK);
}

/// After a start the app does not know how many accounts the token has, and the field is empty.
#[tokio::test]
async fn another_account_is_asked_for_with_the_stored_token() {
    let stored = |lookup: Reply| {
        let mut case = in_the_settings(lookup);
        case.type_token("");
        case.store = MemoryStore::with_token(TOKEN);
        case.app.off_thread.credentials = std::sync::Arc::new(case.store.clone());
        case
    };
    let mut case = stored(accounts(&[SCIENCE, MESA]));
    assert!(has(&shown(&case.app).await, OTHER));
    case.send(ConnectMsg::OtherAccount).await;
    case.send(ConnectMsg::Choose(10255)).await;
    case.assert_connected("10255", "Chell Johnson, Black Mesa");
    assert_eq!(case.app.setup.step, None, "nothing has changed");

    let mut case = stored(accounts(&[MESA]));
    case.send(ConnectMsg::OtherAccount).await;
    assert_eq!(case.error(), "This token has no other account.");
    assert_eq!(case.asked(0), ["/accounts"]);
    assert!(!has(&shown(&case.app).await, OTHER));

    // An account that was typed in need not be among those of the lookup.
    let mut case = stored(accounts(&[SCIENCE]));
    case.send(ConnectMsg::OtherAccount).await;
    assert!(has(&shown(&case.app).await, "Aperture Science"));

    let mut case = stored(NO_ANSWER);
    case.send(ConnectMsg::OtherAccount).await;
    assert!(has(&shown(&case.app).await, "Account ID"));

    let mut case = in_the_settings(accounts(&[MESA]));
    case.type_token("");
    case.send(ConnectMsg::OtherAccount).await;
    assert_eq!(case.error(), "Paste the token.");
}

/// The next new token keeps the account again.
#[tokio::test]
async fn a_new_token_after_the_question_is_not_a_question() {
    let mut case = in_the_settings(accounts(&[SCIENCE, MESA]));
    case.send(ConnectMsg::OtherAccount).await;
    case.type_token(TOKEN);
    case.submit().await;
    case.assert_connected("10255", "Chell Johnson, Black Mesa");
}

/// After a start the name comes with the user; the name of the company is not stored.
#[tokio::test]
async fn the_name_is_shown_after_a_start_too() {
    let mut case = in_the_settings(NO_ANSWER);
    let texts = shown(&case.app).await;
    assert!(has(&texts, "Connected · Account 10255"), "{texts:?}");
    let user = CurrentUserInfo {
        id: 7,
        is_admin: false,
        name: "Chell Johnson".into(),
    };
    drop(case.app.update(Message::CurrentUserLoaded(Ok(user))));
    let texts = shown(&case.app).await;
    let status = "Connected as Chell Johnson · Account 10255";
    assert!(has(&texts, status), "{texts:?}");
}

#[tokio::test]
async fn the_way_to_the_token_is_told_in_the_setup_and_in_the_settings() {
    let setup = Case::new(NO_ANSWER, chell());
    let settings = in_the_settings(NO_ANSWER);
    for case in [setup, settings] {
        let texts = shown(&case.app).await;
        for text in [
            "1. Open the Harvest page and log in.",
            "Open the Harvest page",
            "id.getharvest.com/developers",
            "2. Create a personal access token there.",
            "3. Copy it now. Harvest shows it only once.",
            "4. Paste it here.",
            "Connect",
        ] {
            assert!(has(&texts, text), "{text}: {texts:?}");
        }
    }
}

/// The token is saved, so the field that still holds it has nothing that a restart would lose.
#[tokio::test]
async fn an_update_does_not_wait_for_the_token_that_has_just_connected() {
    let mut case = Case::new(accounts(&[SCIENCE]), chell());
    case.submit().await;
    // Fills the other fields, which the case has not.
    case.open(Page::Settings).await;
    assert!(!case.app.connect.token_input.is_empty());
    download(&mut case.app);
    assert!(case.app.is_installing());
}
