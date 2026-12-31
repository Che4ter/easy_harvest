---
paths:
  - "**/src/**/{main,app,application,ui,gui,view,views,screen,screens,page,pages,widget,widgets,theme,subscription}.rs"
  - "**/src/**/{app,ui,gui,view,views,screen,screens,page,pages,widget,widgets}/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 9c151e87f4c13017231d479315372a537f23dfd5 stacks/rust/modules/gui-iced.md
-->

<!-- stacks/rust/modules/gui-iced.md · loads on source files named after the parts of a user interface (opt-in) · blocking work, late answers, exit: rust-async.md -->

# Desktop programs with iced

**Use when:** the project draws its windows with iced. The names are those of iced 0.14. Take `async.md` too: it has the rules for work that blocks `update` (RSASYNC-01), answers that arrive late (RSASYNC-18) and work still running at exit (RSASYNC-04).

The globs go by file name. Where `view` or `update` lies elsewhere, list the paths in `buenzli.toml` under `[overrides."rust-gui-iced.md"]`: the list replaces the globs.

`(policy)` marks a rule that rests on a project decision, not on an official doc; a project overlay may record a different decision.

## State and view

- **ICED-01** `view` and `subscription` compute from the state alone: no clock, file, keyring or waiting lock, and no sorting or parsing of a long list, whose result `update` keeps in the state. They run after every batch of messages, `view` once per window.
- **ICED-02** Create `image::Handle::from_bytes`, `image::Handle::from_rgba` and `widget::Id::unique()` once and keep them in the state: each call gives a new identity, so an image made in `view` is loaded again after every message and can vanish meanwhile, and `operation::focus` finds no field.
- **ICED-03** A part that comes and goes does not move the fields after it: iced keeps focus, cursor and scroll position by the place among the siblings, at every level, and `None` in a `column!`, `row!` or `stack!` takes no place. Wrap the `Option` in `container(…)`. *(test: type, let the part appear, type again, in one `UserInterface` with its cache kept; each `Simulator` starts with an empty one)*
- **ICED-09** When rows come, go or move in a list whose rows hold fields, `update` returns `operation::focus` with the id of the field being edited. A `column` keeps the focus by place; a `keyed_column` follows the row only when rows go or come first, and moves the focus to another row when one is added in the middle or at the end. *(test: the focused field after each kind of change)*
- **ICED-04** `(policy)` Button and field get the same `Option` (`on_press_maybe`, `on_submit_maybe`), and `update` checks again before it starts a write: Enter does not ask the button, a held key sends again, and two clicks can come before the next `view`. *(test: send the message twice; the second task has `units() == 0`)*

## Tasks and subscriptions

- **ICED-05** Turn on iced's feature `tokio` when a `Task` or `Subscription` uses tokio or reqwest, and rely on no runtime of your own, whose tasks end when it is dropped. The default executor is a thread pool without a reactor: such a future panics, its message never comes, and each panic takes a thread out of the pool.
- **ICED-06** `(policy)` Every end of a `Task` clears the state that waits for it: its future returns a `Result`, `update` handles both arms, and whoever aborts it clears the state too. An aborted or panicked future sends no message, and a panic silences the rest of its `Task::batch` too. *(test: after an error nothing is loading)*
- **ICED-07** The stream of a `Subscription` does not end: it reports a failure as a message, waits and connects again. One that ended or panicked is not restarted while the same identity is returned; a new attempt number in the data of `run_with` does that.
- **ICED-08** The data of `Subscription::run_with` and `with` names the source (an address, an id) and holds nothing that changes while it runs: another hash ends the stream and starts a new one, and with a counter in it a connection never gets as far as its first event. Send changing input over a channel.

## Windows and tests

- **ICED-10** Where closing must ask, save or hide, set `exit_on_close_request` to `false`: with the default `true`, `window::close_requests()` reports nothing. Then every path ends in `window::close`, `iced::exit()` or a hidden window with a way back; an `iced::daemon` runs on without windows. *(test: a close request in each state)*
- **ICED-11** Assert the `bool` of `matches_image` and `matches_hash`, commit their files and set `ICED_TEST_BACKEND=tiny-skia`: a missing file is written and counts as a match, and its name holds the renderer, so another machine compares nothing. *(planned check: the gate fails when the tests leave a new file)*
