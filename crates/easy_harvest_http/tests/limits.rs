#![cfg(test)]
//! The two limits of a request, against a local server that sends slowly.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::time::Duration;

use easy_harvest_http::{Limit, client_builder, read_up_to};

/// Between two of the bytes.
const PAUSE: Duration = Duration::from_millis(100);

/// Sends a body of `bytes` bytes, one after each pause, and then says nothing more; `declared` is
/// the length it promises.
fn slow_server(bytes: usize, declared: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
            line.clear();
        }
        let out = reader.get_mut();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {declared}\r\n\r\n");
        out.write_all(head.as_bytes()).unwrap();
        for _ in 0..bytes {
            wait(PAUSE);
            out.write_all(b"x").unwrap();
        }
        // The connection stays open until the client gives up.
        drop(reader.read_line(&mut line));
    });
    url
}

/// The server has to wait for real: the client's clock is the one of the network.
#[expect(
    clippy::disallowed_methods,
    reason = "the server of this test sends slowly on purpose, on a thread of its own"
)]
fn wait(time: Duration) {
    std::thread::sleep(time);
}

async fn read(url: &str, limit: Limit) -> reqwest::Result<Option<Vec<u8>>> {
    let builder = client_builder(limit).https_only(false).no_proxy();
    let response = builder.build().unwrap().get(url).send().await?;
    read_up_to(response, 1024).await
}

#[tokio::test]
async fn a_slow_download_goes_on_as_long_as_bytes_arrive() {
    let limit = PAUSE * 5;
    let whole = read(&slow_server(8, 8), Limit::Whole(limit)).await;
    assert!(whole.unwrap_err().is_timeout(), "8 pauses are longer");
    let silence = read(&slow_server(8, 8), Limit::Silence(limit)).await;
    assert_eq!(silence.unwrap().unwrap(), b"xxxxxxxx");
}

#[tokio::test]
async fn a_download_that_stops_ends_after_the_silence() {
    let stopped = read(&slow_server(2, 8), Limit::Silence(PAUSE * 5)).await;
    assert!(stopped.unwrap_err().is_timeout());
}
