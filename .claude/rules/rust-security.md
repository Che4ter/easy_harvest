---
paths:
  - "crates/easy_harvest_harvest/**"
  - "crates/easy_harvest_http/**"
  - "crates/easy_harvest_store/**"
  - "crates/easy_harvest_platform/**"
  - "crates/easy_harvest_update/**"
  - "src/app/update.rs"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on the I/O, platform and update modules -->
# Security and data integrity

## Secrets

- **RSSEC-01** Hold a secret in a newtype whose hand-written `Debug` and `Display` print a fixed placeholder. *(test: `format!("{:?}", value)` does not contain the secret)*
- **RSSEC-02** A secret never appears in a log line, an error message or a URL; tokens travel only in request headers. *(test: the `Display` of each client error does not contain the token the client was built with)*
- **RSSEC-03** Mark a credential header value with `HeaderValue::set_sensitive(true)` before inserting it. *(test: `format!("{:?}", header)` does not contain the token)*
- **RSSEC-04** A file other than the credential store that must hold secret data is created with mode 0600 (`OpenOptions` with `create_new(true)` and `OpenOptionsExt::mode(0o600)`), never with `File::create` or `fs::write`. *(test: on unix the created file's mode is 0o600)*
- **RSSEC-05** Credentials (tokens, passwords) are stored in the OS credential store. *(review: is a token or password stored anywhere but the OS credential store?)*
- **RSSEC-06** Deleting a credential removes every copy the program wrote. *(test: after deletion, no copy of the credential can be read back)*
- **RSSEC-07** Construct `keyring::Entry` only in the credentials module, from shared `const` service and user names. *(review: is there a `keyring::Entry::new` outside the credentials module?)*
- **RSSEC-08** Return every error from the credential store to the caller; never discard it with `.ok()` or `let _`. *(test: a failing credential store yields an `Err`)*

## HTTP

- **RSSEC-09** Build every HTTP client with `reqwest::Client::builder()`, setting `timeout` and `connect_timeout`. *(check: clippy::disallowed_methods (`reqwest::get`, `reqwest::Client::new`); test: `client_builder_sets_both_timeouts` in `crates/easy_harvest_harvest/src/client.rs` and `crates/easy_harvest_update/src/lib.rs`; review: no `Client::default()`, which clippy cannot ban)*
- **RSSEC-10** Set `https_only(true)` on every `reqwest::ClientBuilder`. *(test: `production_client_rejects_plain_http` in `crates/easy_harvest_harvest/src/client.rs`; `update_download_rejects_plain_http` and `release_check_rejects_plain_http` in `src/app/tests.rs`)*
- **RSSEC-11** Never switch off TLS certificate or hostname verification. *(check: clippy::disallowed_methods (`reqwest::ClientBuilder::*danger_accept_invalid_*`))*
- **RSSEC-12** Cap a server-provided retry delay before sleeping on it. *(test: `retry_wait_is_capped` in `crates/easy_harvest_harvest/src/client.rs`)*

## Self-update

- **RSSEC-13** Compare the SHA-256 of downloaded update bytes with the expected digest before writing any file. *(test: bytes with a wrong digest are rejected before any file is written)*
- **RSSEC-14** Verify a detached signature over a downloaded update against a public key embedded in the binary before installing it. *(review: is a signature verified against a key embedded in the binary?)*
- **RSSEC-15** Install only a strictly greater `MAJOR.MINOR.PATCH` than the running version: a stable release, or a `-beta.N` pre-release when the user turned on test versions. *(test: `parse_semver` and `newer_release` tests in `crates/easy_harvest_update/src/release.rs` and `crates/easy_harvest_update/tests/channel_selection.rs` cover equal, lower, beta ordering, malformed versions, and that a beta is never offered with the setting off)*
- **RSSEC-16** Stop a download that exceeds the expected asset size. *(test: `oversized_download_is_stopped` and `exact_size_download_passes` in `src/app/tests.rs`; `download_limit_is_the_expected_size_at_most_the_cap` in `crates/easy_harvest_update/src/installer.rs`)*

## Files and the OS

- **RSSEC-17** Persist user data and settings by writing a temp file in the same directory, calling `sync_all`, then `rename` over the target (a project helper may wrap this); never `fs::write` onto the live file. *(review: does a save write the target file in place?)*
- **RSSEC-18** A field added to a persisted struct carries `#[serde(default)]`. *(test: fixture files in the previous format still load)*
- **RSSEC-19** No persisted struct uses `#[serde(deny_unknown_fields)]`. *(review: would an older app version reject a newer file?)*
- **RSSEC-20** Quote or escape every path embedded in a command line that the OS or a shell will parse. *(test: the command-line builder keeps a path with spaces and quotes as one argument)*
- **RSSEC-21** Call OS APIs only through binding crates (`windows-sys`, `winreg`, `gtk`), never hand-written `extern` blocks, behind a safe `fn` in the platform module. *(review: is there an `extern` block or unsafe outside the platform module?)*
- **RSSEC-22** `unsafe` appears only in a platform module, under `#[expect(unsafe_code, reason = "…")]`. *(check: unsafe_code)*
- **RSSEC-23** Every `unsafe` block holds one unsafe operation and a `// SAFETY:` comment saying why its preconditions hold. *(check: clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)*
