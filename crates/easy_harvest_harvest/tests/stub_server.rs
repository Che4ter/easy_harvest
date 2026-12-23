//! The client against a local stand-in for Harvest: path, auth headers and parsing.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;

use easy_harvest_core::models::{CreateTimeEntry, UpdateTimeEntry};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_harvest::client::{HarvestClient, HarvestError};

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

/// Without a user, so that a manager gets the entries of everybody.
#[tokio::test]
async fn the_entries_of_a_project_are_asked_for_between_two_dates() {
    for (from, to, path) in [
        (
            Some("2026-06-01"),
            Some("2026-06-30"),
            "/time_entries?project_id=17&from=2026-06-01&to=2026-06-30&page=1",
        ),
        (None, None, "/time_entries?project_id=17&page=1"),
    ] {
        let (url, head) = one_shot_stub(r#"{"time_entries":[],"total_pages":1}"#).unwrap();
        let client = HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", &url).unwrap();
        let entries = client.list_all_project_time_entries(17, from, to).await;
        assert!(entries.unwrap().is_empty());
        let head = head.recv().unwrap();
        assert_eq!(
            head.lines().next(),
            Some(format!("GET {path} HTTP/1.1").as_str())
        );
    }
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

/// Accepts one request and reads its head; returns the stream and the request line.
fn accept_head(listener: &TcpListener) -> std::io::Result<(TcpStream, String)> {
    let (stream, _) = listener.accept()?;
    let mut lines = BufReader::new(stream.try_clone()?).lines();
    let request = lines.next().transpose()?.unwrap_or_default();
    for line in lines {
        if line?.is_empty() {
            break;
        }
    }
    Ok((stream, request))
}

/// Answers one request with `head` and then `mebibytes` of spaces.
fn long_answer_stub(head: &'static str, mebibytes: usize) -> std::io::Result<String> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", listener.local_addr()?);
    let serve = move || -> std::io::Result<()> {
        let (mut stream, _) = accept_head(&listener)?;
        stream.write_all(head.as_bytes())?;
        let block = vec![b' '; 1024 * 1024];
        (0..mebibytes).try_for_each(|_| stream.write_all(&block))
    };
    // The client hangs up at its limit, so a write can fail.
    std::thread::spawn(move || drop(serve()));
    Ok(url)
}

#[tokio::test]
async fn an_answer_above_the_limit_is_not_read_to_its_end() {
    let url = long_answer_stub("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n", 33).unwrap();
    let client = HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", &url).unwrap();
    let err = client.get_current_user().await.unwrap_err();
    assert_eq!(
        err.to_string(),
        "Harvest sent more data than the app accepts"
    );
}

#[tokio::test]
async fn an_unreadable_answer_does_not_quote_the_body() {
    let (url, _head) = one_shot_stub(r#"{"id":"private text"}"#).unwrap();
    let client = HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", &url).unwrap();
    let err = client.get_current_user().await.unwrap_err();
    assert!(!format!("{err} {err:?}").contains("private"), "{err:?}");
    assert!(err.outcome_unknown());
}

#[tokio::test]
async fn a_refused_connection_proves_that_nothing_was_sent() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    drop(listener);
    let client = HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", &url).unwrap();
    let err = client.get_current_user().await.unwrap_err();
    assert!(!err.outcome_unknown(), "{err:?}");
}

/// Answers one request per item of `replies` (extra header lines, status and body); returns the
/// base URL and the request lines.
fn stub_with(
    replies: Vec<(&'static str, u16, String)>,
) -> std::io::Result<(String, mpsc::Receiver<String>)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let url = format!("http://{}", listener.local_addr()?);
    let (sender, receiver) = mpsc::channel();
    let serve = move || -> std::io::Result<()> {
        for (headers, status, body) in replies {
            let (mut stream, request) = accept_head(&listener)?;
            drop(sender.send(request));
            let reply = format!(
                "HTTP/1.1 {status} X\r\n{headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(reply.as_bytes())?;
        }
        Ok(())
    };
    std::thread::spawn(move || drop(serve()));
    Ok((url, receiver))
}

fn stub_client(url: &str) -> Result<HarvestClient, HarvestError> {
    HarvestClient::for_stub(&ApiToken::new("tok-1"), "4242", url)
}

fn entry_json(id: i64) -> String {
    format!(
        r#"{{"id":{id},"spent_date":"2026-12-16","hours":3.0,"hours_without_timer":null,"rounded_hours":null,"notes":null,"is_locked":false,"is_running":false,"is_billed":false,"timer_started_at":null,"project":{{"id":1,"name":"P","code":null}},"task":{{"id":1,"name":"T"}},"client":{{"id":1,"name":"C"}},"user":{{"id":42,"name":null}},"created_at":"x","updated_at":"x"}}"#
    )
}

#[tokio::test]
async fn a_rate_limited_request_is_sent_again_after_the_asked_wait() {
    let user = r#"{"id":7,"first_name":"Ada","last_name":"Lovelace","email":"ada@example.org"}"#;
    let (url, requests) = stub_with(vec![
        ("Retry-After: 1\r\n", 429, "{}".into()),
        ("", 200, user.into()),
    ])
    .unwrap();
    let started = std::time::Instant::now();
    let user = stub_client(&url).unwrap().get_current_user().await.unwrap();
    assert_eq!(user.id, 7);
    assert!(started.elapsed() >= std::time::Duration::from_secs(1));
    assert_eq!(requests.iter().count(), 2);
}

#[tokio::test]
async fn every_page_of_one_users_entries_is_read() {
    let page = |id| format!(r#"{{"time_entries":[{}],"total_pages":2}}"#, entry_json(id));
    let (url, requests) = stub_with(vec![("", 200, page(1)), ("", 200, page(2))]).unwrap();
    let entries = stub_client(&url)
        .unwrap()
        .list_all_time_entries(42, "2026-01-01", "2026-12-31")
        .await
        .unwrap();
    let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
    assert_eq!(ids, [1, 2]);
    let requests: Vec<String> = requests.iter().collect();
    let line = |page| {
        format!("GET /time_entries?user_id=42&from=2026-01-01&to=2026-12-31&page={page} HTTP/1.1")
    };
    assert_eq!(requests, [line(1), line(2)]);
}

#[tokio::test]
async fn each_change_goes_to_its_own_path() {
    let (url, requests) = stub_with(vec![
        ("", 201, entry_json(7)),
        ("", 200, entry_json(7)),
        ("", 200, entry_json(7)),
        ("", 200, entry_json(7)),
        ("", 200, "{}".into()),
    ])
    .unwrap();
    let client = stub_client(&url).unwrap();
    let new = CreateTimeEntry {
        project_id: 1,
        task_id: 1,
        spent_date: "2026-12-16".into(),
        hours: Some(3.0),
        notes: None,
    };
    client.create_time_entry(&new).await.unwrap();
    let change = UpdateTimeEntry {
        project_id: None,
        task_id: None,
        spent_date: None,
        hours: Some(2.0),
        notes: None,
    };
    client.update_time_entry(7, &change).await.unwrap();
    client.restart_timer(7).await.unwrap();
    client.stop_timer(7).await.unwrap();
    client.delete_time_entry(7).await.unwrap();
    let requests: Vec<String> = requests.iter().collect();
    assert_eq!(
        requests,
        [
            "POST /time_entries HTTP/1.1",
            "PATCH /time_entries/7 HTTP/1.1",
            "PATCH /time_entries/7/restart HTTP/1.1",
            "PATCH /time_entries/7/stop HTTP/1.1",
            "DELETE /time_entries/7 HTTP/1.1",
        ]
    );
}
