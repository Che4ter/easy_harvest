#![cfg(test)]
//! The proxy settings change while the app runs. A connection that fails is tried once more with
//! a new client, which reads them again; a request that was sent is never repeated.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use easy_harvest_http::{HttpClient, Limit, client_builder, nothing_was_sent};

/// Nobody listens there.
const DEAD: &str = "127.0.0.1:9";

/// A local server and how many connections it got.
struct Server {
    address: String,
    connections: Arc<AtomicUsize>,
}

impl Server {
    fn start(serve: impl Fn(TcpStream) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let connections = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&connections);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                count.fetch_add(1, Ordering::SeqCst);
                serve(stream);
            }
        });
        Self {
            address,
            connections,
        }
    }

    /// Answers every request with 200, as Harvest or as a proxy that passes the request on.
    fn answering() -> Self {
        Self::start(|stream| {
            let mut stream = read_request(stream);
            drop(
                stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                ),
            );
        })
    }

    fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }
}

/// Reads one request with its body.
fn read_request(stream: TcpStream) -> TcpStream {
    let mut reader = BufReader::new(stream);
    let (mut line, mut length) = (String::new(), 0);
    while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        line.clear();
    }
    reader.read_exact(&mut vec![0; length]).unwrap();
    reader.into_inner()
}

/// The proxy settings of a computer, which a test changes while the client lives.
#[derive(Clone, Default)]
struct ProxySetting(Arc<Mutex<Option<String>>>);

impl ProxySetting {
    fn set(&self, proxy: Option<&str>) {
        *self.0.lock().unwrap() = proxy.map(str::to_owned);
    }

    fn client(&self) -> HttpClient {
        let setting = self.clone();
        HttpClient::new(move || {
            let builder = client_builder(Limit::Whole(Duration::from_secs(20)))
                .https_only(false)
                .no_proxy();
            match setting.0.lock().unwrap().as_deref() {
                Some(proxy) => {
                    builder.proxy(reqwest::Proxy::all(format!("http://{proxy}")).unwrap())
                }
                None => builder,
            }
        })
        .unwrap()
    }
}

/// Books an entry at `address`.
async fn post(client: &HttpClient, address: &str) -> reqwest::Result<reqwest::Response> {
    let url = format!("http://{address}/time_entries");
    client.send(|http| http.post(&url).body("{}")).await
}

/// The app starts before the VPN client sets the proxy.
#[tokio::test]
async fn a_proxy_that_is_set_later_is_used() {
    let setting = ProxySetting::default();
    let client = setting.client();
    let proxy = Server::answering();
    setting.set(Some(&proxy.address));

    assert_eq!(post(&client, DEAD).await.unwrap().status(), 200);
    assert_eq!(proxy.connections(), 1);

    // The new client stays: the next request needs no second try.
    setting.set(None);
    assert_eq!(post(&client, DEAD).await.unwrap().status(), 200);
    assert_eq!(proxy.connections(), 2);
}

/// The laptop goes home, where the proxy is switched off.
#[tokio::test]
async fn a_proxy_that_is_gone_is_left() {
    let setting = ProxySetting::default();
    setting.set(Some(DEAD));
    let client = setting.client();
    let harvest = Server::answering();
    setting.set(None);

    assert_eq!(post(&client, &harvest.address).await.unwrap().status(), 200);
    assert_eq!(harvest.connections(), 1, "the booking was sent twice");
}

#[tokio::test]
async fn a_failed_connection_is_tried_exactly_once_more() {
    let proxy = Server::start(|stream| {
        let mut stream = read_request(stream);
        drop(stream.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"));
    });
    let setting = ProxySetting::default();
    setting.set(Some(&proxy.address));
    let client = setting.client();

    let url = format!("https://{DEAD}/time_entries");
    let e = client
        .send(|http| http.post(&url).body("{}"))
        .await
        .unwrap_err();
    assert!(e.is_connect(), "{e:?}");
    assert!(nothing_was_sent(&e), "{e:?}");
    assert_eq!(proxy.connections(), 2);
}

/// Harvest may have saved the entry: a second request could book it twice.
#[tokio::test]
async fn a_request_that_was_sent_is_not_repeated() {
    let silent = Server::start(|stream| drop(read_request(stream)));
    let client = ProxySetting::default().client();

    let e = post(&client, &silent.address).await.unwrap_err();
    assert!(!nothing_was_sent(&e), "{e:?}");
    assert_eq!(silent.connections(), 1);
}

/// An answer that says no is an answer.
#[tokio::test]
async fn an_error_status_is_not_repeated() {
    let failing = Server::start(|stream| {
        let mut stream = read_request(stream);
        drop(stream.write_all(
            b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        ));
    });
    let client = ProxySetting::default().client();

    assert_eq!(post(&client, &failing.address).await.unwrap().status(), 502);
    assert_eq!(failing.connections(), 1);
}
