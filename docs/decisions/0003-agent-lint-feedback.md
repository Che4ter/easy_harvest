---
status: proposed
date: 2026-12-16
decision-makers: owner
category: process
accepted-risk: false
---

# Clippy findings reach the coding agent through a PostToolUse hook

## Context and Problem Statement

An agent acts on a lint message about the line it just wrote. It forgets
rule text it read earlier. The official `rust-analyzer-lsp` plugin sends
rustc diagnostics after an edit, but no clippy findings. A
`rust-analyzer.toml` with `[check] command = "clippy"` did not change that
([design](../superpowers/specs/2026-12-16-rust-quality-design.md), sections
3 and 6.4). The design asks a spike to choose how clippy findings reach the
agent while it works:

* (a) a separately registered rust-analyzer with `check.command = "clippy"`
* (b) a PostToolUse hook on edits
* (c) a Stop hook at the end of the turn

## Decision Drivers

The spec criteria:

* Findings arrive in the same turn or the next one.
* No Cargo lock stalls when two agents work in parallel.
* Works without a language server. Cloud sessions start none.
* Cost per edit.

## Considered Options

* (a) A test plugin with an LSP server: rust-analyzer with
  `initializationOptions` `{"check": {"command": "clippy"}}`. Each spike
  session loads it with `--plugin-dir` and turns off the official plugin
  with `--settings`. User settings stay unchanged.
* (b) A PostToolUse hook on `Edit|Write|MultiEdit` of a `.rs` file. It runs
  `cargo clippy --all-targets --message-format=json` and keeps only the
  findings on the lines the edit changed, taken from the `structuredPatch`
  hunks in the payload. It returns them as `additionalContext`.
* (c) The same filter as a Stop hook. It covers every `.rs` file changed in
  the working tree (`git diff HEAD` plus untracked files).

## Decision Outcome

Chosen option: **(b), the PostToolUse hook, with its own target directory
(`target/clippy-feedback`)**. It is the only option that meets all four
criteria. The finding arrives with the tool result of the edit that caused
it. The hook needs no language server, and an edit costs about 1.5 s on a
warm build. With its own target directory the hook never waits for the
agent's builds. Two parallel agents each hold a lock only against the other's
hook run: we expect a wait under 1 s, inferred from the shared-`target/` runs
below (added delay at most 0.85 s). We did not run two sessions against the
own target directory. The official
`rust-analyzer-lsp` plugin stays recommended for rustc diagnostics and code
navigation.

Implementation:

* The hook: [`.claude/hooks/clippy-feedback.sh`](../../.claude/hooks/clippy-feedback.sh),
  registered in `.claude/settings.json` with a timeout of 60 s. It always
  exits 0.
* The clippy run has a budget of 45 s (`CLIPPY_FEEDBACK_BUDGET`). If it
  runs out, the hook kills the process group, and the agent gets one line
  saying that this edit was not checked. Partial build artifacts stay, so the
  next edit carries on from them.
* At most 12 findings are listed.
* When the crate does not compile, the agent gets one advisory line.
* `CLIPPY_FEEDBACK=off` turns the hook off. `CLIPPY_FEEDBACK_LOG` writes one
  JSON line per run.

### Measurements (2026-12-16, Claude Code 2.1.348, Sonnet, Fedora, 16 cores)

Step 1 inserted the same edit in each variant:
`if entries.len() == 0 { return Vec::new(); }` in `stats::daily_summaries`.
Each run was a fresh headless session (`claude -p`, stream-json) in a
throwaway clone. Delays are counted from the end of the Edit tool call.

| Variant | Finding reached the agent | Delay | When the agent saw it | Cost |
|---|---|---|---|---|
| (a) rust-analyzer, `check.command = "clippy"` | yes: `[Line 251:8] length comparison to zero … [len_zero] (clippy)` plus the `is_empty` suggestion | the server published it after 10.0 s | with the first model request after that. The request right after the edit (1.2 s later) did not have it, so it came on the one after. In this run that was 46 s, because the next tool call was a 45 s sleep | rust-analyzer flycheck, in the shared `target/` |
| (b) PostToolUse hook | yes: `src/stats.rs:251:8: warning[clippy::len_zero]: length comparison to zero (help: using `is_empty` is clearer and more explicit: `entries.is_empty()`)` | 1.49 s | with the Edit tool result, on the next model request | clippy 1.34 s; the whole hook 1.49 s |
| (c) Stop hook | yes: the same text, as Stop hook additional context | 2.5 s | only after the agent's final reply. The Stop hook made the agent continue | 1.35–1.45 s per turn |

Step 2 ran two sessions at the same time in one clone. Each made three edits
to its own file (`stats.rs`, `unsubmitted.rs`), then ran
`cargo check --all-targets`.

| Run | Hook runs | Runs with "Blocking waiting for file lock" | Hook time | Added delay |
|---|---|---|---|---|
| (b), shared `target/`, with the agents' `cargo check` | 6 | 3 (4 messages) | 1.36–1.69 s | ≤ 0.35 s over 1.34 s alone |
| (b), shared `target/`, two edits sent in one message | 6 | 3 | 1.43–2.19 s | ≤ 0.85 s |
| (b), shared `target/`, second run (pb2) | 6 | 2 (3 messages) | 1.35–1.57 s | ≤ 0.23 s |
| (c), shared `target/` | 2 | 0 | 0.31–1.39 s | none. Both sessions were told about both files' findings, including the file the other session edited |

A scripted test checked the stall case. While a cold
`cargo build --all-targets` ran (88–90 s), the hook fired three times:

| Hook target dir | Run 1 | Run 2 | Run 3 |
|---|---|---|---|
| shared `target/` | killed at the 45 s budget, lock wait | 39.1 s, lock wait | 0.32 s |
| own `target/clippy-feedback` | 0.85 s, no wait | 0.87 s | 0.81 s |

An own target directory costs one cold clippy build: 55–57 s for
easy_harvest, about 1.2 GB.

### Consequences

* Good: the agent sees the clippy finding for its edit before its next step.
  This needs `bash`, `jq` and `cargo` in the session. Cloud sessions were
  not measured; we expect it to work there because no language server is
  involved.
* Good: the agent's own `cargo build` and `cargo test` never hold up the
  hook, and the hook never holds them up.
* Bad: every `.rs` edit waits about 1.5 s for clippy on a warm build.
* Bad: the first edit in a fresh checkout starts a cold clippy build (about
  55 s). It can run past the 45 s budget once. The agent then gets the "not
  checked" line, and the next edit carries on from the partial build.
* Bad: `target/clippy-feedback` takes about 1.2 GB more disk.
* Bad: two parallel agents share `target/clippy-feedback`, so a hook run can
  wait for the other agent's run. Measured: less than 1 s.
* Bad: findings are filtered by the primary span of each message, so a
  finding that the edit caused but clippy reports elsewhere is missed: a
  newly unused import (reported on the `use` line), function-level lints
  (reported on the signature), and pure deletions. `scripts/quality-gate.sh`
  and CI check the whole tree and catch them.
* Bad: the hook lints the host target only. `cfg(windows)` code edited on
  Linux is checked by `scripts/quality-gate.sh` and CI, not by the hook.
* Bad: the hook needs `bash`, `jq`, `timeout` and `realpath`. On Windows
  without Git Bash and jq it does nothing, silently. To enable it there,
  install jq (`winget install jqlang.jq`) and run Claude Code with Git Bash.
  Untested on Windows.
* Bad: the fallback for an `Edit` payload without `structuredPatch` needs jq
  1.7 or newer (older versions return byte offsets for non-ASCII text); below
  that the hook skips such edits.
* The hook only acts on files under `CLAUDE_PROJECT_DIR` (or the working
  directory) whose cargo workspace root is that directory. Any other `.rs`
  file is ignored without running clippy, so build scripts of a foreign crate
  never run. Run from a subdirectory without `CLAUDE_PROJECT_DIR`, the hook
  falls back to `$PWD` as the project; the workspace root is then the
  repository root, not that directory, so the hook fails closed and reports
  no findings.

### Confirmation

`scripts/test-clippy-feedback.sh` runs the hook on fixture payloads
(`scripts/fixtures/clippy-feedback/`) against a one-file crate:

* An edit on a `len_zero` line reports `len_zero`, with or without the
  `structuredPatch` hunks.
* An edit on another line of the same file reports nothing.
* A `.rs` file in a second crate outside the project runs no clippy and
  creates no `target/` there.
* A non-`.rs` edit runs no clippy.
* A crate that does not compile gives the advisory line and exit 0.

## Pros and Cons of the Options

### (a) rust-analyzer with `check.command = "clippy"`

* Good: the measurement shows that `initializationOptions` delivers clippy
  findings, where `rust-analyzer.toml` did not.
* Bad: it needs a language server, and cloud sessions start none.
* Bad: it conflicts with the official `rust-analyzer-lsp` plugin, because
  two servers would run for `.rs` files. The official plugin is enabled in
  the tracked project `.claude/settings.json` and possibly at user scope, so
  using (a) means turning it off in both: a change to the project settings
  plus an owner action for user scope.
* Bad: when the finding arrives depends on the next model request after
  flycheck finishes (10 s here). The agent can take one or more further steps
  without it.
* Bad: flycheck writes into the shared `target/` and competes with the
  agent's builds for its lock.

### (b) PostToolUse hook

* Good: the finding comes in the same turn, with the tool result.
* Good: findings are limited to the lines the edit changed.
* Bad: the cost is paid on every edit, not once per turn.

### (c) Stop hook

* Good: clippy runs once per turn.
* Bad: the finding arrives only after the agent has declared itself done.
* Bad: the working-tree diff does not know which agent changed what. In the
  parallel run each session got the other session's finding. Limiting it to
  one session's edits needs state shared between hooks.

## More Information

* Spike sessions: 12 headless sessions. One was invalid: Claude Code skips
  `.claude/rules` and started no language server for a project inside a
  session scratchpad folder (`…/claude/s/<12 digits>/scratchpad`), so later
  clones lived outside it.
* Claude Code hooks reference: https://code.claude.com/docs/en/hooks
  (PostToolUse `additionalContext`, Stop `stop_hook_active`, timeouts).
* Plugin `lspServers` reference: https://code.claude.com/docs/en/plugins-reference.
* Modelled on agent-buenzli's Credo-on-changed-lines hook
  (`stacks/elixir/hooks/credochanged/`): same lines filter, `additionalContext`,
  fails open, bounded run.
* The design (section 6.7) moves this hook into agent-buenzli as its Rust
  hook. Until then, easy_harvest runs it as a project-local hook.

Revisit if:

* the official `rust-analyzer-lsp` plugin can be configured to run clippy.
* Claude Code starts language servers in cloud sessions.
* The per-edit cost goes above about 5 s on a warm build.
