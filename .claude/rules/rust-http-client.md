---
paths:
  - "crates/easy_harvest_harvest/**"
  - "crates/easy_harvest_http/**"
  - "crates/easy_harvest_update/**"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 85f0ce4e174db803b7ec299d98af19d64c3a1e17 stacks/rust/modules/http-client.md
-->

<!-- stacks/rust/modules/http-client.md · loads on source files named after HTTP clients and downloads (opt-in) · bounded reads and secrets: rust-security.md -->

# HTTP clients

**Use when:** the project calls HTTP services or downloads over HTTP. The names are those of reqwest 0.13. Skip it for a project that only serves HTTP.

The globs go by file name: `client`, `http`, `api`, `fetch` or `download` in the name of a file below `src/`, or a folder named `client`, `http` or `api`. They miss a client in a file named for what it does (`installer.rs`), or in the `lib.rs` of a crate of its own. There, list the paths in `buenzli.toml` under `[overrides."rust-http-client.md"]` as `paths = [...]`: the list replaces the globs, so repeat those that still apply.

`(policy)` marks a rule that rests on a project decision, not on an official doc; a project overlay may record a different decision.

- **RS-57** `(policy)` Every client sets `.https_only(true)` (a test stub's client aside), `.referer(false)` and an explicit `.redirect(…)` policy: the default follows 10 hops to any host, sends a key header such as `x-api-key` along and the last URL with its query as `Referer`; a client with such a key stays on its host.
- **RS-58** `(policy)` A wait the server dictates (`Retry-After`) is capped, and the number of retries is limited. *(test: a very large `Retry-After`)*
- **RS-59** Read a response body in pieces (`chunk()`; `reqwest::blocking`: `take`) and fail above a stated limit (RSSEC-01); `bytes()`, `text()`, `text_with_charset()` and `json()` have no limit and are banned in `clippy.toml`, for both `Response` types if both are used. *(check: clippy disallowed_methods)*
- **RS-60** Build every client through its `builder()` with `.connect_timeout(…)` and `.timeout(…)`; the async one covers the whole body and has no default, the blocking one limits each read only, so there set `.timeout(…)` on the request too. A long download has no whole-body limit: async takes `.read_timeout(…)` instead, blocking leaves the one on the request out. Ban `reqwest::get` and `Client::new`. *(check: clippy disallowed_methods)*
- **RS-65** Call `Error::without_url()` where a reqwest error enters your error type or a log (`map_err`, not a bare `#[from]`): its `Display` ends in `for url (…)` with path and query, where ids and tokens stand, and `main` prints it with the chain. Name the service or the step instead (RSERR-08). *(test: the whole error chain of a failed request holds no URL)*
- **RS-61** Never accept invalid certificates: no `tls_danger_accept_invalid_certs`, no `tls_danger_accept_invalid_hostnames`, no `danger_*` alias, and with rustls no `dangerous()`, neither on `ClientConfig` nor on its builder. *(planned check: clippy disallowed_methods, one entry per path)*
- **RS-62** Keep reqwest's default TLS (rustls since 0.13), enable no `native-tls` feature, and ban `openssl-sys` and `native-tls` in `deny.toml`. *(check: cargo-deny bans)*
- **RS-63** A client of an outside service takes its base URL as a parameter and is tested against a local stub server; test-only constructors are behind the feature `test-util`. *(test: one stub server per client)*
- **RS-64** Mark credential headers with `HeaderValue::set_sensitive(true)` before inserting them. *(test: the `Debug` output lacks the token)*
