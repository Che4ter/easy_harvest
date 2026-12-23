//! The self-update (ADR-0006): the release check and the installer.
//!
//! The crate reads no `env!`: the app passes its own version and repository URL, so every
//! request names the app's version and not this crate's.

use std::hash::BuildHasher as _;

pub mod installation;
pub mod installer;
pub mod release;
mod swap;

/// A random number from the standard library's hash keys, so no crate is needed for it. Not for
/// secrets.
pub fn random_number() -> u64 {
    std::hash::RandomState::new().hash_one(())
}

/// The `User-Agent` of every request: the app's name and the version the app passed.
fn user_agent(app_version: &str) -> String {
    format!("easy-harvest/{app_version}")
}

/// The builder of the HTTP client for a request to `url`, limited to `timeout`.
fn client_builder(timeout: std::time::Duration, url: &str) -> reqwest::ClientBuilder {
    let builder = easy_harvest_http::client_builder(timeout);
    if plain_http_allowed(url) {
        builder.https_only(false)
    } else {
        builder
    }
}

/// The HTTP client for a request to `url`, limited to `timeout`.
fn http_client(
    timeout: std::time::Duration,
    url: &str,
) -> reqwest::Result<easy_harvest_http::HttpClient> {
    let url = url.to_owned();
    easy_harvest_http::HttpClient::new(move || client_builder(timeout, &url))
}

/// A release build accepts HTTPS only.
#[cfg(not(any(test, feature = "test-utils")))]
const fn plain_http_allowed(_url: &str) -> bool {
    false
}

/// Tests (and, with feature `test-utils`, the tests of dependent crates) may also reach a
/// plain-HTTP stub server on `127.0.0.1`; any other `http://` URL is still refused.
#[cfg(any(test, feature = "test-utils"))]
fn plain_http_allowed(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        url.scheme() == "http"
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str() == Some("127.0.0.1")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RSSEC-09: an unreachable host fails after the connect limit, not the request limit.
    #[test]
    fn client_builder_sets_both_timeouts() {
        let timeout = std::time::Duration::from_secs(42);
        let config = format!("{:?}", client_builder(timeout, "https://example.com/bin"));
        assert!(config.contains("connect_timeout: 10s"), "{config}");
        assert!(config.contains("timeout: 42s"), "{config}");
    }

    /// RSSEC-10: the test-only exception covers a loopback stub and nothing else.
    #[test]
    fn plain_http_is_allowed_only_to_a_loopback_stub() {
        assert!(plain_http_allowed("http://127.0.0.1:8080/bin"));
        assert!(!plain_http_allowed("http://localhost:8080/bin"));
        assert!(!plain_http_allowed("http://127.0.0.1.example.com/bin"));
        assert!(!plain_http_allowed("http://example.com/bin"));
        assert!(!plain_http_allowed("http://127.0.0.1:1@evil.example/bin"));
    }
}
