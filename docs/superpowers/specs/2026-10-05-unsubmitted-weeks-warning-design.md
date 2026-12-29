> **Status (2026-12-29):** history — shipped in 3017b8e; design of the unsubmitted-weeks warning

# Unsubmitted-weeks warning — design

**Date:** 2026-10-05
**Status:** draft, awaiting review

## Goal

Invoicing depends on submitted timesheets, so every finished week must be
submitted for approval in Harvest. Weeks get forgotten, and a forgotten week
can sit unnoticed for months. Easy Harvest should warn, inside the app
window, whenever any past week of the signed-in user still has unsubmitted
time.

### Success criteria

- Any week before the current one that contains an entry with
  `approval_status == "unsubmitted"` produces a banner — no matter how far
  back it is.
- The current week triggers the warning only when a month has ended in it: its days up to the end of
  that month are due too (`submission_cutoff`).
- One API request per check in the normal case (zero or a few unsubmitted
  weeks).
- The banner offers a one-click route to the Harvest web timesheet, because
  submitting is not possible through the API (see Constraints).

### Non-goals (this iteration)

- Tray indicator (menu entry / badged icon) and desktop notifications.
  Explored and feasible on Windows + Linux; deliberately deferred.
- Checking team members' weeks in team-lead mode.
- Submitting from inside the app.

## Constraints and facts verified

- **No submit endpoint.** Harvest API v2 exposes `approval_status`
  (`unsubmitted` | `submitted` | `approved`) as a read-only field and as a
  list filter on `GET /v2/time_entries`; create/update do not accept it and
  no other endpoint submits a timesheet.
- **Server-side filter.** `GET /v2/time_entries?user_id=…&approval_status=unsubmitted&to=…`
  with no `from` returns only unsubmitted entries across all history.
- **Pagination.** `per_page` defaults to and is capped at 2000; the client
  omits it (fixed alongside this work — the previous `per_page=100` came from
  a mistaken review finding).
- **Accounts without approvals.** `approval_status` is `None`; such entries
  never match the filter, so the feature is silently inert.
- Only `unsubmitted` counts. `submitted` (awaiting approval) is the
  approver's side.
- **Web address.** `GET /v2/company` returns `base_uri`
  (`https://{subdomain}.harvestapp.com`) but is documented as
  *admin permissions required*; non-admin users cannot rely on it.
  No API endpoint documents the web app's page paths; the week view path
  `/time/week/YYYY/MM/DD` (zero-padded) was confirmed from the browser
  address bar.
- **Week start.** Weeks are Monday-based (ISO). Harvest lets admins pick
  Saturday/Sunday/Monday (`week_start_day`, again admin-only on
  `/v2/company`); non-Monday accounts are out of scope.

## Design

### 1. Harvest client (`src/harvest/client.rs`)

- `list_time_entries` gains an `approval_status: Option<&str>` parameter,
  appended as a query param when set. Existing callers pass `None`.
- New `list_unsubmitted_time_entries(user_id: i64, to: &str)` →
  `paginate_all` over `list_time_entries(Some(user_id), None, Some(to), Some("unsubmitted"), page)`.
- New `get_company() -> Company` for `GET /v2/company`; model in
  `src/harvest/models.rs` keeps only `base_uri: String`
  (e.g. `https://acme.harvestapp.com`). Called only when the signed-in user
  is an admin (`harvest_user_is_admin`).

### 2. Week grouping (new module `src/unsubmitted.rs`, re-exported via `lib.rs`)

Pure, I/O-free, unit-tested:

```rust
pub struct UnsubmittedWeek {
    pub monday: NaiveDate,
    pub hours: f64,
}

/// Group unsubmitted entries by ISO week (Monday start), sum `hours`,
/// drop the week containing `today`, sort oldest first.
pub fn unsubmitted_weeks(entries: &[TimeEntry], today: NaiveDate) -> Vec<UnsubmittedWeek>;

/// Banner text.
/// 1 week:  "Week 28 (7–13 Jul) has 8.0h unsubmitted"
/// n weeks: "3 weeks unsubmitted: W28, W36, W39"
pub fn banner_text(weeks: &[UnsubmittedWeek]) -> String;

/// Harvest web URL for a week: "{base_uri}/time/week/YYYY/MM/DD" (Monday).
pub fn week_url(base_uri: &str, monday: NaiveDate) -> String;
```

The request's `to` is the Sunday before the current week, or the end of last
month when that is later: a month that ends mid-week is submitted up to its
last day. So days that are not due are already excluded server-side;
`unsubmitted_weeks` drops them again so the function is correct on its own.

Week numbers in the text are ISO week numbers (`NaiveDate::iso_week().week()`).
Entries whose `spent_date` fails to parse are skipped.

### 3. App state and messages (`src/app/`)

New fields on `EasyHarvest`:

| Field | Type | Purpose |
|---|---|---|
| `unsubmitted_weeks` | `Vec<UnsubmittedWeek>` | last successful check result |
| `unsubmitted_checked_at` | `Option<Instant>` | throttle |
| `unsubmitted_dismissed` | `bool` | ✕ pressed this session; in memory only |
| `harvest_base_uri` | `Option<String>` | resolved web address (see §5) |

New `Message` variants (grouped under a small `UnsubmittedMsg` enum, matching
the per-feature message enums already used):

- `Check { force: bool }` — runs the check unless throttled (`force` bypasses).
- `Loaded(Result<Vec<UnsubmittedWeek>, String>)`
- `CompanyLoaded(Result<String, String>)`
- `OpenInHarvest` — opens `week_url(base_uri, oldest.monday)` via `open`.
- `Dismiss` — sets `unsubmitted_dismissed = true`.

**When it runs:**

- After `CurrentUserLoaded` succeeds (the user id is known): `Check { force: true }`,
  plus a one-time company fetch if the user is an admin and no web address
  is configured.
- When the window is (re)opened from the tray: `Check { force: false }`,
  skipped if the last check was under 5 minutes ago.
- The banner's **Recheck** button: `Check { force: true }`.
- Skipped when there is no client or the user id is not yet known.

**Whose data:** always `harvest_user_id` (the signed-in user), never
`effective_user_id()` — impersonation does not change it.

**Errors:** a failed check is logged with `eprintln!` and leaves the previous
result untouched; it never writes `error_banner`. A failed company fetch is
logged and falls back to the settings value; if neither is available the
Open button is hidden.

### 4. Banner (`src/app/view.rs`)

Extract the shared shape of `impersonation_banner` into

```rust
fn action_banner<'a>(
    text: String,
    background: Color,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message>
```

(text left, spacer, action buttons right, `[8, 16]` padding, full width) and
the translucent-dark button style into a helper. `impersonation_banner` is
rewritten on top of it; `update_banner` and `error_banner` stay as they are.

The warning banner is rendered when `unsubmitted_weeks`
is non-empty and `unsubmitted_dismissed` is false. It sits after the error
banner and before the update banner. Background `WARNING`. Actions:

1. **Open in Harvest** — only if `harvest_base_uri` is known.
2. **Recheck**
3. **✕** — `Dismiss`. Hidden until the app restarts; later background checks
   still update the data but do not re-show it this session.

The banner is not tied to a page; it shows on every page like the others.

### 5. Setting (`src/state/settings.rs`, `src/ui/settings_view.rs`)

There is deliberately no on/off switch: accounts without approvals never
match the filter, and ✕ covers "not now".

`harvest_web_address: Option<String>` (`#[serde(default)]`): a text field
"Harvest web address" (placeholder `yourcompany.harvestapp.com`).
Normalised on save: trimmed, `https://` prepended if missing, trailing `/`
stripped. Resolution order for `harvest_base_uri`:
this setting if non-empty, else `base_uri` from `/v2/company` (admins only),
else none. A fetched company `base_uri` is written into the setting so it is
fetched only once.

## Testing

Unit tests (no network):

- `unsubmitted_weeks`: entries on Monday and Sunday of the same week group
  together; entries across a year boundary (ISO week 1 / 52–53) group
  correctly; the current week is dropped, except its days up to a month end; multiple weeks sort oldest first;
  hours sum; empty input → empty output; unparsable `spent_date` skipped.
- `banner_text`: one week vs several weeks.
- `week_url`: zero-padded month/day, trailing-slash-free `base_uri`.
- Web-address normalisation: bare domain, with scheme, with trailing slash,
  surrounding whitespace, empty → `None`.
- App-level (`src/app/tests.rs`): `Loaded(Ok(..))` populates state; `Dismiss`
  hides the banner and a later `Loaded` does not re-show it; `Loaded(Err)`
  leaves `error_banner` untouched;
  throttle skips a non-forced check within 5 minutes.

Manual, once:

- Click **Open in Harvest** and confirm it lands on the right week
  (path and zero-padded month/day confirmed manually).
- Live check: an account with a known unsubmitted past week shows the
  banner, and it disappears after submitting + Recheck.

## Open risks

- The week path is observed, not documented; if Harvest changes it, only
  `week_url` changes.
- Non-admin users who have not entered the web address get no Open
  button until they do; the banner text and Recheck still work.
