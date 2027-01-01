---
paths:
  - "**/src/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 27cb675705e9a66d6062b0411f4aee5398858a61 stacks/rust/rules/api.md
-->

<!-- stacks/rust/rules/api.md · loads on every Rust file below src/ · rules for every Rust file: rust-code.md -->

# API and doc comments

## Types, text and visibility

- **RS-06** A type with an invariant has private fields, a fallible constructor (`TryFrom` or `new -> Result`) and no `Deref` to its inner value; if it derives `Deserialize`, then with `#[serde(try_from = "…")]`. *(test: an invalid value is refused)*
- **RS-07** Cut text only at a character boundary (`floor_char_boundary(n)`, `.get(..n)`, `chars().take(n)`): `&s[..n]` panics inside a multi-byte character, and a length check does not help. *(test: a multi-byte character at the cut)*
- **RS-08** An item that is not API is private or `pub(crate)`; in an application that is everything `main`, `tests/` and other workspace members do not use. A `lib.rs` only its own package uses declares `mod`, not `pub mod`, and re-exports by name: rustc reports no unused item reachable from outside. *(check: rustc unreachable_pub, libraries)*

## Doc comments

- **RS-66** Write a doc comment as one summary line, an empty line, then what the code does now: no `# Arguments` or `# Returns` list, no types repeated from the signature, no design history.
