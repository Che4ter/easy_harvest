use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, USER_AGENT};

use easy_harvest_core::models::{
    Company, CreateTimeEntry, ProjectAssignment, ProjectAssignmentsResponse, ProjectBudgetReport,
    ProjectBudgetReportResponse, TaskAssignmentBudget, TaskAssignmentsResponse,
    TimeEntriesResponse, TimeEntry, UpdateTimeEntry, User, UsersResponse,
};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_http::{HttpClient, Limit};

/// Why a call failed.
///
/// `Display` is what the user is shown, so it names no address and no user. A cause is
/// left out of it too: the log gets it through `source()`.
#[derive(Debug, thiserror::Error)]
pub enum HarvestError {
    /// The request got no whole answer. The address in the error has no query.
    #[error("{}", easy_harvest_http::no_answer_text("Harvest", .0))]
    Http(#[source] reqwest::Error),
    #[error("Authentication failed. Please check your API token and Account ID.")]
    Unauthorized,
    /// The response body is not kept: it could carry user data and must never
    /// reach a banner, a `Debug` print or the log.
    #[error("{}", status_text(*.status))]
    Api { status: u16 },
    #[error("Rate limited — retry after {retry_after_secs}s")]
    RateLimited { retry_after_secs: u64 },
    /// The token or account ID holds a character a header value cannot carry.
    #[error("Invalid header value (non-ASCII character in token or account ID)")]
    InvalidHeader(#[from] reqwest::header::InvalidHeaderValue),
    /// The answer is not the expected JSON. Only the position is kept: the parser's text can
    /// quote values from the body.
    #[error("Harvest sent an answer the app cannot read (line {line}, column {column})")]
    Unreadable { line: usize, column: usize },
    #[error("Harvest sent more data than the app accepts")]
    TooLarge,
}

impl From<reqwest::Error> for HarvestError {
    /// Removes the query of the address: it names the user and the dates asked for.
    fn from(e: reqwest::Error) -> Self {
        Self::Http(easy_harvest_http::without_query(e))
    }
}

fn status_text(status: u16) -> String {
    match status {
        403 => "Your Harvest account has no permission for this.".to_owned(),
        500..=599 => format!("Harvest reports a problem on its side: error {status}."),
        _ => format!("API error ({status})"),
    }
}

impl HarvestError {
    /// Whether a request that changes data may have been carried out although it failed: the
    /// connection broke after it was opened, a server or gateway failed, or the answer could not
    /// be read. `false` when Harvest refused the request or never received it.
    #[must_use]
    pub fn outcome_unknown(&self) -> bool {
        match self {
            Self::Http(e) => !easy_harvest_http::nothing_was_sent(e),
            Self::Api { status } => *status >= 500,
            Self::Unreadable { .. } | Self::TooLarge => true,
            Self::Unauthorized | Self::RateLimited { .. } | Self::InvalidHeader(_) => false,
        }
    }
}

#[derive(Clone)]
pub struct HarvestClient {
    http: HttpClient,
    base_url: String,
    account_id: String,
}

/// Prints no fields: the HTTP client's default headers carry the API token.
impl std::fmt::Debug for HarvestClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HarvestClient").finish_non_exhaustive()
    }
}

/// The whole-request limit of every Harvest call.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// The builder of every Harvest HTTP client. It follows no redirects: the API sends none, and
/// following one would hand the body and account ID to another host.
pub(crate) fn client_builder() -> reqwest::ClientBuilder {
    easy_harvest_http::client_builder(Limit::Whole(REQUEST_TIMEOUT))
        .redirect(reqwest::redirect::Policy::none())
}

/// The builder for a stub server on this computer: plain HTTP, whatever proxy the computer has.
#[cfg(any(test, feature = "test-util"))]
pub(crate) fn stub_builder() -> reqwest::ClientBuilder {
    client_builder().https_only(false).no_proxy()
}

/// The longest wait on a 429 `Retry-After` before the next try. The value comes from the
/// server, so it is capped: a huge one would otherwise keep the request (and the view
/// waiting on it) stalled without bound. Harvest counts its rate limit per 15 s window, so a
/// minute covers every honest value.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(60);

/// The wait before retrying after a 429 that asked for `retry_after_secs`, at most
/// [`MAX_RETRY_WAIT`].
fn retry_wait(retry_after_secs: u64) -> Duration {
    Duration::from_secs(retry_after_secs).min(MAX_RETRY_WAIT)
}

/// The largest answer read into memory. A full page holds 2000 entries of about 2 KB each, so
/// this leaves room for long notes.
const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

/// The most pages one list call follows: 200,000 items at Harvest's page size, far above one
/// user's or one project's history. The page count comes from the server.
const MAX_PAGES: i64 = 100;

/// The JSON body of `resp`, read up to `limit` bytes.
pub(crate) async fn read_json<T: serde::de::DeserializeOwned>(
    resp: reqwest::Response,
    limit: u64,
) -> Result<T, HarvestError> {
    let body = easy_harvest_http::read_up_to(resp, limit)
        .await?
        .ok_or(HarvestError::TooLarge)?;
    serde_json::from_slice(&body).map_err(|e| HarvestError::Unreadable {
        line: e.line(),
        column: e.column(),
    })
}

/// The `Authorization` header, marked sensitive so `Debug` output omits it.
fn authorization_header(token: &ApiToken) -> Result<HeaderValue, HarvestError> {
    let mut value = HeaderValue::from_str(&format!("Bearer {}", token.expose()))?;
    value.set_sensitive(true);
    Ok(value)
}

/// The headers of every request: the token and the name of the app.
pub(crate) fn headers(token: &ApiToken) -> Result<HeaderMap, HarvestError> {
    let app = HeaderValue::from_static(concat!("EasyHarvest/", env!("CARGO_PKG_VERSION")));
    Ok(HeaderMap::from_iter([
        (AUTHORIZATION, authorization_header(token)?),
        (USER_AGENT, app),
    ]))
}

/// `response` if it has the status of a success.
pub(crate) fn check_response(
    response: reqwest::Response,
) -> Result<reqwest::Response, HarvestError> {
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED {
        return Err(HarvestError::Unauthorized);
    }
    if status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        let retry_after = response
            .headers()
            .get(reqwest::header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(5);
        return Err(HarvestError::RateLimited {
            retry_after_secs: retry_wait(retry_after).as_secs(),
        });
    }
    if !status.is_success() {
        return Err(HarvestError::Api {
            status: status.as_u16(),
        });
    }
    Ok(response)
}

impl HarvestClient {
    /// Create a new `HarvestClient`.
    ///
    /// Returns `Err(HarvestError::InvalidHeader)` when `token` or `account_id`
    /// holds a character a header value cannot carry.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::InvalidHeader`] if `token` or `account_id` is not a valid HTTP header value.
    /// - [`HarvestError::Http`] if the HTTP client cannot be built.
    pub fn new(token: &ApiToken, account_id: &str) -> Result<Self, HarvestError> {
        Self::with_builder(token, account_id, client_builder)
    }

    /// A client for a plain-HTTP stub server at `base_url`, for tests only: the one client
    /// that accepts `http://` URLs. Feature `test-util` gives it to dependent crates.
    ///
    /// # Errors
    ///
    /// As [`HarvestClient::new`].
    #[cfg(any(test, feature = "test-util"))]
    pub fn for_stub(
        token: &ApiToken,
        account_id: &str,
        base_url: &str,
    ) -> Result<Self, HarvestError> {
        Ok(Self::with_builder(token, account_id, stub_builder)?.with_base_url(base_url))
    }

    fn with_builder(
        token: &ApiToken,
        account_id: &str,
        builder: impl Fn() -> reqwest::ClientBuilder + Send + Sync + 'static,
    ) -> Result<Self, HarvestError> {
        let mut headers = headers(token)?;
        headers.insert("Harvest-Account-Id", HeaderValue::from_str(account_id)?);
        Ok(Self {
            http: HttpClient::new(move || builder().default_headers(headers.clone()))?,
            base_url: "https://api.harvestapp.com/v2".to_owned(),
            account_id: account_id.to_owned(),
        })
    }

    /// The account every request goes to.
    #[must_use]
    pub fn account_id(&self) -> &str {
        &self.account_id
    }

    /// Point the client at another base URL. The client still accepts HTTPS only; a test
    /// against a plain-HTTP stub uses `for_stub`.
    #[cfg(any(test, feature = "test-util"))]
    #[must_use]
    pub(crate) fn with_base_url(mut self, base_url: &str) -> Self {
        base_url.clone_into(&mut self.base_url);
        self
    }

    fn request(
        &self,
        http: &reqwest::Client,
        method: reqwest::Method,
        path: &str,
    ) -> reqwest::RequestBuilder {
        http.request(method, format!("{}{path}", self.base_url))
    }

    /// Send a request with automatic retry on 429 (rate limit).
    /// Retries up to 3 times, each after the server's `Retry-After` (5 s without one), at
    /// most [`MAX_RETRY_WAIT`].
    async fn send_with_retry(
        &self,
        request: impl Fn(&reqwest::Client) -> reqwest::RequestBuilder,
    ) -> Result<reqwest::Response, HarvestError> {
        /// Not measured. Harvest counts its limit per 15 s, so waiting once is normally enough.
        const MAX_RETRIES: u32 = 3;
        for attempt in 0..=MAX_RETRIES {
            let resp = self.http.send(&request).await?;
            match check_response(resp) {
                Ok(resp) => return Ok(resp),
                // Sleep and retry only when retries remain.
                Err(HarvestError::RateLimited { retry_after_secs }) if attempt < MAX_RETRIES => {
                    tokio::time::sleep(Duration::from_secs(retry_after_secs)).await;
                }
                // On the final attempt the guard above is false, so RateLimited
                // falls here and is returned as-is — the loop always exits via
                // one of the two `return` arms, never by running out of iterations.
                Err(e) => return Err(e),
            }
        }
        unreachable!("loop exits via return on every iteration")
    }

    // --- User ---

    /// Fetch the user the API token belongs to.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    pub async fn get_current_user(&self) -> Result<User, HarvestError> {
        let resp = self
            .send_with_retry(|http| self.request(http, reqwest::Method::GET, "/users/me"))
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    // --- Time Entries ---

    async fn list_time_entries(
        &self,
        user_id: Option<i64>,
        from: Option<&str>,
        to: Option<&str>,
        approval_status: Option<&str>,
        project_id: Option<i64>,
        page: Option<i64>,
    ) -> Result<TimeEntriesResponse, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                let mut req = self.request(http, reqwest::Method::GET, "/time_entries");
                if let Some(uid) = user_id {
                    req = req.query(&[("user_id", &uid.to_string())]);
                }
                if let Some(pid) = project_id {
                    req = req.query(&[("project_id", &pid.to_string())]);
                }
                if let Some(from) = from {
                    req = req.query(&[("from", from)]);
                }
                if let Some(to) = to {
                    req = req.query(&[("to", to)]);
                }
                if let Some(status) = approval_status {
                    req = req.query(&[("approval_status", status)]);
                }
                if let Some(page) = page {
                    req = req.query(&[("page", &page.to_string())]);
                }
                req
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Fetch all time entries of `user_id` for a date range, handling pagination.
    ///
    /// The user is required: without it the Harvest API returns the entries of every
    /// member of the projects a manager manages.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    /// - The first failing page ends the call and its error is returned.
    pub async fn list_all_time_entries(
        &self,
        user_id: i64,
        from: &str,
        to: &str,
    ) -> Result<Vec<TimeEntry>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self
                .list_time_entries(Some(user_id), Some(from), Some(to), None, None, Some(page))
                .await?;
            Ok((resp.time_entries, resp.total_pages))
        })
        .await
    }

    /// Fetch the running timer of `user_id`, if any.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    pub async fn running_entry(&self, user_id: i64) -> Result<Option<TimeEntry>, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                self.request(http, reqwest::Method::GET, "/time_entries")
                    .query(&[("is_running", "true"), ("user_id", &user_id.to_string())])
            })
            .await?;
        let body: TimeEntriesResponse = read_json(resp, MAX_BODY_BYTES).await?;
        Ok(body.time_entries.into_iter().next())
    }

    /// Fetch every time entry (of all users) booked on `project_id`,
    /// optionally from `from` up to and including `to` (`YYYY-MM-DD`). Handles pagination.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    /// - The first failing page ends the call and its error is returned.
    pub async fn list_all_project_time_entries(
        &self,
        project_id: i64,
        from: Option<&str>,
        to: Option<&str>,
    ) -> Result<Vec<TimeEntry>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self
                .list_time_entries(None, from, to, None, Some(project_id), Some(page))
                .await?;
            Ok((resp.time_entries, resp.total_pages))
        })
        .await
    }

    /// Fetch every unsubmitted time entry of `user_id` up to and including
    /// `to`, across all history (no `from`). Normally a single page.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    /// - The first failing page ends the call and its error is returned.
    pub async fn list_unsubmitted_time_entries(
        &self,
        user_id: i64,
        to: &str,
    ) -> Result<Vec<TimeEntry>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self
                .list_time_entries(
                    Some(user_id),
                    None,
                    Some(to),
                    Some("unsubmitted"),
                    None,
                    Some(page),
                )
                .await?;
            Ok((resp.time_entries, resp.total_pages))
        })
        .await
    }

    /// Create a time entry.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    pub async fn create_time_entry(
        &self,
        entry: &CreateTimeEntry,
    ) -> Result<TimeEntry, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                self.request(http, reqwest::Method::POST, "/time_entries")
                    .json(entry)
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Update the time entry `id`.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    pub async fn update_time_entry(
        &self,
        id: i64,
        entry: &UpdateTimeEntry,
    ) -> Result<TimeEntry, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                self.request(http, reqwest::Method::PATCH, &format!("/time_entries/{id}"))
                    .json(entry)
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Delete the time entry `id`. One that Harvest does not know counts as deleted: somebody did it
    /// on another computer or on Harvest's website.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    pub async fn delete_time_entry(&self, id: i64) -> Result<(), HarvestError> {
        let deleted = self
            .send_with_retry(|http| {
                self.request(
                    http,
                    reqwest::Method::DELETE,
                    &format!("/time_entries/{id}"),
                )
            })
            .await;
        match deleted {
            Ok(_) | Err(HarvestError::Api { status: 404 }) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Start (restart) the timer on an existing time entry.
    /// Harvest allows only one running timer at a time; starting a second one stops the first.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    pub async fn restart_timer(&self, id: i64) -> Result<TimeEntry, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                self.request(
                    http,
                    reqwest::Method::PATCH,
                    &format!("/time_entries/{id}/restart"),
                )
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Stop the running timer on a time entry.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    pub async fn stop_timer(&self, id: i64) -> Result<TimeEntry, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                self.request(
                    http,
                    reqwest::Method::PATCH,
                    &format!("/time_entries/{id}/stop"),
                )
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    // --- Company ---

    /// `GET /v2/company`. Harvest documents this as admin-only.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status (for example 403 for a non-admin account)
    pub async fn get_company(&self) -> Result<Company, HarvestError> {
        let resp = self
            .send_with_retry(|http| self.request(http, reqwest::Method::GET, "/company"))
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    // --- Project Assignments (projects assigned to current user) ---

    async fn list_my_project_assignments(
        &self,
        page: Option<i64>,
    ) -> Result<ProjectAssignmentsResponse, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                let mut req =
                    self.request(http, reqwest::Method::GET, "/users/me/project_assignments");
                if let Some(page) = page {
                    req = req.query(&[("page", &page.to_string())]);
                }
                req
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Fetch all project assignments for the current user, handling pagination.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    /// - The first failing page ends the call and its error is returned.
    pub async fn list_all_my_project_assignments(
        &self,
    ) -> Result<Vec<ProjectAssignment>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self.list_my_project_assignments(Some(page)).await?;
            Ok((resp.project_assignments, resp.total_pages))
        })
        .await
    }

    // --- Budgets ---

    async fn list_project_budget_reports(
        &self,
        page: Option<i64>,
    ) -> Result<ProjectBudgetReportResponse, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                let mut req = self
                    .request(http, reqwest::Method::GET, "/reports/project_budget")
                    .query(&[("is_active", "true")]);
                if let Some(page) = page {
                    req = req.query(&[("page", &page.to_string())]);
                }
                req
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Fetch the budget report of all active projects, handling pagination.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    /// - The first failing page ends the call and its error is returned.
    pub async fn list_all_project_budget_reports(
        &self,
    ) -> Result<Vec<ProjectBudgetReport>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self.list_project_budget_reports(Some(page)).await?;
            Ok((resp.results, resp.total_pages))
        })
        .await
    }

    async fn list_project_task_assignments(
        &self,
        project_id: i64,
        page: Option<i64>,
    ) -> Result<TaskAssignmentsResponse, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                let mut req = self.request(
                    http,
                    reqwest::Method::GET,
                    &format!("/projects/{project_id}/task_assignments"),
                );
                if let Some(page) = page {
                    req = req.query(&[("page", &page.to_string())]);
                }
                req
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Fetch all task assignments (with budgets) of a project, handling pagination.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    /// - The first failing page ends the call and its error is returned.
    pub async fn list_all_project_task_assignments(
        &self,
        project_id: i64,
    ) -> Result<Vec<TaskAssignmentBudget>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self
                .list_project_task_assignments(project_id, Some(page))
                .await?;
            Ok((resp.task_assignments, resp.total_pages))
        })
        .await
    }

    // --- Users (company directory; Administrator access required) ---

    async fn list_users(&self, page: Option<i64>) -> Result<UsersResponse, HarvestError> {
        let resp = self
            .send_with_retry(|http| {
                let mut req = self.request(http, reqwest::Method::GET, "/users");
                if let Some(page) = page {
                    req = req.query(&[("page", &page.to_string())]);
                }
                req
            })
            .await?;
        read_json(resp, MAX_BODY_BYTES).await
    }

    /// Fetch every user in the company directory, handling pagination.
    /// Requires the connected account to have Harvest Administrator access —
    /// non-admin tokens get a 403 from Harvest, surfaced as `HarvestError`.
    ///
    /// # Errors
    ///
    /// - [`HarvestError::Http`] if the request fails (connection, timeout)
    /// - [`HarvestError::Unauthorized`] if Harvest answers 401
    /// - [`HarvestError::RateLimited`] if Harvest still answers 429 after three retries
    /// - [`HarvestError::Api`] for any other non-success status
    /// - [`HarvestError::Unreadable`] or [`HarvestError::TooLarge`] if the answer is not the expected JSON or too long
    /// - The first failing page ends the call and its error is returned.
    pub async fn list_all_users(&self) -> Result<Vec<User>, HarvestError> {
        paginate_all(|page| async move {
            let resp = self.list_users(Some(page)).await?;
            Ok((resp.users, resp.total_pages))
        })
        .await
    }
}

/// Drive a Harvest paginated list endpoint to completion.
///
/// `fetch_page` is called with 1-based page numbers and must return the
/// page's items along with the total page count reported by the API;
/// shared by every `list_all_*` method so the "loop until `page >=
/// total_pages`" logic exists in exactly one place. More than [`MAX_PAGES`]
/// pages is an error, never a shortened list.
///
/// Callers deliberately omit `per_page`: Harvest's default is always its
/// maximum (currently 2000), and an out-of-range value is rejected with a
/// 422 rather than silently truncated.
async fn paginate_all<T, Fut>(
    mut fetch_page: impl FnMut(i64) -> Fut,
) -> Result<Vec<T>, HarvestError>
where
    Fut: std::future::Future<Output = Result<(Vec<T>, i64), HarvestError>>,
{
    let mut all = Vec::new();
    let mut page = 1;
    loop {
        let (items, total_pages) = fetch_page(page).await?;
        if total_pages > MAX_PAGES {
            return Err(HarvestError::TooLarge);
        }
        all.extend(items);
        if page >= total_pages {
            break;
        }
        page += 1;
    }
    Ok(all)
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// ADR-0004 decision C: the API error shows the status only; no body is kept.
    #[test]
    fn api_error_displays_the_status_only() {
        assert_eq!(
            HarvestError::Api { status: 422 }.to_string(),
            "API error (422)"
        );
    }

    /// The error of a request for the entries of user 47114711 to `url`.
    async fn failed_request(url: &str, timeout: Duration) -> HarvestError {
        let builder = move || stub_builder().timeout(timeout);
        HarvestClient::with_builder(&ApiToken::new("tok"), "1", builder)
            .unwrap()
            .with_base_url(url)
            .list_all_time_entries(47_114_711, "2025-01-01", "2025-12-31")
            .await
            .unwrap_err()
    }

    /// The user is told what happened; the address stays for the log, without the user in it.
    #[tokio::test]
    async fn a_request_without_an_answer_is_told_in_plain_words() {
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closing = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let [silent_url, closing_url] =
            [&silent, &closing].map(|l| format!("http://{}", l.local_addr().unwrap()));
        std::thread::spawn(move || {
            use std::io::Read;
            for mut stream in closing.incoming().flatten() {
                drop(stream.read(&mut [0_u8; 1024]));
            }
        });
        let long = Duration::from_secs(20);
        let short = Duration::from_millis(50);
        for (url, timeout, text) in [
            (
                "http://127.0.0.1:9",
                long,
                "Harvest cannot be reached. Check your internet connection, VPN or proxy.",
            ),
            (&silent_url, short, "Harvest did not answer in time."),
            (&closing_url, long, "The connection to Harvest broke off."),
        ] {
            let e = failed_request(url, timeout).await;
            assert_eq!(e.to_string(), text);
            let cause = std::error::Error::source(&e).unwrap().to_string();
            assert!(cause.contains("/time_entries"), "{cause}");
            for known in [cause, format!("{e:?}")] {
                assert!(!known.contains("47114711"), "{known}");
                assert!(!known.contains("2025-01-01"), "{known}");
            }
        }
    }

    /// The bookings that reach a server which hangs up on every connection, when the app books one
    /// entry at `<scheme>://` this server.
    async fn attempts_to_book(scheme: &str) -> usize {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("{scheme}://{}", listener.local_addr().unwrap());
        let connections = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = std::sync::Arc::clone(&connections);
        std::thread::spawn(move || {
            use std::io::Read;
            for mut stream in listener.incoming().flatten() {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                drop(stream.read(&mut [0_u8; 4096]));
            }
        });
        let entry = CreateTimeEntry {
            project_id: 1,
            task_id: 1,
            spent_date: "2026-12-23".to_owned(),
            hours: None,
            notes: None,
        };
        HarvestClient::with_builder(&ApiToken::new("tok"), "1", stub_builder)
            .unwrap()
            .with_base_url(&url)
            .create_time_entry(&entry)
            .await
            .unwrap_err();
        connections.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Without TLS the entry is sent and Harvest may have saved it; with TLS the connection
    /// fails before anything is sent.
    #[tokio::test]
    async fn a_booking_is_tried_again_only_while_nothing_was_sent() {
        assert_eq!(attempts_to_book("https").await, 2);
        assert_eq!(attempts_to_book("http").await, 1);
    }

    /// The answer to the deletion of a booking for which Harvest says `status`.
    async fn deletion_answered(status: &'static str) -> Result<(), HarvestError> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            for mut stream in listener.incoming().flatten() {
                let _read = stream.read(&mut [0_u8; 4096]).unwrap();
                let answer =
                    format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                stream.write_all(answer.as_bytes()).unwrap();
            }
        });
        let client = HarvestClient::for_stub(&ApiToken::new("t"), "1", &url).unwrap();
        client.delete_time_entry(7).await
    }

    /// WRITE-04: the booking can have been deleted on Harvest's website meanwhile.
    #[tokio::test]
    async fn a_booking_that_is_gone_already_counts_as_deleted() {
        deletion_answered("404 Not Found").await.unwrap();
        let refused = deletion_answered("403 Forbidden").await;
        assert!(matches!(refused, Err(HarvestError::Api { status: 403 })));
    }

    #[test]
    fn a_refusal_and_a_failure_of_harvest_have_their_own_texts() {
        let text = |status| HarvestError::Api { status }.to_string();
        assert_eq!(
            text(403),
            "Your Harvest account has no permission for this."
        );
        for status in [500, 503, 599] {
            assert_eq!(
                text(status),
                format!("Harvest reports a problem on its side: error {status}.")
            );
        }
    }

    #[tokio::test]
    async fn an_endless_page_count_ends_with_an_error() {
        let mut asked = 0;
        let result = paginate_all(|_| {
            asked += 1;
            async { Ok((vec![1], i64::MAX)) }
        })
        .await;
        assert!(matches!(result, Err(HarvestError::TooLarge)), "{result:?}");
        assert_eq!(asked, 1);
    }

    #[test]
    fn only_a_refusal_proves_that_nothing_was_saved() {
        assert!(HarvestError::Api { status: 502 }.outcome_unknown());
        let unreadable = HarvestError::Unreadable { line: 1, column: 1 };
        assert!(unreadable.outcome_unknown());
        assert!(!HarvestError::Api { status: 422 }.outcome_unknown());
        assert!(!HarvestError::Unauthorized.outcome_unknown());
    }

    /// EHSEC-09: an unreachable host fails after the connect limit, not the request limit.
    #[test]
    fn client_builder_sets_both_timeouts() {
        let config = format!("{:?}", client_builder());
        assert!(config.contains("connect_timeout: 10s"), "{config}");
        assert!(config.contains("timeout: 30s"), "{config}");
    }

    /// EHSEC-10: the production client refuses a plain-HTTP URL before connecting, even to a
    /// server that would answer.
    #[tokio::test]
    async fn production_client_rejects_plain_http() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        // Answers a request the client is not allowed to send, so only the refusal passes.
        std::thread::spawn(move || {
            use std::io::Write;
            if let Ok((mut stream, _)) = listener.accept() {
                let body = r#"{"id":7,"first_name":"A","last_name":"B","email":"a@b.c"}"#;
                drop(write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ));
            }
        });
        let client = HarvestClient::new(&ApiToken::new("tok"), "1")
            .unwrap()
            .with_base_url(&url);
        match client.get_current_user().await {
            Err(HarvestError::Http(e)) => assert!(e.is_builder(), "{e:?}"),
            other => panic!("expected the scheme to be refused, got {other:?}"),
        }
    }

    /// EHSEC-12: a huge `Retry-After` reaches the retry loop already capped, so no sleep can
    /// exceed the cap. The stub answers one 429; nothing sleeps.
    #[tokio::test]
    async fn check_response_caps_a_huge_retry_after() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read, Write};
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0_u8; 1024];
                drop(stream.read(&mut buf));
                drop(stream.write_all(
                    b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 4294967295\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                ));
            }
        });
        let client = HarvestClient::for_stub(&ApiToken::new("tok"), "1", &url).unwrap();
        let response = client
            .http
            .send(|http| client.request(http, reqwest::Method::GET, "/users/me"))
            .await
            .unwrap();
        match check_response(response) {
            Err(HarvestError::RateLimited { retry_after_secs }) => {
                assert_eq!(retry_after_secs, MAX_RETRY_WAIT.as_secs());
            }
            other => panic!("expected RateLimited, got {other:?}"),
        }
    }

    /// EHSEC-12: the server cannot make the client wait longer than the cap.
    #[test]
    fn retry_wait_is_capped() {
        assert_eq!(retry_wait(5), Duration::from_secs(5));
        assert_eq!(retry_wait(60), MAX_RETRY_WAIT);
        assert_eq!(retry_wait(61), MAX_RETRY_WAIT);
        assert_eq!(retry_wait(u64::MAX), MAX_RETRY_WAIT);
    }

    #[test]
    fn authorization_header_is_sensitive() {
        let header = authorization_header(&ApiToken::new("tok-7f3a9c")).unwrap();
        assert!(header.is_sensitive());
        assert!(!format!("{header:?}").contains("tok-7f3a9c"));
    }

    /// Invalid characters in the API token must return Err instead of panicking.
    ///
    /// The http crate accepts arbitrary bytes >= 32 (including non-ASCII UTF-8 bytes),
    /// so the test uses a control character (NUL, 0x00) that `HeaderValue::from_str`
    /// rejects.
    #[test]
    fn harvest_client_new_rejects_non_ascii_token() {
        // NUL byte (0x00) is < 32 and is rejected by HeaderValue::from_str.
        let result = HarvestClient::new(&ApiToken::new("token\x00value"), "123456");
        assert!(
            result.is_err(),
            "token containing a control character must return Err(InvalidHeader)"
        );
    }

    /// Invalid characters in the account ID must return Err instead of panicking.
    ///
    /// Uses a newline (0x0A) which is < 32 and is explicitly rejected by `HeaderValue`.
    #[test]
    fn harvest_client_new_rejects_non_ascii_account_id() {
        // Newline (0x0A) is < 32 and is rejected by HeaderValue::from_str.
        let result = HarvestClient::new(&ApiToken::new("valid_token"), "12345\n6789");
        assert!(
            result.is_err(),
            "account_id containing a newline must return Err(InvalidHeader)"
        );
    }
}
