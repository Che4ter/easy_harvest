# Easy Harvest

A desktop app (Rust, iced) for Windows, macOS and Linux to book and check time entries in Harvest. Employees see their work day, overtime and vacation; team leads also see the bookings, overtime and vacation of their members. People rely on the balances, so a wrong balance, a lost work day or a wrong booking in Harvest must never happen.

## Where things are

| Area | Code | Tests |
|---|---|---|
| State, messages, requests | `src/app.rs`, `src/app/` | beside the code, `src/app/tests.rs` |
| Pages and widgets | `src/ui/` | `src/app/view/tests/`, beside the code; `scripts/gallery.sh` shows whether a rebuild changed the look |
| Calculations, data types | `crates/easy_harvest_core/` | beside the code |
| Files of the data folder, token | `crates/easy_harvest_store/` | beside the code, `crates/easy_harvest_store/tests/` |
| Harvest API | `crates/easy_harvest_harvest/`, `crates/easy_harvest_http/` | beside the code, `tests/` of each crate against a local stub |
| Self-update | `crates/easy_harvest_update/` | beside the code, `crates/easy_harvest_update/tests/` |
| Tray, autostart | `crates/easy_harvest_platform/` | beside the code |
| Structure, workflows, scripts | `scripts/`, `.github/workflows/` | `tests/` |

Rules load by path from `.claude/rules/`. Decisions: `docs/decisions/`. Open work: `docs/roadmap.md`.

## Limits

What must hold in every change, whatever the task says:
- An update changes nobody's balance unless the user changes something (ADR-0008).
- Files of the last stable release still load; the fixtures in `crates/easy_harvest_store/tests/fixtures/persisted/` are never regenerated.
- What a later version wrote is never lost: a file this version does not understand is not written, a field it does not know survives a save. A change that an older version cannot read or would damage raises `SCHEMA` (`crates/easy_harvest_store/src/schema.rs`).
- Time entries from Harvest and the list of the company's users stay in memory, never in a file or a log.
- The app talks only to Harvest and GitHub, without telemetry. With the file `updates-off` beside the program it never asks GitHub.
- While a member is viewed, the user can change nothing in Harvest (`src/app/read_only.rs`).
- The repository is public: no real people, companies, customers or projects in code, tests, docs or commits. New invented data uses the Portal 2 theme (Aperture Science, Chell, GLaDOS).

## Traps

- Two clicks can come from the same picture: the second one must not hit what moved into the place of the first.
- After a timeout, a 5xx or an unreadable answer nobody knows whether Harvest made the change (`outcome_unknown`). Say that it is not confirmed, never that it failed, read the data again, and never send the change again without the user.
- The task or project of an existing entry may be closed by now and missing from the list of assignments.
- Another computer can change the data folder while the app runs, so what is in memory or in an open form can be old. Take over what is there before a save, and overwrite only what the user changed.
- Hours stand as `5:30` in some places and as `5.5` in others on purpose, because people compare them with a report. Never unify them.

## How we work

- **Look it up, do not guess.** When you are not sure how a library, framework or tool behaves, read its official documentation or source for the version in the lock file before you decide. If you cannot check it, say so.
- **Current versions.** Something new comes in at its latest stable version that fits the project, looked up in the registry, not from memory, and at least 3 days old unless it fixes a security hole. Use the way of doing things that the docs of that version recommend. What is there already is updated in a change of its own, never in passing.
- **The size of the change decides the process.** Full way (brainstorming, spec, plan, reviews per task): the order leaves open what the user should see, or the work stores data in a new form, changes who may see or do what, changes a public interface, or spans several areas. Direct way (failing test, change, one review by a fresh agent): everything else, also a small new function whose result the order already says, a fault with a known right result, a text, a dependency or a refactoring in one area; here you may skip the brainstorming and planning skills. Say in one sentence which way you take. If a direct change turns out bigger, stop and switch.
- **Done means checked.** Run the tests of what you touched and the static checks after the last edit, and quote both result lines.
- Never `git stash`. Commit and push only when asked.

## Commands

| When | Command |
|---|---|
| after an edit in the app | `cargo test --locked -p easy_harvest --lib app::carryover` (the module you touched) |
| after an edit in a crate | `cargo test --locked -p easy_harvest_store --lib merge` (the module you touched), `--test missing_file` for one file in `tests/` |
| after a change of Rust code | `cargo test --locked --test structure`; it fails when a count rises and also when it falls |
| before "done" | with `CARGO_BUILD_WARNINGS=deny`: `cargo fmt --check`, `cargo clippy --workspace --all-targets --locked`, `cargo test --workspace --locked`, `cargo doc --workspace --no-deps --locked` |
| before a merge | `scripts/quality-gate.sh` |

## Read first

| When you … | Read |
|---|---|
| look for the place of something | `docs/architecture/building-blocks.md` |
| touch startup, saving, past years or the setup | `docs/architecture/runtime.md` |
| change what the data folder holds | `docs/decisions/0008-shared-files-hold-facts.md` |
| build for another system | `docs/development.md` |
