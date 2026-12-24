---
paths:
  - "crates/easy_harvest_harvest/**"
  - "crates/easy_harvest_http/**"
  - "crates/easy_harvest_store/**"
  - "crates/easy_harvest_platform/**"
  - "crates/easy_harvest_update/**"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on the I/O and platform modules -->
# Errors in the I/O and platform modules

- **RSERR-01** A function that can fail across a module boundary returns a `thiserror` enum for its concern, with the cause in a `#[from]` or `#[source]` field; never `Result<_, String>` or `Result<_, ()>`. *(check: tests/structure, `errors-as-text`; review: is the cause kept in a field, and does no `Option<String>` or alias stand for an error?)*
- **RSERR-02** An error's `Display` text does not repeat its cause; the cause is reached through `source()`. Exception (ADR-0004): a user-facing error enum may include its cause in `Display`, with the texts kept as they are; such an error is logged with `%e` only, never with its source chain, and its user text comes from the one function `app::report(e: &(dyn std::error::Error + 'static)) -> String`, which logs the error and returns the text. *(review: does the message embed the inner error's text outside a user-facing enum, or is a user-facing error logged with its source chain?)*
- **RSERR-03** Keep the cause when mapping an error: a `map_err` closure uses or wraps its argument. *(check: clippy::map_err_ignore)*
- **RSERR-04** The app uses typed error enums, not `anyhow` or `eyre`. *(review: does the change add anyhow or eyre?)*
- **RSERR-05** Non-test code does not print with `println!` or `eprintln!`: an error for the user returns to the caller, which shows it; anything else goes to the log through the `tracing` macros (ADR-0004). *(check: clippy::print_stdout, clippy::print_stderr)*
- **RSERR-06** Code that reads data from disk or the network uses `.get()` or iterators, not indexing, string slicing or `panic!`. *(check: clippy::indexing_slicing, clippy::string_slice, clippy::panic)*
