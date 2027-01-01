//! Connecting to Harvest with a token, in the setup and in the settings: the account it belongs
//! to is asked for, the token is tried, and only then both are saved.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use easy_harvest_core::models::User;
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::cache::CacheOwner;
use easy_harvest_harvest::accounts::{AccountsClient, HarvestAccount, TokenAccounts};
use easy_harvest_harvest::client::{HarvestClient, HarvestError};
use easy_harvest_store::token::{self, TokenStoreError};

use super::account::Wait;
use super::off_thread::Kind;
use super::tasks::load_project_cache;
use super::{EasyHarvest, Message, Task, report, without_full_stop};

#[cfg(test)]
pub(super) mod tests;

/// The field for the token.
pub(crate) const TOKEN_INPUT_ID: &str = "token_input";

/// Where Harvest creates tokens and shows the account IDs.
const TOKEN_PAGE: &str = "https://id.getharvest.com/developers";

const NO_TOKEN: &str = "Paste the token.";
const ID_AS_TOKEN: &str = "This looks like the account ID. Paste the token.";
const NO_ID: &str =
    "Enter the account ID. It is on the same page as the token, under Harvest, not Forecast.";
const NO_HARVEST: &str = "No Harvest account was found for this token. Do you know your account ID? Enter it here. It is on the same page as the token, under Harvest, not Forecast.";
const FORECAST: &str = "This token belongs to an account without Harvest, for example Forecast only. Log in to Harvest with your work address and create the token there.";
const NO_OTHER: &str = "This token has no other account.";
const REFUSED: &str = "Harvest does not accept this. Copy the token again, or create a new one.";

/// How much of the names of unknown products goes to the log.
const LOGGED_PRODUCT_CHARS: usize = 60;

/// What the user typed to connect, and what came of it.
#[derive(Clone, Default)]
pub(crate) struct ConnectForm {
    pub token_input: ApiToken,
    /// The token of the credential store as far as it was read or written; the field can hold it.
    pub(super) saved_token: ApiToken,
    /// Shown only when the account could not be found from the token.
    pub account_input: String,
    /// The ID the app put into the field; as long as the field holds it, nobody has typed there.
    offered_account: String,
    pub needs_account_id: bool,
    /// The accounts to choose from when the token has several.
    pub choices: Vec<HarvestAccount>,
    pub connecting: bool,
    pub error: Option<String>,
    /// The user and the account, as far as their names are known.
    pub connected_as: Option<String>,
    /// The name of the account in use; `None` when its ID was typed.
    pub account_name: Option<String>,
    /// The user wants to choose, so the account in use is no answer.
    asks_which: bool,
    /// How many Harvest accounts the token has; `None` as long as nobody asked.
    account_count: Option<usize>,
    /// The number of the last request; the answer of an earlier one is not used.
    request: u64,
}

/// Prints no fields: the names come from Harvest and are not for the log.
impl std::fmt::Debug for ConnectForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectForm").finish_non_exhaustive()
    }
}

impl ConnectForm {
    /// The form of somebody who uses the account `account_id`; empty when nobody has connected.
    pub(super) fn new(account_id: &str) -> Self {
        Self {
            account_input: account_id.to_owned(),
            offered_account: account_id.to_owned(),
            ..Self::default()
        }
    }

    /// The form after a log out. An answer that is still on its way belongs to the old account.
    pub(super) fn after_logout(&self) -> Self {
        Self {
            request: self.request + 1,
            ..Self::default()
        }
    }

    /// Drops what came of the last try, and its answer if it is still on its way. Also for whoever
    /// leaves the page: nobody is connected behind their back.
    pub(super) fn start_over(&mut self) {
        self.request += 1;
        self.connecting = false;
        if self.is_other_token() {
            // The number may be that of this token, which is not used after all.
            self.account_count = None;
        }
        self.asks_which = false;
        self.choices.clear();
        self.error = None;
    }

    /// Puts the ID of an account into its field.
    pub(super) fn offer_account(&mut self, id: &str) {
        id.clone_into(&mut self.account_input);
        id.clone_into(&mut self.offered_account);
    }

    /// The settings name the account `id` now, perhaps by another computer: its field follows, unless
    /// something else is typed there. After a log out elsewhere it keeps the one in use.
    pub(super) fn follow_account(&mut self, id: &str) {
        if !id.is_empty() && self.account_input == self.offered_account {
            self.offer_account(id);
        }
    }

    /// Whether the field holds a token other than the saved one.
    fn is_other_token(&self) -> bool {
        let token = self.token_input.trimmed();
        !token.is_empty() && token.expose() != self.saved_token.expose()
    }

    /// The token of the field, or why it can be none.
    fn typed_token(&self) -> Result<ApiToken, &'static str> {
        let token = self.token_input.trimmed();
        if token.is_empty() {
            return Err(NO_TOKEN);
        }
        if token.expose().bytes().all(|b| b.is_ascii_digit()) {
            return Err(ID_AS_TOKEN);
        }
        Ok(token)
    }

    /// Whether the fields hold a token, or the ID of an account, other than the saved ones;
    /// `account` is the saved ID.
    fn is_typed(&self, account: &str) -> bool {
        // Its field is shown only when it is asked for.
        let id = self.account_input.trim();
        let is_other_id = self.needs_account_id && !id.is_empty() && id != account;
        self.is_other_token() || is_other_id
    }

    /// Whether to offer another account. The app asks for the accounts only when it connects, so
    /// after a start it does not know whether there is one.
    pub(crate) fn may_have_other_accounts(&self) -> bool {
        self.account_count != Some(1) && self.choices.is_empty()
    }

    /// The name of one of the choices, with its number when the name alone does not tell it.
    pub(crate) fn choice_label(&self, account: &HarvestAccount) -> String {
        let same_name = |other: &&HarvestAccount| other.name == account.name;
        if account.name.is_empty() || self.choices.iter().filter(same_name).count() > 1 {
            format!("{} ({})", account.name, account.id)
                .trim()
                .to_owned()
        } else {
            account.name.clone()
        }
    }
}

/// A user and an account that Harvest accepted.
#[derive(Clone)]
pub(crate) struct Connected {
    user_id: i64,
    user_name: String,
    /// Without a name when the ID was typed.
    account: HarvestAccount,
    /// Whose projects are in the cache; `None` when there are none or it does not say it.
    cached: Option<CacheOwner>,
}

impl Connected {
    fn owner(&self) -> CacheOwner {
        CacheOwner {
            account_id: self.account.id.to_string(),
            user_id: self.user_id,
        }
    }
}

/// Prints no fields, as [`ConnectForm`].
impl std::fmt::Debug for Connected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connected").finish_non_exhaustive()
    }
}

/// Result of resolving `/v2/users/me` — just the fields the app acts on.
#[derive(Clone)]
pub(crate) struct CurrentUserInfo {
    pub id: i64,
    pub is_admin: bool,
    pub name: String,
}

/// Leaves out the name.
impl std::fmt::Debug for CurrentUserInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CurrentUserInfo")
            .field("id", &self.id)
            .field("is_admin", &self.is_admin)
            .finish_non_exhaustive()
    }
}

/// The first and the last name.
pub(super) fn full_name(user: &User) -> String {
    let name = format!("{} {}", user.first_name, user.last_name);
    name.trim().to_owned()
}

#[derive(Debug, Clone)]
pub(crate) enum ConnectMsg {
    TokenChanged(ApiToken),
    AccountChanged(String),
    Submit,
    /// The accounts of the token, with the number of the request.
    AccountsLoaded(u64, Result<TokenAccounts, String>),
    /// One of several accounts, by its ID.
    Choose(i64),
    /// Asks which account to use, also when one is in use.
    OtherAccount,
    /// Whether Harvest accepts the token with the account, with the number of the request.
    Checked(u64, Result<Connected, String>),
    /// Open the page with the tokens in the browser.
    OpenHarvest,
    /// Open the settings at the field for the token.
    OpenSettings,
}

/// Where the two clients ask; the tests put a stub in the place of Harvest.
#[derive(Debug, Clone)]
pub(super) enum Hosts {
    Harvest,
    #[cfg(test)]
    Stub(String),
}

impl Hosts {
    fn accounts(&self, token: &ApiToken) -> Result<AccountsClient, HarvestError> {
        match self {
            Self::Harvest => AccountsClient::new(token),
            #[cfg(test)]
            Self::Stub(url) => AccountsClient::for_stub(token, url),
        }
    }

    fn harvest(&self, token: &ApiToken, account_id: &str) -> Result<HarvestClient, HarvestError> {
        match self {
            Self::Harvest => HarvestClient::new(token, account_id),
            #[cfg(test)]
            Self::Stub(url) => HarvestClient::for_stub(token, account_id, url),
        }
    }
}

/// Asks Harvest for the user of `token` in `account`, and looks whose projects are in the cache of
/// `data_dir`.
async fn check(
    hosts: Hosts,
    token: ApiToken,
    account: HarvestAccount,
    data_dir: PathBuf,
) -> Result<Connected, HarvestError> {
    let client = hosts.harvest(&token, &account.id.to_string())?;
    let user = client.get_current_user().await?;
    Ok(Connected {
        user_id: user.id,
        user_name: full_name(&user),
        account,
        cached: load_project_cache(data_dir).await.and_then(|c| c.owner),
    })
}

/// Notes how many accounts are of a product the app does not know, and its name: should Harvest
/// call itself something else than its documentation says, the log is where to see it.
fn log_unknown_products(products: &[String]) {
    if products.is_empty() {
        return;
    }
    let names: BTreeSet<&str> = products.iter().map(String::as_str).collect();
    let names = names.into_iter().collect::<Vec<_>>().join(", ");
    let mut shown: String = names.chars().take(LOGGED_PRODUCT_CHARS).collect();
    if shown.len() < names.len() {
        shown.push('…');
    }
    // `?` escapes line breaks, so the name cannot look like a line of its own.
    tracing::warn!(accounts = products.len(), products = ?shown, "accounts of an unknown product");
}

/// Why the user has to type the account ID. It never says that the token is wrong: Harvest does
/// not document the lookup for personal tokens, so a refusal there proves nothing.
fn not_found_text(e: &HarvestError) -> String {
    let text = report(e);
    let cause = match e {
        HarvestError::Unauthorized => "API error (401)",
        _ => without_full_stop(&text),
    };
    format!(
        "The app could not find your account by itself: {cause}. Enter the account ID too. It is on the same page as the token, under Harvest, not Forecast."
    )
}

/// Whether Harvest does not let the user in. Which status it sends for a wrong account ID is not
/// known.
const fn is_refused(e: &HarvestError) -> bool {
    matches!(
        e,
        HarvestError::Unauthorized
            | HarvestError::InvalidHeader(_)
            | HarvestError::Api { status: 403 | 404 }
    )
}

/// Why Harvest does not let the user in. Each refusal has the same text.
fn refused_text(e: &HarvestError, is_id_typed: bool) -> String {
    let text = report(e);
    if !is_refused(e) {
        text
    } else if is_id_typed {
        format!("{REFUSED} Check the token and the account ID.")
    } else {
        REFUSED.to_owned()
    }
}

/// Why the profile of somebody who is connected could not be loaded. The account stands in the
/// settings that all computers share, the token does not, so after a start it can be for another one.
pub(super) fn profile_failure(e: &HarvestError) -> String {
    let text = report(e);
    if is_refused(e) {
        let cause = without_full_stop(&text);
        format!(
            "{cause}. If the Harvest account was changed on another computer, connect here too."
        )
    } else {
        text
    }
}

impl EasyHarvest {
    /// Whether the connection fields hold something that is not saved.
    pub(super) fn is_connect_typed(&self) -> bool {
        self.connect.is_typed(&self.settings.account_id)
    }

    pub(super) fn update_connect(&mut self, msg: ConnectMsg) -> Task<Message> {
        match msg {
            ConnectMsg::TokenChanged(token) => {
                self.connect.start_over();
                self.connect.token_input = token;
                // Its account may be found, even if the one before had none or the VPN was off.
                self.connect.needs_account_id = false;
                Task::none()
            }
            ConnectMsg::AccountChanged(id) => {
                self.connect.start_over();
                self.connect.account_input = id;
                Task::none()
            }
            ConnectMsg::Submit => self.on_connect_submit(),
            ConnectMsg::AccountsLoaded(request, result) => {
                self.on_connect_accounts(request, result)
            }
            ConnectMsg::Choose(id) => {
                let chosen = self.connect.choices.iter().find(|a| a.id == id).cloned();
                match chosen {
                    Some(account) if !self.connect.connecting => self.check_account(account),
                    _ => Task::none(),
                }
            }
            ConnectMsg::OtherAccount => self.ask_for_account(),
            ConnectMsg::Checked(request, result) => self.on_connect_checked(request, result),
            ConnectMsg::OpenSettings => self.open_settings_at(TOKEN_INPUT_ID),
            ConnectMsg::OpenHarvest => {
                if let Err(e) = open::that_detached(TOKEN_PAGE) {
                    tracing::warn!(error = %e, "could not open the page with the tokens");
                }
                Task::none()
            }
        }
    }

    /// Asks for the accounts of the token, or tries the typed one.
    fn on_connect_submit(&mut self) -> Task<Message> {
        if self.connect.connecting {
            return Task::none();
        }
        self.connect.start_over();
        if let Err(text) = self.connect.typed_token() {
            return self.connect_error(text);
        }
        let typed = self.connect.account_input.trim();
        if !self.connect.needs_account_id || typed.is_empty() {
            return self.look_up_accounts();
        }
        let Ok(id) = typed.parse() else {
            return self.connect_error(NO_ID);
        };
        let name = String::new();
        self.check_account(HarvestAccount { id, name })
    }

    /// Lets the user choose among the accounts of the token, also when one is in use. The field is
    /// empty after a start, so the stored token goes there.
    pub(super) fn ask_for_account(&mut self) -> Task<Message> {
        if self.connect.connecting {
            return Task::none();
        }
        self.connect.start_over();
        self.connect.needs_account_id = false;
        self.connect.asks_which = true;
        if !self.connect.token_input.trimmed().is_empty() {
            return self.look_up_accounts();
        }
        self.connect.connecting = true;
        self.with_stored_token(|app, token| {
            app.connect.connecting = false;
            app.connect.token_input = token.unwrap_or_default();
            app.look_up_accounts()
        });
        Task::none()
    }

    /// Asks for the accounts of the token in the field. The settings are read first: another computer
    /// may have changed the account, which the answer is compared with.
    pub(super) fn look_up_accounts(&mut self) -> Task<Message> {
        self.take_over_settings();
        let token = match self.connect.typed_token() {
            Ok(token) => token,
            Err(text) => return self.connect_error(text),
        };
        self.connect.connecting = true;
        let request = self.connect.request;
        let hosts = self.hosts.clone();
        let accounts = async move {
            let found = hosts.accounts(&token)?.accounts().await?;
            log_unknown_products(&found.unknown_products);
            Ok(found)
        };
        Task::perform(accounts, move |result: Result<_, HarvestError>| {
            let result = result.map_err(|e| not_found_text(&e));
            Message::Connect(ConnectMsg::AccountsLoaded(request, result))
        })
    }

    fn connect_error(&mut self, text: impl Into<String>) -> Task<Message> {
        self.connect.error = Some(text.into());
        Task::none()
    }

    /// Goes on with the account in use or the only one, else lets the user choose.
    fn on_connect_accounts(
        &mut self,
        request: u64,
        result: Result<TokenAccounts, String>,
    ) -> Task<Message> {
        if request != self.connect.request {
            return Task::none();
        }
        self.connect.connecting = false;
        self.connect.account_count = result.as_ref().ok().map(|found| found.harvest.len());
        let found = match result {
            Ok(found) => found,
            Err(text) => {
                self.connect.needs_account_id = true;
                return self.connect_error(text);
            }
        };
        self.connect.needs_account_id = false;
        let asks = self.connect.asks_which;
        // A new token is for the account of the settings, which another computer may have changed.
        let expected = if asks {
            self.account_id_in_use()
        } else {
            &self.settings.account_id
        };
        let is_expected = |a: &&HarvestAccount| a.id.to_string() == expected;
        let known = found.harvest.iter().find(is_expected);
        match (found.harvest.as_slice(), known) {
            ([], _) => {
                self.connect.needs_account_id = true;
                self.connect_error(if found.has_forecast {
                    format!("{FORECAST} {NO_HARVEST}")
                } else {
                    NO_HARVEST.to_owned()
                })
            }
            ([_], Some(_)) if asks => self.connect_error(NO_OTHER),
            ([only], None) if !asks => self.check_account(only.clone()),
            (_, Some(known)) if !asks => self.check_account(known.clone()),
            _ => {
                self.connect.choices = found.harvest;
                Task::none()
            }
        }
    }

    /// Tries the token with `account`; nothing is saved before Harvest accepts both.
    fn check_account(&mut self, account: HarvestAccount) -> Task<Message> {
        self.connect.connecting = true;
        self.connect.error = None;
        let request = self.connect.request;
        let is_id_typed = self.connect.needs_account_id;
        let token = self.connect.token_input.trimmed();
        let data_dir = self.settings.data_dir.clone();
        let checked = check(self.hosts.clone(), token, account, data_dir);
        Task::perform(checked, move |result| {
            let result = result.map_err(|e| refused_text(&e, is_id_typed));
            Message::Connect(ConnectMsg::Checked(request, result))
        })
    }

    /// Saves what Harvest accepted and goes to the page that follows.
    fn on_connect_checked(
        &mut self,
        request: u64,
        result: Result<Connected, String>,
    ) -> Task<Message> {
        if request != self.connect.request {
            return Task::none();
        }
        self.connect.connecting = false;
        let connected = match result {
            Ok(connected) => connected,
            Err(text) => {
                // The number was that of the refused token.
                self.connect.account_count = None;
                return self.connect_error(text);
            }
        };
        let token = self.connect.token_input.trimmed();
        let account_id = connected.account.id.to_string();
        let client = match self.hosts.harvest(&token, &account_id) {
            Ok(client) => client,
            Err(e) => return self.connect_error(report(&e)),
        };
        let is_setup = self.is_setup_open();
        let credentials = Arc::clone(&self.off_thread.credentials);
        let dir = self.settings.data_dir.clone();
        let save = move || {
            let saved = if is_setup {
                token::save_stored(&*credentials, &token)
            } else {
                token::save(&*credentials, &token, &dir)
            };
            (token, saved)
        };
        // It goes on until the token is saved.
        self.connect.connecting = true;
        self.off_thread(Kind::CredentialStore, save, |app, (token, saved)| {
            app.connect.connecting = false;
            // The old file is deleted after the token was saved.
            if matches!(
                saved,
                Ok(()) | Err(TokenStoreError::LegacyFileNotRemoved(..))
            ) {
                app.connect.saved_token = token;
            }
            // On failure the client still uses the token for this session; the notice says so until
            // it is fixed.
            app.token_notice = saved.err().map(|e| report(&e));
            let told = if app.token_notice.is_some() {
                app.tell_before_leaving()
            } else {
                Task::none()
            };
            Task::batch([app.use_connection(connected, client), told])
        });
        Task::none()
    }

    /// Goes on with the account the user has connected to. When they chose or typed it, it counts for
    /// all computers, so the settings are read first: another one may have changed the account
    /// meanwhile, and the save compares with it. An account the app took by itself leaves such a
    /// change as it is.
    fn use_connection(&mut self, connected: Connected, client: HarvestClient) -> Task<Message> {
        if !self.connect.choices.is_empty() || self.connect.needs_account_id {
            self.take_over_settings();
        }
        let is_same_person = self.is_same_person(&connected);
        let is_usual_account = self.is_usual_account(&connected);
        let whose = self.figures_for(&connected.owner(), connected.cached.as_ref());
        let task = self.finish_connect(connected, client);
        self.set_figures_of(whose);
        let next = self.follow_connection(is_same_person, is_usual_account);
        Task::batch([task, next])
    }

    /// Whether the user of the app connects again. The account alone does not tell it: everybody in
    /// a company has the same. Without a known user it counts as somebody else.
    fn is_same_person(&self, connected: &Connected) -> bool {
        self.client.is_some()
            && self.account_id_in_use() == connected.account.id.to_string()
            && self.harvest_user_id == Some(connected.user_id)
    }

    /// Whether somebody without a token, for example on a new computer, connects to the account of
    /// the settings, and the projects in the cache are not those of another user.
    fn is_usual_account(&self, connected: &Connected) -> bool {
        let owner = connected.owner();
        self.client.is_none()
            && self.settings.account_id == owner.account_id
            && connected
                .cached
                .as_ref()
                .is_none_or(|known| *known == owner)
    }

    /// Whether nobody knows who used the app, for example because the token had expired before the
    /// start, and the projects in the cache are those of the user who connects.
    fn is_last_user(&self, connected: &Connected) -> bool {
        let owner = connected.owner();
        self.harvest_user_id.is_none()
            && self.account_id_in_use() == owner.account_id
            && connected.cached.as_ref() == Some(&owner)
    }

    /// Saves the account and starts loading the user. For another person or account
    /// the app forgets what it has loaded.
    pub(super) fn finish_connect(
        &mut self,
        connected: Connected,
        client: HarvestClient,
    ) -> Task<Message> {
        let is_same_person = self.is_same_person(&connected);
        let is_last_user = self.is_last_user(&connected);
        let Connected {
            user_name, account, ..
        } = connected;
        let account_id = account.id.to_string();
        let earlier = std::mem::replace(&mut self.settings.account_id, account_id.clone());
        if !earlier.is_empty() && earlier != account_id {
            self.forget_web_address();
        }
        self.save_settings_or_warn();
        if is_same_person {
            // What failed with the old token is read again.
            self.mark_booked_pages_stale();
            self.try_past_years_again();
        } else if is_last_user {
            self.forget_account_but_corrections();
        } else {
            self.forget_account();
        }
        self.connect.account_name = Some(account.name.clone()).filter(|name| !name.is_empty());
        let names = [user_name, account.name];
        let names: Vec<_> = names.into_iter().filter(|n| !n.is_empty()).collect();
        self.connect.connected_as = (!names.is_empty()).then(|| names.join(", "));
        self.connect.offer_account(&account_id);
        self.connect.needs_account_id = false;
        self.connect.choices.clear();
        self.client = Some(client);
        // Load the user ID first; once resolved, CurrentUserLoaded will dispatch the page loads,
        // so every request is filtered to the current user.
        self.harvest_user_id = None;
        self.load_profile(Wait::Shown)
    }
}
