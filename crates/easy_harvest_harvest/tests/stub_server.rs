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
    let client = HarvestClient::new(&ApiToken::new("tok-1"), "4242")
        .unwrap()
        .with_base_url(&url);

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
