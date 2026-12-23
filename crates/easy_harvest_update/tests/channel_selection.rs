#![cfg(test)]
//! Which release each channel offers, against a local stand-in for the GitHub API.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;

use easy_harvest_update::installer::UpdateError;
use easy_harvest_update::release::{Channel, newer_release};

/// Reads one request head and answers `200` with `body`.
fn serve_once(listener: &TcpListener, body: &str) -> std::io::Result<()> {
    let (stream, _) = listener.accept()?;
    let mut reader = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
    }
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    reader.get_mut().write_all(reply.as_bytes())
}

/// A local stand-in for the API that answers one request; returns its URL.
fn one_shot_stub(body: String) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/releases", listener.local_addr().unwrap());
    // Detached: it ends with its one request, or with the test process.
    std::thread::spawn(move || drop(serve_once(&listener, &body)));
    url
}

/// A release object with this platform's binary asset.
fn release(tag: &str, draft: bool, prerelease: bool) -> String {
    format!(
        r#"{{"tag_name":"{tag}","draft":{draft},"prerelease":{prerelease},"assets":[
{{"name":"easy_harvest-linux-x86_64","browser_download_url":"https://example.com/l","digest":"sha256:aaaa","size":1}},
{{"name":"easy_harvest-windows-x86_64.exe","browser_download_url":"https://example.com/w","digest":"sha256:bbbb","size":1}}]}}"#
    )
}

fn list(releases: &[String]) -> String {
    format!("[{}]", releases.join(","))
}

async fn tag_offered(body: String, running: &str, channel: Channel) -> Option<String> {
    let url = one_shot_stub(body);
    newer_release(&url, running, channel)
        .await
        .unwrap()
        .map(|(tag, _)| tag)
}

#[tokio::test]
async fn stable_channel_never_offers_a_beta_even_when_it_is_the_newest_release() {
    for prerelease in [true, false] {
        let body = release("v1.13.0-beta.2", false, prerelease);
        assert_eq!(tag_offered(body, "1.12.0", Channel::Stable).await, None);
    }
}

#[tokio::test]
async fn test_channel_offers_the_highest_release_stable_or_beta() {
    let body = list(&[
        release("v1.13.0-beta.1", false, true),
        release("v1.13.0-beta.2", false, true),
        release("v1.12.0", false, false),
    ]);
    let url = one_shot_stub(body);
    let offered = newer_release(&url, "1.12.0", Channel::Test).await;
    let (tag, assets) = offered.unwrap().expect("a newer beta exists");
    assert_eq!(tag, "v1.13.0-beta.2");
    assert!(assets.is_some());
}

#[tokio::test]
async fn test_channel_skips_drafts_and_unparseable_tags() {
    let body = list(&[
        release("v1.14.0", true, false),
        release("v1.13.0-bta.1", false, true),
        release("v1.12.1", false, false),
    ]);
    assert_eq!(
        tag_offered(body, "1.12.0", Channel::Test).await.as_deref(),
        Some("v1.12.1")
    );
}

#[tokio::test]
async fn test_channel_offers_nothing_unless_strictly_greater() {
    let body = list(&[
        release("v1.13.0-beta.2", false, true),
        release("v1.13.0-beta.1", false, true),
    ]);
    assert_eq!(
        tag_offered(body, "1.13.0-beta.2", Channel::Test).await,
        None
    );
}

#[tokio::test]
async fn a_running_beta_is_offered_its_stable_release() {
    let test_body = list(&[
        release("v1.13.0", false, false),
        release("v1.13.0-beta.1", false, true),
    ]);
    assert_eq!(
        tag_offered(test_body, "1.13.0-beta.1", Channel::Test)
            .await
            .as_deref(),
        Some("v1.13.0")
    );
    let stable_body = release("v1.13.0", false, false);
    assert_eq!(
        tag_offered(stable_body, "1.13.0-beta.1", Channel::Stable)
            .await
            .as_deref(),
        Some("v1.13.0")
    );
}

/// "No newer version" would hide that nothing is known.
#[tokio::test]
async fn an_answer_that_is_not_what_the_channel_reads_is_a_failure() {
    let limited = r#"{"message":"API rate limit exceeded"}"#.to_owned();
    let a_list = list(&[release("v1.13.0", false, false)]);
    for (channel, body) in [
        (Channel::Test, limited.clone()),
        (Channel::Stable, limited),
        (Channel::Stable, a_list),
    ] {
        let url = one_shot_stub(body.clone());
        let result = newer_release(&url, "1.12.0", channel).await;
        let is_unexpected = matches!(result, Err(UpdateError::Unexpected));
        assert!(is_unexpected, "{channel:?} {body}: {result:?}");
    }
    let url = one_shot_stub("<html>Sign in to the network</html>".to_owned());
    let result = newer_release(&url, "1.12.0", Channel::Stable).await;
    assert!(matches!(result, Err(UpdateError::NoJson(_))), "{result:?}");
}

#[tokio::test]
async fn a_version_that_is_no_release_cannot_be_compared() {
    let url = one_shot_stub(release("v1.13.0", false, false));
    let result = newer_release(&url, "1.12.0-dev", Channel::Stable).await;
    assert!(matches!(result, Err(UpdateError::Build(_))), "{result:?}");
}

/// A proxy that opens the connection, or a broken server, can send without end.
#[tokio::test]
async fn a_check_stops_reading_an_answer_that_is_too_long() {
    for channel in [Channel::Stable, Channel::Test] {
        let url = one_shot_stub(" ".repeat(9 * 1024 * 1024));
        let error = newer_release(&url, "1.12.0", channel).await.unwrap_err();
        assert!(matches!(error, UpdateError::AnswerTooLarge), "{error:?}");
    }
}

/// Thirty releases, each with the longest notes GitHub takes.
#[tokio::test]
async fn the_longest_list_of_releases_is_read() {
    let notes = "x".repeat(125_000);
    let long =
        release("v1.13.0-beta.1", false, true).replacen('{', &format!(r#"{{"body":"{notes}","#), 1);
    let body = list(&vec![long; 30]);
    let offered = tag_offered(body, "1.12.0", Channel::Test).await;
    assert_eq!(offered.as_deref(), Some("v1.13.0-beta.1"));
}
