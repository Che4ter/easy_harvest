<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 7b462ef34bc901491db8bc0a77f950dae5e593f7 stacks/rust/rules/digest.md
-->

<!-- stacks/rust/rules/digest.md · always loaded (no paths:) · the rules that matter most; each line cites the ids that hold the detail; lines naming a module apply when the project takes that module -->

# Rules digest

1. Before "done": `cargo fmt --check`, Clippy over all targets, `cargo test` (with nextest or `--all-targets` also `cargo test --doc`, if there is a library) and `cargo doc --no-deps` are clean under `CARGO_BUILD_WARNINGS=deny`, never `-- -D warnings`; suppress a lint with `#[expect(<lint>, reason = "…")]`. (RSDEP-01, RSDEP-08, RS-02, RS-03)
2. Ordinary failures return `Result`: outside tests no `unwrap()` or `expect()` on a failure that input, I/O or another process can cause; every `Result` is handled or returned, `let _ =` only under a reasoned `#[expect]`, never `.ok();`; a finished program or request still needs its status checked. (RS-01, RSERR-03, RSERR-04)
3. An error never becomes data that looks real, such as 0, an empty list or a default; the one exception is `NotFound` on the first load of a file, which means "nothing saved yet". (RSERR-01, RSERR-02)
4. Save through a temp file with the old permissions (a secret: `0o600`, RSSEC-08), `sync_all` and `rename`, and nothing over a file that could not be read or, unless the spec names a merge, has vanished since; `flush` a `BufWriter` before it is synced or dropped. (RSERR-05, RSERR-06, FS-02, FS-03)
5. Errors are types with their cause in `source()`, never `String`; the text names the step and its object, not the cause; an application may use one app-wide type (`anyhow::Error`). (RSERR-07, RSERR-08)
6. Outside data: reads with a limit that refuse the excess, numbers checked before use (`is_finite`, `try_from`, `checked_*`), `.get()` instead of `[i]` in parsers, text cut only at a character boundary. (RSSEC-01, RSSEC-02, RSSEC-09, RS-07)
7. Outside names and commands: a file name is not empty and has only `Normal` components before `join`; `Command` with `.arg()` and no shell; SQL values as bind parameters. (RSSEC-03, RSSEC-04, RS-11)
8. No `unsafe`, and the lint is never lowered to make code compile; secrets have a type that prints a placeholder and come from `getrandom`, `rand::rng()` or `SysRng`; temp and secret files are created new. (RSSEC-06, RSSEC-07, RSSEC-05, RSSEC-08)
9. Types say what a value is (`Path`, `Duration`); a type with an invariant has private fields and a fallible constructor, for serde too; what is not API is `pub(crate)`. (RS-24, RS-06, RS-08)
10. One concern per module or crate, no `utils`; a concern of its own leaves a function over 150 lines; no `.clone()` only to please the borrow checker. (RS-68, RS-67, RS-22)
11. A test fails when the effect it names is removed; it checks errors by variant and uses no outside network, real sleep or `set_var`; production code never asks `cfg!(test)`. (RSTEST-01, RSTEST-07, RSTEST-05, RSTEST-02, RS-05)
12. Dependencies: version and features from the registry, not from memory; `Cargo.lock` committed; a minimum age of 3 days; lint levels in `[workspace.lints]`, inherited by every member. (RSDEP-03, RSDEP-04, RSDEP-05, RSDEP-07)
13. Async (module `async`): no blocking call, a deadline on every outside wait, an owner for every task, a capacity or a stated bound for every channel, `flush` on a tokio `File`. HTTP (module `http-client`): timeouts, a body limit, an explicit redirect policy. (RSASYNC-01, RSASYNC-03, RSASYNC-04, RSASYNC-15, RSASYNC-05, RS-60, RS-59, RS-57)
14. A spec or plan records the Rust design decisions of `rust-design.md` before code. (RSDESIGN-01 to RSDESIGN-20)
15. Before a review, read `rust-review.md`: what no tool reports, and the default lints nobody may switch off.
