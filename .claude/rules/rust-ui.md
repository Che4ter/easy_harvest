---
paths:
  - "src/ui/**"
  - "src/app.rs"
  - "src/app/**"
  - "src/ui.rs"
  - "crates/easy_harvest_platform/src/tray.rs"
  - "crates/easy_harvest_platform/src/tray/**"
---
<!-- the own rules of this project; where one differs from a rule of the playbook, the own one counts · loads on the iced app layer and the tray thread -->
# iced app layer, tasks and threads

`(policy)` marks a rule that rests on a project decision, not on an official doc.

## Views and messages

- **RSUI-01** A view function reads only its arguments and state: no clock, file system or keyring, and it builds no `Task`. *(review: does the view read anything outside its state?)*
- **RSUI-02** A `Message` variant carrying an async result carries the error as the `Display` string built at the `Task` boundary by `app::report` (ADR-0004); a small `#[derive(Debug, Clone)]` error enum only where the receiver matches on its variants. *(review: is the error string built anywhere but the `Task` boundary, or does a `Clone` enum cross where nobody matches on it?)*
- **RSUI-03** Input validation returns a domain error enum with a user-facing `Display`, shown through `to_string()` in one place. *(check: tests/structure, `errors-as-text`; review: is the text made in one place?)*
- **RSUI-04** Each page is a module with its own `State`, `Message`, `update` returning an `Action` or `Task`, and `view`; the root forwards with `Element::map` and `Task::map`. *(check: tests/structure, `whole-app-in-views`; `root-functions` is only reported; review: does a page's update mutate another page's state, or does a struct carry the whole app into a view or function, `struct Context { app: &mut EasyHarvest }`?)*
- **RSUI-05** The root state holds only cross-page state; a field used by one page lives in that page's `State`. *(check: tests/structure, `root-fields`; review: is the new root field used by more than one page?)*
- **RSUI-06** `(policy)` The result of a `Task` that a newer one supersedes is dropped. `for_account` and `for_user` stop the earlier request of a kind and `on_answer` drops its answer; "Loading…" follows from the request that runs (`is_loading`), nobody sets it. Where more than one may run, or the answer must match what is shown, the `Task` carries a number and the state it fills keeps the last one, one per kind of request. *(test: a stale result does not overwrite newer state)*
- **RSUI-07** Box a large `Message` variant. *(check: clippy::large_enum_variant)*
- **RSUI-17** What the user changes in a store goes through `change_store`, in the settings through `change_settings`, in the pensum history through `change_history`: a copy is changed and saved, and only then taken over. When the second save of a change over two files fails, `take_back` takes back what the first one wrote, never a copy made before it: what another computer had written stays. *(test: after a failed save the store is as before and the form still open; review: does a handler write to a store in memory before the save, or go on after a failed second save?)*
- **RSUI-18** `is_from_user` (`src/app/read_only.rs`) alone decides what is held back while a member is viewed; an answer from Harvest always passes. The lead changes the adjustments and the extra vacation days of a member too: `Message::Adjustment` says whose it is, the extra days ask themselves. *(check: its matches have no `_`, so a new message does not compile unsorted; review: does a handler ask `impersonating` to hold back an action?)*

## Tasks and threads

- **RSUI-08** Network, keyring and multi-file I/O run in `Task::perform` or `Task::future` and report back through a `Message`, never inside `update`. *(review: does update block on I/O?)*
- **RSUI-09** Inside a future, a blocking std or OS call (`std::fs`, a blocking channel receive, keyring) goes through `tokio::task::spawn_blocking`. *(review: does an async body call a blocking API directly?)*
- **RSUI-10** Never call `std::thread::sleep` on the iced or tokio runtime. *(check: clippy::disallowed_methods on `std::thread::sleep`)*
- **RSUI-11** A future or `spawn_blocking` closure does not panic. *(review: can a panic leave a page waiting for a message that never comes?)*
- **RSUI-12** `spawn_blocking` is only for bounded work that finishes; a loop that lives as long as the app runs on a named `std::thread::Builder` thread. *(review: does the blocking task ever end?)*
- **RSUI-13** Events from another thread enter the app as a `Message` through a `Subscription` or channel; shared state another thread reads is written only from `update`. *(review: does another thread mutate app state directly?)*
- **RSUI-14** An OS thread talks to async code over a `tokio::sync::mpsc` channel, never by polling a `std::sync::mpsc` receiver with `try_recv` and a sleep. *(review: does a loop poll and sleep instead of blocking?)*
- **RSUI-15** Every future in a looping `tokio::select!` branch is cancellation-safe per the tokio docs, or a comment says why dropping it loses nothing. *(review: what is lost when another branch wins?)*
- **RSUI-16** An awaited `JoinHandle` maps its `JoinError` into the result's error and logs it (ADR-0004). *(review: is a `JoinError` unwrapped or dropped?)*
