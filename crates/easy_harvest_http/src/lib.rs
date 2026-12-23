//! What the requests to Harvest and to GitHub have in common (ADR-0006, Amendment 1): the limits
//! of a client and what the user is told when no answer comes.

use std::error::Error;
use std::time::Duration;

/// The limit for opening the connection (TCP and TLS); an unreachable host fails after this
/// instead of after the whole-request limit.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// The builder of every HTTP client of the app: `timeout` for the whole request, the connect
/// limit, HTTPS only.
pub fn client_builder(timeout: Duration) -> reqwest::ClientBuilder {
    reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(CONNECT_TIMEOUT)
        .https_only(true)
}

/// `e` without the query of its address, which can name a user or hold a signature.
#[must_use]
pub fn without_query(mut e: reqwest::Error) -> reqwest::Error {
    if let Some(url) = e.url_mut() {
        url.set_query(None);
    }
    e
}

/// What the user is told when `service` gave no whole answer.
#[must_use]
pub fn no_answer_text(service: &str, e: &reqwest::Error) -> String {
    if certificate_is_not_trusted(e) {
        format!(
            "The secure connection to {service} failed: this computer does not trust the \
             certificate. Ask your IT."
        )
    // A connection that is not opened in time is this and a timeout.
    } else if e.is_connect() {
        format!("{service} cannot be reached. Check your internet connection, VPN or proxy.")
    } else if e.is_timeout() {
        format!("{service} did not answer in time.")
    } else if e.is_builder() {
        format!("The request to {service} could not be prepared.")
    } else {
        format!("The connection to {service} broke off.")
    }
}

/// Whether `e` comes from a certificate that this computer rejects: the server's, or the one of a
/// proxy that opens encrypted connections. Other failures of TLS do not count, for example a
/// server that speaks none.
fn certificate_is_not_trusted(e: &(dyn Error + 'static)) -> bool {
    let mut next = Some(e);
    while let Some(e) = next {
        if let Some(e) = e.downcast_ref::<rustls::Error>() {
            return matches!(e, rustls::Error::InvalidCertificate(_));
        }
        // `source()` of an I/O error skips the error it was made from.
        let inner = e
            .downcast_ref::<std::io::Error>()
            .and_then(std::io::Error::get_ref);
        next = match inner {
            Some(inner) => Some(inner),
            None => e.source(),
        };
    }
    false
}

/// Whether the server cannot have received the request that failed with `e`.
#[must_use]
pub fn nothing_was_sent(e: &reqwest::Error) -> bool {
    e.is_connect() || e.is_builder()
}
