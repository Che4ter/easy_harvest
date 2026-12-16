---
paths:
  - "src/harvest/**"
  - "src/state/**"
  - "src/autostart.rs"
  - "src/tray.rs"
  - "src/update_installer.rs"
---
<!-- hand-written, moves to agent-buenzli stacks/rust (plan 3) · loads on the I/O and platform modules -->
# Errors in the I/O and platform modules

- **RSERR-01** A function that can fail across a module boundary returns a `thiserror` enum for its concern, with the cause in a `#[from]` or `#[source]` field; never `Result<_, String>` or `Result<_, ()>`. *(review: does a fallible function return a string or unit error?)*
- **RSERR-02** An error's `Display` text does not repeat its cause; the cause is reached through `source()`. *(review: does the message embed the inner error's text?)*
- **RSERR-03** Keep the cause when mapping an error: a `map_err` closure uses or wraps its argument. *(planned check: clippy::map_err_ignore (theme errors))*
- **RSERR-04** The app uses typed error enums, not `anyhow` or `eyre`. *(review: does the change add anyhow or eyre?)*
- **RSERR-05** Non-test code does not print with `println!` or `eprintln!`; until a logging crate is chosen, return the error to the caller, which shows it to the user. *(planned check: clippy::print_stdout, clippy::print_stderr (theme errors))*
- **RSERR-06** Code that reads data from disk or the network uses `.get()` or iterators, not indexing, string slicing or `panic!`. *(planned check: clippy::indexing_slicing, clippy::string_slice, clippy::panic (theme panics))*
