//! The Harvest client names the app and its version in every request (RSDESIGN-13).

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

/// The client's version comes from the workspace, so it equals the app's.
#[tokio::test]
async fn user_agent_carries_app_version() {
    let (url, head) = one_shot_stub(r#"{"full_name":"Acme"}"#).unwrap();
    let client = HarvestClient::new(&ApiToken::new("tok"), "1")
        .unwrap()
        .with_base_url(&url);
    drop(client.get_company().await);
    let head = head.recv().unwrap().to_lowercase();
    let want = format!("user-agent: easyharvest/{}", env!("CARGO_PKG_VERSION"));
    assert!(head.lines().any(|l| l == want), "{head}");
}
