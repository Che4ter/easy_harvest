#![cfg(test)]
//! A download is redirected to another host, as GitHub does.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc;

use easy_harvest_update::installer::download_bytes;

/// Answers each request with the next of `replies` and tells its head.
fn stub(replies: Vec<String>) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let (tell, heads) = mpsc::channel();
    // Detached: it ends with its last request, or with the test process.
    std::thread::spawn(move || {
        for reply in replies {
            let mut reader = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") && reader.read_line(&mut head).unwrap() > 0 {}
            tell.send(head.to_lowercase()).unwrap();
            reader.get_mut().write_all(reply.as_bytes()).unwrap();
        }
    });
    (address, heads)
}

#[tokio::test]
async fn the_host_a_download_is_redirected_to_is_not_told_where_it_came_from() {
    let end = "Connection: close\r\n\r\n";
    let file = format!("HTTP/1.1 200 OK\r\nContent-Length: 4\r\n{end}cake");
    let (files, asked) = stub(vec![file]);
    let to = format!("Location: http://{files}/signed?key=portal");
    let moved = format!("HTTP/1.1 302 Found\r\n{to}\r\nContent-Length: 0\r\n{end}");
    let (releases, _first) = stub(vec![moved]);

    let url = format!("http://{releases}/download/v1.13.0/easy_harvest");
    let bytes = download_bytes(&url, Some(4), "1.12.0").await.unwrap();
    assert_eq!(bytes, b"cake");
    let head = asked.recv().unwrap();
    assert!(head.starts_with("get /signed?key=portal "), "{head}");
    assert!(!head.contains("referer:"), "{head}");
}
