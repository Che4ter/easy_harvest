//! The client against a local stand-in for Harvest: path, auth headers and parsing.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;

use easy_harvest_core::secret::ApiToken;
use easy_harvest_harvest::client::HarvestClient;

/// Reads one request head, sends it to `sent`, answers `200` with `body`.
fn serve_once(
    listener: &TcpListener,
    body: &str,
    sent: &mpsc::Sender<String>,
) -> std::io::Result<()> {
    let (stream, _) = listener.accept()?;
    let mut reader = BufReader::new(stream);
    let mut head = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        head.push_str(&line);
    }
    drop(sent.send(head));
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let stream: &mut TcpStream = reader.get_mut();
    stream.write_all(reply.as_bytes())
}

/// A local stand-in for Harvest that answers one request; returns its base URL and the request head.
fn one_shot_stub(body: &'static str) -> std::io::Result<(String, mpsc::Receiver<String>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", listener.local_addr()?);
    let (sender, receiver) = mpsc::channel();
    // Detached: it ends with its one request, or with the test process.
    std::thread::spawn(move || drop(serve_once(&listener, body, &sender)));
    Ok((url, receiver))
}

#[tokio::test]
async fn current_user_request_carries_path_and_auth_and_parses() {
    let (url, head) = one_shot_stub(
        r#"{"id":7,"first_name":"Ada","last_name":"Lovelace","email":"ada@example.org","weekly_capacity":144000}"#,
    )
    .unwrap();
    let client = HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", &url).unwrap();

    let user = client.get_current_user().await.unwrap();

    assert_eq!((user.id, user.first_name.as_str()), (7, "Ada"));
    assert_eq!(user.weekly_capacity, Some(144_000));
    let head = head.recv().unwrap();
    let lines: Vec<String> = head.lines().map(str::to_lowercase).collect();
    assert_eq!(lines[0], "get /users/me http/1.1");
    assert!(
        lines.contains(&"authorization: bearer tok-1".to_owned()),
        "{head}"
    );
    assert!(
        lines.contains(&"harvest-account-id: 4242".to_owned()),
        "{head}"
    );
}

#[tokio::test]
async fn running_entry_request_asks_for_the_users_running_timer() {
    let (url, head) = one_shot_stub(
        r#"{"time_entries":[{"id":7,"spent_date":"2026-12-16","hours":3.0,"hours_without_timer":null,"rounded_hours":null,"notes":null,"is_locked":false,"is_running":true,"is_billed":false,"timer_started_at":null,"project":{"id":1,"name":"P","code":null},"task":{"id":1,"name":"T"},"client":{"id":1,"name":"C"},"user":{"id":42,"name":null},"created_at":"x","updated_at":"x"}],"total_pages":1}"#,
    )
    .unwrap();
    let client = HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", &url).unwrap();

    let entry = client.running_entry(42).await.unwrap().unwrap();

    assert_eq!((entry.id, entry.is_running), (7, true));
    let first = head.recv().unwrap().lines().next().unwrap().to_lowercase();
    assert!(first.starts_with("get /time_entries?"), "{first}");
    assert!(
        first.contains("is_running=true") && first.contains("user_id=42"),
        "{first}"
    );
}

/// A redirect would hand the request body and the account ID to another host.
#[tokio::test]
async fn a_redirect_is_not_followed() {
    let target = TcpListener::bind("127.0.0.1:0").unwrap();
    target.set_nonblocking(true).unwrap();
    let location = format!("http://{}/users/me", target.local_addr().unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut head = BufReader::new(stream.try_clone().unwrap()).lines();
        while head.next().is_some_and(|line| !line.unwrap().is_empty()) {}
        let reply = format!(
            "HTTP/1.1 307 Temporary Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(reply.as_bytes()).unwrap();
    });
    let client = HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", &url).unwrap();

    let err = client.get_current_user().await.unwrap_err();

    assert_eq!(err.to_string(), "API error (307)");
    assert!(
        target.accept().is_err(),
        "the redirect target was contacted"
    );
}
