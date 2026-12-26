//! Which Harvest accounts a token belongs to: Harvest's service for logins knows it, so nobody has
//! to look up an account ID.

use easy_harvest_core::secret::ApiToken;
use easy_harvest_http::HttpClient;

use crate::client::{HarvestError, check_response, client_builder, headers, read_json};

/// Where the accounts of a token are asked for.
const BASE_URL: &str = "https://id.getharvest.com/api/v2";

/// The names of the products, as Harvest documents them. The accounts of another product have IDs
/// of their own that do not work for Harvest.
const HARVEST: &str = "harvest";
const FORECAST: &str = "forecast";

/// The most bytes of the answer, which holds a line or two for each account.
const MAX_ANSWER_BYTES: u64 = 1024 * 1024;
/// How many accounts are shown, and how many characters of a name. Not measured: far more than a
/// person has, so that a wrong answer cannot fill the page.
const MAX_ACCOUNTS: usize = 100;
const MAX_NAME_CHARS: usize = 80;

/// The part of `name` that is shown, on one line and in reading order.
fn plain_name(name: &str) -> String {
    // The characters that change the direction of the text after them.
    let is_direction = |c: char| matches!(u32::from(c), 0x61c | 0x200e | 0x200f | 0x202a..=0x202e | 0x2066..=0x2069);
    let is_shown = |c: &char| !c.is_control() && !is_direction(*c);
    let name: String = name.chars().filter(is_shown).take(MAX_NAME_CHARS).collect();
    name.trim().to_owned()
}

/// A Harvest account the token belongs to.
#[derive(Clone, PartialEq, Eq)]
pub struct HarvestAccount {
    pub id: i64,
    /// The name of the company.
    pub name: String,
}

/// Prints no fields: they come from the answer of Harvest, which is not for the log.
impl std::fmt::Debug for HarvestAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarvestAccount").finish_non_exhaustive()
    }
}

/// What the accounts of a token are for.
#[derive(Clone, Default)]
pub struct TokenAccounts {
    pub harvest: Vec<HarvestAccount>,
    pub has_forecast: bool,
    /// The product of each other account, as the answer names it.
    pub unknown_products: Vec<String>,
}

/// Prints no fields, as [`HarvestAccount`].
impl std::fmt::Debug for TokenAccounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenAccounts").finish_non_exhaustive()
    }
}

/// The part of the answer that is used. It also holds the name and the e-mail address of the
/// user; they are not read.
#[derive(serde::Deserialize)]
struct Answer {
    accounts: Vec<Account>,
}

#[derive(serde::Deserialize)]
struct Account {
    id: i64,
    name: String,
    product: String,
}

/// Asks for the accounts of one token.
#[derive(Clone)]
pub struct AccountsClient {
    http: HttpClient,
    base_url: String,
}

/// Prints no fields: the HTTP client's default headers carry the API token.
impl std::fmt::Debug for AccountsClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccountsClient").finish_non_exhaustive()
    }
}

impl AccountsClient {
    /// A client for `token`. Like [`crate::client::HarvestClient`] it speaks HTTPS only and
    /// follows no redirect, so the token reaches no other host.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::InvalidHeader`] if `token` is not a valid HTTP header value.
    /// - [`HarvestError::Http`] if the HTTP client cannot be built.
    pub fn new(token: &ApiToken) -> Result<Self, HarvestError> {
        Self::with_builder(token, BASE_URL, client_builder)
    }

    /// A client for a plain-HTTP stub server at `base_url`, for tests only.
    ///
    /// # Errors
    ///
    /// As [`AccountsClient::new`].
    #[cfg(any(test, feature = "test-util"))]
    pub fn for_stub(token: &ApiToken, base_url: &str) -> Result<Self, HarvestError> {
        Self::with_builder(token, base_url, crate::client::stub_builder)
    }

    fn with_builder(
        token: &ApiToken,
        base_url: &str,
        builder: impl Fn() -> reqwest::ClientBuilder + Send + Sync + 'static,
    ) -> Result<Self, HarvestError> {
        let headers = headers(token)?;
        Ok(Self {
            http: HttpClient::new(move || builder().default_headers(headers.clone()))?,
            base_url: base_url.to_owned(),
        })
    }

    /// The accounts of the token. A 429 is an error at once: the user can type the
    /// account ID instead of waiting.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if the answer is 401
    /// - [`HarvestError::RateLimited`] if the answer is 429
    /// - [`HarvestError::Api`] for any other non-success status, a redirect among them
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    pub async fn accounts(&self) -> Result<TokenAccounts, HarvestError> {
        let url = format!("{}/accounts", self.base_url);
        let response = self.http.send(|http| http.get(&url)).await?;
        let answer: Answer = read_json(check_response(response)?, MAX_ANSWER_BYTES).await?;
        let mut found = TokenAccounts::default();
        for Account { id, name, product } in answer.accounts {
            match product.as_str() {
                HARVEST if found.harvest.len() < MAX_ACCOUNTS => {
                    let name = plain_name(&name);
                    found.harvest.push(HarvestAccount { id, name });
                }
                HARVEST => {}
                FORECAST => found.has_forecast = true,
                _ => found.unknown_products.push(product),
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;

    use super::*;
    use crate::client::stub_builder;

    /// EHSEC-10: refused before connecting, even to a server that would answer.
    #[tokio::test]
    async fn plain_http_is_refused() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let client = AccountsClient::with_builder(&ApiToken::new("tok-1"), &url, client_builder);
        match client.unwrap().accounts().await {
            Err(HarvestError::Http(e)) => assert!(e.is_builder(), "{e:?}"),
            other => panic!("expected the scheme to be refused, got {other:?}"),
        }
        assert!(listener.accept().is_err(), "the server was contacted");
    }

    /// The request lines of a proxy that answers each with a redirect to another host.
    fn redirecting_proxy() -> (String, mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (sender, requests) = mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut head = reader.by_ref().lines().map(Result::unwrap);
                sender.send(head.next().unwrap()).unwrap();
                head.find(String::is_empty).unwrap();
                let reply = b"HTTP/1.1 302 Found\r\nLocation: http://elsewhere.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
                reader.get_mut().write_all(reply).unwrap();
            }
        });
        (address, requests)
    }

    /// The first try goes to a proxy that is gone; the second one reads the settings again and
    /// goes through the new proxy.
    #[tokio::test]
    async fn a_redirect_is_a_failure_after_a_second_try_and_through_a_proxy_too() {
        let (address, requests) = redirecting_proxy();
        let builds = AtomicUsize::new(0);
        let builder = move || {
            let first = builds.fetch_add(1, Ordering::SeqCst) == 0;
            let proxy = if first { "127.0.0.1:9" } else { &address };
            stub_builder().proxy(reqwest::Proxy::all(format!("http://{proxy}")).unwrap())
        };
        let token = ApiToken::new("tok-1");
        let client = AccountsClient::with_builder(&token, "http://harvest.invalid", builder);

        let e = client.unwrap().accounts().await.unwrap_err();

        assert!(matches!(e, HarvestError::Api { status: 302 }), "{e:?}");
        let requests: Vec<String> = requests.try_iter().collect();
        assert_eq!(requests, ["GET http://harvest.invalid/accounts HTTP/1.1"]);
    }
}
