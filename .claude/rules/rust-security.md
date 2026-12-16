---
paths:
  - "src/harvest/**"
  - "src/state/**"
  - "src/autostart.rs"
  - "src/tray.rs"
  - "src/update_installer.rs"
  - "src/app/update.rs"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on the I/O, platform and update modules -->
# Security and data integrity

## Secrets

- **RSSEC-01** Hold a secret in a newtype whose hand-written `Debug` and `Display` print a fixed placeholder. *(test: `format!("{:?}", value)` does not contain the secret)*
- **RSSEC-02** A secret never appears in a log line, an error message or a URL; tokens travel only in request headers. *(test: the `Display` of each client error does not contain the token the client was built with)*
- **RSSEC-03** Mark a credential header value with `HeaderValue::set_sensitive(true)` before inserting it. *(test: `format!("{:?}", header)` does not contain the token)*
- **RSSEC-04** Write secret files with mode 0600 at creation (`OpenOptions` with `create_new(true)` and `OpenOptionsExt::mode(0o600)`), never with `File::create` or `fs::write`. *(test: on unix the created file's mode is 0o600)*
- **RSSEC-05** A credential file never lives in a directory a cloud client may sync. *(review: can the user point this path at a synced folder?)*
- **RSSEC-06** Removing an account or moving the data directory deletes every stored copy of its credential. *(test: after disconnect and after a data-directory change, no credential file remains in any directory the app used)*
- **RSSEC-07** Construct `keyring::Entry` only in the credentials module, from shared `const` service and user names. *(review: is there a `keyring::Entry::new` outside the credentials module?)*
- **RSSEC-08** When a credential falls back from the OS keyring to a file, the user is told. *(test: a failing keyring produces a visible message)*

## HTTP

- **RSSEC-09** Build every HTTP client with `reqwest::Client::builder()`, setting `timeout` and `connect_timeout`. *(check: clippy::disallowed_methods (`reqwest::get`, `reqwest::Client::new`))*
- **RSSEC-10** Set `https_only(true)` on every `reqwest::ClientBuilder`. *(review: does each client builder set https_only?)*
- **RSSEC-11** Never switch off TLS certificate or hostname verification. *(check: clippy::disallowed_methods (`reqwest::ClientBuilder::*danger_accept_invalid_*`))*
- **RSSEC-12** Cap a server-provided retry delay before sleeping on it. *(review: can the remote side make the app wait without bound?)*

## Self-update

- **RSSEC-13** Compare the SHA-256 of downloaded update bytes with the expected digest before writing any file. *(test: mismatching bytes end in the failed state and schedule no install)*
- **RSSEC-14** Verify a detached signature over the update against a public key compiled into the app before installing. *(review: is the binary's authenticity checked, not only its digest?)*
- **RSSEC-15** Install only a strictly greater stable `MAJOR.MINOR.PATCH` than the running version. *(test: equal, lower, pre-release and malformed versions are rejected)*
- **RSSEC-16** Stop a download that exceeds the expected asset size. *(review: is the download size bounded?)*

## Files and the OS

- **RSSEC-17** Persist user data and settings only through the atomic-write helper (temp file, `sync_all`, `rename`), never with `fs::write` onto the live file. *(review: does a save write the target file in place?)*
- **RSSEC-18** A field added to a persisted struct carries `#[serde(default)]`. *(test: fixture files in the previous format still load)*
- **RSSEC-19** No persisted struct uses `#[serde(deny_unknown_fields)]`. *(review: would an older app version reject a newer file?)*
- **RSSEC-20** Quote the executable path in every launch command written to the OS (registry Run value, `.desktop` `Exec=`, LaunchAgent plist). *(test: the formatter handles a path with spaces and quotes)*
- **RSSEC-21** Call OS APIs only through binding crates (`windows-sys`, `winreg`, `gtk`), never hand-written `extern` blocks, behind a safe `fn` in the platform module. *(review: is there an `extern` block or unsafe outside the platform module?)*
- **RSSEC-22** `unsafe` appears only in a platform module, under `#[expect(unsafe_code, reason = "…")]`. *(check: unsafe_code)*
- **RSSEC-23** Every `unsafe` block holds one unsafe operation and a `// SAFETY:` comment saying why its preconditions hold. *(check: clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)*
