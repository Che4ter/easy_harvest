#![cfg(test)]
//! The lookup of the accounts of a token against a local stand-in for Harvest's login service.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;

use easy_harvest_core::secret::ApiToken;
use easy_harvest_harvest::accounts::{AccountsClient, HarvestAccount, TokenAccounts};
use easy_harvest_harvest::client::HarvestError;

/// A server that gives every request the answer `status`, with `headers` and `body`; its address
/// and the heads of the requests in small letters.
fn server(status: u16, headers: &str, body: &str) -> (String, mpsc::Receiver<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let reply = format!(
        "HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let (sender, requests) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut reader = BufReader::new(stream.unwrap());
            let lines = reader.by_ref().lines().map(|l| l.unwrap().to_lowercase());
            let head = lines.take_while(|line| !line.is_empty()).collect();
            drop(sender.send(head));
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });
    (url, requests)
}

async fn ask(url: &str) -> Result<TokenAccounts, HarvestError> {
    let client = AccountsClient::for_stub(&ApiToken::new("tok-1"), url)?;
    client.accounts().await
}

/// Chell works for Aperture Science and uses three products.
const ANSWER: &str = r#"{
    "user": {"id": 1498, "first_name": "Chell", "last_name": "Johnson", "email": "chell@aperture.example"},
    "accounts": [
        {"id": 10254, "name": "Aperture Science", "product": "harvest", "google_sso_required": false},
        {"id": 88888, "name": "Aperture Science", "product": "forecast"},
        {"id": 7, "name": "Black Mesa", "product": "crystal"}
    ]}"#;

#[tokio::test]
async fn the_harvest_accounts_of_the_token_are_found() {
    let (url, requests) = server(200, "", ANSWER);
    let found = ask(&url).await.unwrap();
    assert!(found.has_forecast);
    assert_eq!(found.unknown_products, ["crystal"]);
    let harvest: Vec<_> = found
        .harvest
        .iter()
        .map(|a| (a.id, a.name.as_str()))
        .collect();
    assert_eq!(harvest, [(10254, "Aperture Science")]);

    let head = requests.recv().unwrap();
    assert_eq!(head[0], "get /accounts http/1.1");
    let app = concat!("user-agent: easyharvest/", env!("CARGO_PKG_VERSION"));
    for line in ["authorization: bearer tok-1", app] {
        assert!(head.iter().any(|l| l == line), "{line}: {head:?}");
    }
    let names_an_account = |l: &String| l.starts_with("harvest-account-id");
    assert!(!head.iter().any(names_an_account), "{head:?}");
}

#[tokio::test]
async fn a_token_without_accounts_has_none() {
    let (url, requests) = server(200, "", r#"{"user": {}, "accounts": []}"#);
    let found = ask(&url).await.unwrap();
    assert!(found.harvest.is_empty() && found.unknown_products.is_empty());
    assert!(!found.has_forecast);
    assert_eq!(requests.try_iter().count(), 1);
}

#[tokio::test]
async fn an_answer_that_is_none_is_a_failure() {
    for body in [r#"{"accounts": 5}"#, "<html>Blocked by the company</html>"] {
        let e = ask(&server(200, "", body).0).await.unwrap_err();
        assert!(matches!(e, HarvestError::Unreadable { .. }), "{e:?}");
    }
    let e = ask(&server(401, "", ANSWER).0).await.unwrap_err();
    assert!(matches!(e, HarvestError::Unauthorized), "{e:?}");
}

/// The user can type the account ID instead, so nobody waits for the next try.
#[tokio::test]
async fn too_many_requests_are_a_failure_at_once() {
    let (url, requests) = server(429, "Retry-After: 1\r\n", "");
    let e = ask(&url).await.unwrap_err();
    assert!(matches!(e, HarvestError::RateLimited { .. }), "{e:?}");
    assert_eq!(requests.try_iter().count(), 1);
}

/// The token goes to no other host.
#[tokio::test]
async fn a_redirect_is_a_failure() {
    let (elsewhere, seen) = server(200, "", ANSWER);
    let location = format!("Location: {elsewhere}/accounts\r\n");
    for status in [301, 302, 303, 307, 308] {
        let e = ask(&server(status, &location, "").0).await.unwrap_err();
        assert!(
            matches!(e, HarvestError::Api { status: s } if s == status),
            "{e:?}"
        );
    }
    assert!(seen.try_recv().is_err(), "the other host was contacted");
}

/// Neither the token nor what Harvest knows about the person reaches a log.
#[tokio::test]
async fn debug_texts_and_errors_hold_no_personal_data() {
    let client = AccountsClient::for_stub(&ApiToken::new("tok-1"), "http://127.0.0.1:9").unwrap();
    let not_reached = client.accounts().await.unwrap_err();
    let person = r#"{"user": "Chell", "accounts": [{"id": "chell@aperture.example"}]}"#;
    let unreadable = ask(&server(200, "", person).0).await.unwrap_err();
    let account = HarvestAccount {
        id: 10254,
        name: "Aperture Science".into(),
    };
    let accounts = ask(&server(200, "", ANSWER).0).await.unwrap();
    for text in [
        format!("{client:?} {account:?} {accounts:?}"),
        format!("{not_reached:?} {not_reached}"),
        format!("{unreadable:?} {unreadable}"),
    ] {
        for known in ["tok-1", "hell", "aperture", "Aperture", "10254", "crystal"] {
            assert!(!text.contains(known), "{known}: {text}");
        }
    }
}

/// Only Harvest or a proxy that opens TLS could send this. It would stop the window or turn the
/// names around.
#[tokio::test]
async fn the_names_are_short_and_plain() {
    let name = format!("Aperture\\n\\u202eScience {}", "e".repeat(500));
    let account = format!(r#"{{"id": 1, "name": "{name}", "product": "harvest"}}"#);
    let answer = |n: usize| {
        format!(
            r#"{{"accounts": [{}]}}"#,
            vec![account.as_str(); n].join(",")
        )
    };
    let found = ask(&server(200, "", &answer(300)).0).await.unwrap().harvest;
    assert_eq!(found.len(), 100);
    assert!(
        found[0].name.starts_with("ApertureScience e"),
        "{}",
        found[0].name
    );
    assert_eq!(found[0].name.chars().count(), 80);

    let e = ask(&server(200, "", &answer(2000)).0).await.unwrap_err();
    assert!(matches!(e, HarvestError::TooLarge), "{e:?}");
}
