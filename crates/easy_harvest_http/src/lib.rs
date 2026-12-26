//! What the requests to Harvest and to GitHub have in common (ADR-0006, Amendment 1): the limits
//! of a client and what the user is told when no answer comes.

use std::error::Error;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// The limit for opening the connection (TCP and TLS); an unreachable host fails after this
/// instead of after the whole-request limit.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// How long a request may take.
#[derive(Debug, Clone, Copy)]
pub enum Limit {
    /// From the start until the last byte of the answer.
    Whole(Duration),
    /// From the start until the answer begins, with every redirect, and then between two reads. For a
    /// long download, which on a slow line is not wrong as long as it goes on; the reader limits its
    /// size.
    Silence(Duration),
}

/// The builder of every HTTP client of the app: the `limit` of a request, the one for connecting,
/// HTTPS only, no `Referer`.
///
/// A host that a request is redirected to need not know the address before. The caller says which
/// redirects are followed.
pub fn client_builder(limit: Limit) -> reqwest::ClientBuilder {
    let builder = reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .https_only(true)
        .referer(false);
    match limit {
        Limit::Whole(limit) => builder.timeout(limit),
        Limit::Silence(limit) => builder.read_timeout(limit),
    }
}

/// Makes the builder of a client, with the settings of the computer at that moment.
type Build = dyn Fn() -> reqwest::ClientBuilder + Send + Sync;

/// An HTTP client that follows the proxy settings of the computer.
///
/// `reqwest` reads them once, when a client is built, but they change while the app runs: a VPN
/// sets a proxy, or a laptop leaves the office.
#[derive(Clone)]
pub struct HttpClient {
    build: Arc<Build>,
    current: Arc<Mutex<reqwest::Client>>,
}

/// Prints no fields: the default headers can carry a token.
impl std::fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpClient").finish_non_exhaustive()
    }
}

impl HttpClient {
    /// A client from `build`, which is called again when a connection fails.
    ///
    /// # Errors
    ///
    /// The error of `reqwest` if the client cannot be built.
    pub fn new(
        build: impl Fn() -> reqwest::ClientBuilder + Send + Sync + 'static,
    ) -> reqwest::Result<Self> {
        let current = Arc::new(Mutex::new(build().build()?));
        Ok(Self {
            build: Arc::new(build),
            current,
        })
    }

    /// Sends what `request` makes. If no connection comes about, a new client takes the place of
    /// the present one and the request is tried once more. Nothing was sent then, so this is
    /// safe for a request that changes data too; after any other failure nothing is repeated.
    /// A client that follows redirects can send the first hop again, so it is for reads only.
    ///
    /// # Errors
    ///
    /// The error of the last try.
    pub async fn send(
        &self,
        request: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> reqwest::Result<reqwest::Response> {
        let present = self.current().clone();
        let failure = match request(&present).send().await {
            Err(e) if e.is_connect() => e,
            answered => return answered,
        };
        let Ok(renewed) = (self.build)().build() else {
            return Err(failure);
        };
        *self.current() = renewed.clone();
        request(&renewed).send().await
    }

    fn current(&self) -> MutexGuard<'_, reqwest::Client> {
        // The lock only guards a swap, so a panic elsewhere leaves a whole client behind.
        self.current.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The body of `response`, or `None` when it is longer than `limit` bytes. It is read in chunks and
/// never held past the limit, whatever length the server declares.
///
/// # Errors
///
/// The error of `reqwest` if the body does not arrive.
pub async fn read_up_to(
    mut response: reqwest::Response,
    limit: u64,
) -> reqwest::Result<Option<Vec<u8>>> {
    // A declared length past the limit is refused before any byte is read.
    if response
        .content_length()
        .is_some_and(|length| length > limit)
    {
        return Ok(None);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        let length = u64::try_from(body.len().saturating_add(chunk.len())).unwrap_or(u64::MAX);
        if length > limit {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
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
