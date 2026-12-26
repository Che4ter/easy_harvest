//! The self-update (ADR-0006): the release check and the installer.
//!
//! The crate reads no `env!`: the app passes its own version and repository URL, so every
//! request names the app's version and not this crate's.

use easy_harvest_http::Limit;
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

/// The most redirects a request follows. GitHub sends a download to another host, and one more time
/// if the repository was renamed; the rest is room. Not measured.
const MAX_REDIRECTS: usize = 5;

/// The builder of the HTTP client for a request to `url` with its `limit`.
fn client_builder(limit: Limit, url: &str) -> reqwest::ClientBuilder {
    let redirects = reqwest::redirect::Policy::limited(MAX_REDIRECTS);
    let builder = easy_harvest_http::client_builder(limit).redirect(redirects);
    if is_stub(url) {
        // The proxy of the computer that runs the tests does not count.
        builder.no_proxy().https_only(!url.starts_with("http://"))
    } else {
        builder
    }
}

/// The HTTP client for a request to `url` with its `limit`.
fn http_client(limit: Limit, url: &str) -> reqwest::Result<easy_harvest_http::HttpClient> {
    let url = url.to_owned();
    easy_harvest_http::HttpClient::new(move || client_builder(limit, &url))
}

/// A release build knows no stub server: it accepts HTTPS only.
#[cfg(not(any(test, feature = "test-util")))]
const fn is_stub(_url: &str) -> bool {
    false
}

/// Whether `url` is a stub server on `127.0.0.1`, which tests (and, with feature `test-util`, the
/// tests of dependent crates) may also reach over plain HTTP; any other `http://` URL is refused.
#[cfg(any(test, feature = "test-util"))]
fn is_stub(url: &str) -> bool {
    reqwest::Url::parse(url).is_ok_and(|url| {
        url.username().is_empty() && url.password().is_none() && url.host_str() == Some("127.0.0.1")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// EHSEC-09: an unreachable host fails after the connect limit, not the request limit.
    #[test]
    fn client_builder_sets_both_timeouts() {
        let limit = Limit::Whole(std::time::Duration::from_secs(42));
        let config = format!("{:?}", client_builder(limit, "https://example.com/bin"));
        assert!(config.contains("connect_timeout: 10s"), "{config}");
        assert!(config.contains(" timeout: 42s"), "{config}");
    }

    /// EHSEC-10: the test-only exception covers a loopback stub and nothing else.
    #[test]
    fn plain_http_is_allowed_only_to_a_loopback_stub() {
        assert!(is_stub("http://127.0.0.1:8080/bin"));
        assert!(!is_stub("http://localhost:8080/bin"));
        assert!(!is_stub("http://127.0.0.1.example.com/bin"));
        assert!(!is_stub("http://example.com/bin"));
        assert!(!is_stub("http://127.0.0.1:1@evil.example/bin"));
    }
}
