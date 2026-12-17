> **Status (2026-12-16):** current — design of the Rust quality rebuild, approved by the owner

# Idiomatic, secure, maintainable Rust: easy_harvest as the proving ground for a buenzli Rust stack — Design

**Date:** 2026-12-16
**Status:** draft, for owner review

## 1. Intent

Agent-written code drifts away from what a senior developer of the language
would write. In the owner's Elixir projects this showed up as OOP patterns in
functional code and raw SQL calls that became security risks. The owner does
not yet know Rust well enough to catch this in review, so the knowledge has to
live in rules and tools, not in the owner's head.

Two lessons from the Elixir work drive this design:

1. **Rules a tool enforces work best**, also for weaker models. A rule text
   alone is read and then forgotten; a linter message on the line the agent
   just wrote is acted on.
2. **Architecture**, how a project is built and structured, matters as much as
   line-level style and needs its own rules.

The work proves rules on a real project first, then moves them into
agent-buenzli, the way the Elixir stack was built: rules applied locally in a
project, refined there, moved to buenzli, released, and the projects migrated
to the managed rules.

## 2. Goals, non-goals, anti-goals

**Goals**

- G1. A researched, sourced basis for idiomatic, secure and maintainable Rust,
  including application architecture.
- G2. A Rust rule set and a tool configuration (lint profile, clippy.toml,
  cargo-deny) proven on easy_harvest, then moved into agent-buenzli as the
  `rust` stack.
- G3. Agents get lint findings back while they work, not only in CI.
- G4. easy_harvest rebuilt to follow the rules: code, structure, docs.
- G5. buenzli's documentation approach (docs format 1: index, status lines,
  MADR decision log, lean arc42) introduced in easy_harvest.
- G6. Measurable improvement: a baseline before any change, a bug register
  during the work, a before/after evaluation at the end.

**Non-goals**

- No custom lint engine (dylint) in this round: it needs nightly Rust and is
  hard to set up for adopters.
- No new features in easy_harvest; behaviour stays the same except for bugs
  the register records.
- No clippy baseline ratchet tool for third-party projects in this round
  (noted as follow-up; easy_harvest is cleaned up fully instead).
- No macOS-specific work beyond keeping it compiling.

**Anti-goals** (would make this a failure even if it "works")

- A lint profile so noisy that agents sprinkle `#[must_use]` or `#[expect]`
  mechanically and real findings drown.
- Rules copied wholesale from a source (34k tokens of Microsoft guidelines on
  every edit) instead of scoped, budgeted rule files.
- Exemptions with throwaway reasons that silently grow.
- Behaviour changes hidden in "cleanup" commits.
- A big-bang refactor that cannot be reviewed.

## 3. Constraints and facts found

- easy_harvest: Rust 2024 edition, `rust-version = "1.100"` (since 5991a4e),
  about 22,400 lines, library + binary, GUI on iced 0.14 (Elm architecture:
  state, message, update, view), tokio, reqwest, keyring, self-update via
  `self-replace` with SHA-256 verification. Builds for Linux, Windows
  (cross target `x86_64-pc-windows-gnu`) and macOS.
- Today: zero warnings, default clippy clean, 396 tests green.
  With `pedantic` + `nursery`: roughly 600 findings (counts include lib and
  test targets), dominated by `must_use_candidate` (~230), `doc_markdown`
  (~145), `missing_errors_doc`, `map_unwrap_or`, `option_if_let_else`,
  casts. About 226 `unwrap()`/`expect(` outside test files.
- A warm, incremental `cargo clippy --all-targets` after a one-file change
  takes 2–6 s on this machine.
- **`/docs` and `/.claude` are in `.gitignore`.** Specs, plans and the 2026-06
  review register exist only locally. The docs approach and committed rules
  need both tracked (`.claude/settings.local.json` and worktrees stay ignored).
- **easy_harvest is a public GitHub repo** and updates itself: every
  release from `main` reaches users' machines. Its only workflow,
  `release.yml`, runs on `v*` tags and only runs `cargo test`; there is no
  CI for pushes or pull requests.
- The 2026-06 review register (private) is an existing findings register (40 findings, P1–P3
  severity, fixed/deferred). The new bug register follows its severity scale.
- agent-buenzli 0.5.0 has a mature Elixir stack (rules, Credo checks, baseline
  ratchet, Credo-on-changed-lines hook, setup items), and early Go and Android
  stacks. The Go stack is rough and is not a template. Rust is "planned".
  Work happens in the private evidence repository; branches off its release branch
  (holds the Go stack and the prefix register). Repo rule there: a branch in
  its own worktree, never `git stash`.
- Claude Code with the official `rust-analyzer-lsp` plugin (installed) pushes
  rustc diagnostics after an edit (verified 2026-12-16: arrive 30–40 s later,
  in the next turn). Clippy findings did **not** arrive with a
  `rust-analyzer.toml` `[check] command = "clippy"` (tested live and in a
  fresh session; inconclusive whether the file is read). Language servers do
  not run in cloud sessions.

## 4. Sources (research basis)

Primary, each pinned by version or date when read:

- Microsoft Pragmatic Rust Guidelines (MIT; v2026.6; LLM version
  `agents/all.txt`), including M-STATIC-VERIFICATION (lint profile) and
  M-LINT-OVERRIDE-EXPECT.
- Rust API Guidelines (rust-lang; Apache-2.0/MIT).
- ANSSI Secure Rust guide (Licence Ouverte 2.0) for security.
- Clippy lint list and configuration reference; Cargo lints reference
  (`[lints]`, `[lints.cargo]`, `unused_dependencies` since 1.100).

Inspiration (structure and ideas, not primary rule text):

- Apollo GraphQL rust-best-practices (Apache-2.0; `AGENTS.md`, a review skill).
- leonardomso/rust-skills (MIT; 268 rules, one per file, compiled examples;
  single maintainer).
- Rust Design Patterns book (MPL-2.0) for idioms and anti-patterns.

Architecture, its own strand (the sources above cover it thinly):

- Application structure in Rust: functional core / imperative shell, where I/O
  lives, error types per layer (`thiserror` in libraries, how the binary
  reports), library vs binary split.
- iced's Elm architecture: what belongs in update vs view vs tasks, how state
  grows without god-objects.
- **Cargo workspace crates as enforcement**: a core crate without tokio,
  reqwest or iced cannot do I/O, and the compiler, not a review, holds that
  line. This is the Rust answer to lesson 1 for architecture.

Security focus for easy_harvest: the self-update path (download, checksum,
replace), credential handling (keyring, the API token in memory and logs),
HTTP (TLS, redirects, timeouts), and the supply chain (cargo-deny, the existing
3-day publish-age cooldown).

Licensing: every adopted rule names its source and version; MIT/Apache texts
adapted into buenzli go into its `THIRD-PARTY-NOTICES.md`.

## 5. Approaches considered

**Enforcement**

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| A | Rules + lint config only | quick; agents see clippy only when they run it or CI fails | too weak for lesson 1 |
| B | A + feedback after each edit (own hook, like the Credo hook) | closes the loop; needs Go code in buenzli | **chosen, reuse-first** |
| C | Custom lints (dylint) | can enforce anything; nightly, heavy | rejected |

**Reuse-first** (owner, 2026-12-16): take what the ecosystem offers before
building. Rule text comes from the sources in §4, cut into buenzli's form;
the lint profile starts from Microsoft's; rustc feedback comes free from
`rust-analyzer-lsp`; only the gaps are built.

**Order** (owner, 2026-12-16): local first, like Elixir. Rules live
hand-written in easy_harvest's `.claude/rules/` and `Cargo.toml`/`clippy.toml`,
are refined while easy_harvest is rebuilt, and only then move into buenzli;
easy_harvest then switches to the managed rules (buenzli's `rules-migrate`
skill). This removes the question of how unreleased buenzli rules would reach
the project.

## 6. Design

### 6.0 Baseline (before anything changes)

One committed snapshot, `docs/quality/baseline-2026-12-16.md` (public: counts
only; path the builder's call), with the commands that produced it so it can be rerun:
clippy counts per lint for default, pedantic, nursery and the chosen
restriction lints (lib, bin, tests separately, Linux and Windows targets);
`unwrap`/`expect`/`panic!`/indexing counts outside tests; `#[allow]` count;
test count; file and function size (longest 20); dependency count and
`cargo deny` findings.

### 6.1 Bug register

**Private** (owner, 2026-12-16): the register lives in
the private evidence repository, `evidence/projects/easy_harvest/bug-register.md`, as
buenzli keeps its Elixir project evidence; the public repo must not list
security weaknesses before they are fixed. One row per real bug found by a new rule,
lint, check or research-driven review: id, date, where (file and function),
what goes wrong (observable behaviour), severity (P1–P3 as in
the 2026-06 review register (private)), found by (rule id or lint name), fixed in (commit),
regression test (name). A bug is an observable behaviour defect or a
security weakness; style findings are not bugs and appear only as counts.
Every fix gets a regression test that fails before the fix. At the end, the
evaluation (6.8) reads it.

*Builder's call (2026-12-16):* the 14 deferred findings of the 2026-06 review
and anything else known before this work are not credited to a new rule.
When fixed, they appear in the register as category "known before"; only bugs
nobody had recorded count toward "found by rule/lint". The ~226
`unwrap`/`expect` sites are counts, not bugs; one becomes a bug row only when
a reachable input makes it panic.

### 6.2 Research

Output (private, `evidence/research/` in the private evidence repository): a research document with the candidate rules, each with source,
section, version, and the proposed check (a lint name, a clippy.toml entry, a
cargo-deny setting, or "review"). Strands: code/idioms, errors and panics,
API and types, concurrency/async, security, testing, dependencies/supply
chain, architecture (§4). The candidates are then checked against easy_harvest
(hits, false alarms) before they become rules.

### 6.3 Rules and tool configuration (local, in easy_harvest)

- **Rule files** in `.claude/rules/` with `paths:` frontmatter, in buenzli's
  rule-line grammar (ids, `*(check: …)*`), so the later move is a copy, not a
  rewrite. Provisional prefix `RS-` with sub-prefixes per topic (exact
  prefixes are fixed when they move to buenzli, against
  `core/id-prefixes.txt`). A digest plus an always-loaded code file within
  about 40 lines; the rest scoped by role (tests, `Cargo.toml`, UI, I/O
  modules, specs).
- **Lint profile** in `Cargo.toml` `[lints]`: starts from M-STATIC-VERIFICATION,
  then **each lint decided one by one** against easy_harvest's counts: keep,
  drop (with reason, recorded), or app-only/library-only. The result is a base
  profile plus two variants (application, library). `[lints.cargo]` on.
- **clippy.toml**: `disallowed-methods`/`-types` for buenzli bans with a
  reason and replacement (for example the system clock in domain logic,
  TIME-01/ELX-03 equivalent: "now" is passed in; real-world time reads the
  clock with a reason), `allow-unwrap-in-tests` and friends, thresholds.
- **Exemptions** only as `#[expect(lint, reason = "…")]`
  (`allow_attributes_without_reason`, `allow_attributes`). A count of
  `#[expect]` sites per lint is committed and may not rise in CI (a simple
  script; this replaces the missing clippy baseline for this project).
- **cargo-deny** config (advisories, licenses, bans, sources) and a CI step.
- **CI**: clippy for the Linux and the Windows target (cfg(windows) code is
  otherwise unchecked), `cargo deny check`, the `#[expect]` count check,
  `cargo fmt --check`.

### 6.4 Feedback while the agent works

- rustc diagnostics: `rust-analyzer-lsp`, recommended (already works).
- Clippy findings: a short spike in the plan decides between
  (a) buenzli registering rust-analyzer itself with `check.command = "clippy"`
  in its `initializationOptions` (conflicts with the official plugin: two
  servers for `.rs`), (b) a PostToolUse hook running
  `cargo clippy --message-format=json` filtered to the changed lines, modelled
  on the Credo hook, (c) the same at turn end (Stop hook), which avoids
  per-edit cost and Cargo build-directory lock contention between parallel
  subagents. Criteria: findings arrive in the same or next turn, no lock
  stalls with two parallel agents, works without LSP (cloud), cost per edit.
- Until the buenzli version exists, easy_harvest can run the chosen variant
  as a project-local hook.

### 6.5 Documentation approach in easy_harvest

- Un-ignore `/docs` and `/.claude` (keep `settings.local.json`, worktrees and
  any secrets ignored). Public: the docs, ADRs, architecture, rules, specs and
  plans, and the final evaluation. Private (buenzli `evidence/`): the bug
  register, research notes, and the 2026-06 review files while they list
  open findings (owner, 2026-12-16: public docs, private register; security
  findings are disclosed only once fixed).
- Run buenzli's `docs-migrate` skill (docs format 1): `docs/README.md` index,
  status lines, `docs/decisions/` (MADR), lean `docs/architecture/` (arc42),
  roadmap, history. `buenzli docs check` clean.
- Every significant decision of this work is an ADR: lint profile choices,
  error-handling strategy, crate/module structure, the feedback mechanism.

### 6.6 Rebuild of easy_harvest

- **Branching** (owner, 2026-12-16): one long-lived integration branch
  `rebuild/rust-quality` off `main`; each theme is a short branch merged into
  it after the owner's review; one pull request to `main` at the end, gated by
  the new CI. No release carries rebuild work before that PR.
- **Important bugs** found on the way are fixed on `main` first (small
  branch, regression test) and may ship in an early release; `main` is then
  merged into the integration branch.
- A new CI workflow (push to any branch and pull requests) runs the gates of
  6.3: fmt, clippy Linux and Windows target, tests, cargo-deny, the
  `#[expect]` count.
- Before the final PR: the owner tests the app by hand on Linux and Windows
  (crate split and UI restructure are the risky parts).
- Themes in small branches, one theme each (for example: lint profile + mechanical
  fixes; panics and error handling; casts and numeric safety; module and
  crate structure; UI structure; security of self-update/credentials).
- Every branch: behaviour unchanged except recorded bugs; tests green; zero
  warnings on Linux and Windows; the `#[expect]` count only falls.
- Architecture changes are preceded by an ADR and, for the crate split, a
  short spec.

### 6.7 Move into agent-buenzli

- Branch off its release branch in the private evidence repository, own worktree.
- `stacks/rust/` with rules, modules (application, library, perhaps GUI),
  the lint profile and clippy.toml as templates, `stack.toml` with detection
  (`Cargo.toml`) and setup items; prefixes registered; sources per rule in
  the stack README; changelog draft; THIRD-PARTY-NOTICES.
- The feedback mechanism from 6.4 as buenzli hook if variant (b)/(c) wins.
- easy_harvest switches to managed rules via `rules-migrate` once a release
  or candidate exists. Release stamping stays the owner's call.
- Delivery: non-Mix stacks already receive rules through `buenzli fetch-rules`
  (reads `buenzli.toml`, `--init`, `--check`); the Rust stack plugs into it
  like Go (stack registration, Cargo detector, rule-id prefixes in
  `core/id-prefixes.txt` and `core/go/ruleids`). This is a task of 6.7, not a
  new mechanism.
- *Builder's call:* the stack branch off its release branch; which release
  number carries Rust (after Go in 0.6.0, order against Android/PHP open per
  the roadmap) is decided by the owner at stamping and only moves the
  changelog entry.

### 6.8 Evaluation

`docs/quality/evaluation.md`: baseline vs end numbers, bug register summary
(bugs per rule/lint, severity), rules that produced only noise (candidates to
drop), what moved into buenzli and what stayed project-specific.

## 7. Phasing

1. Baseline (6.0), un-ignore docs, register skeleton (6.1).
2. Research (6.2).
3. First slice: lint profile + rule files + clippy.toml + cargo-deny + CI
   (6.3), docs approach (6.5). Owner checkpoint.
4. Feedback spike and local hook (6.4).
5. Rebuild branches (6.6), each with owner review; architecture last, after
   its ADRs.
6. Move into buenzli (6.7), migrate easy_harvest to managed rules.
7. Evaluation (6.8).

## 8. Decided by the owner

- Reuse the ecosystem first; build only gaps.
- Local first in easy_harvest, then buenzli, then migrate back.
- easy_harvest is rebuilt, not only used as a test bed.
- Research first, focus on secure and maintainable code.
- buenzli docs approach (ADRs etc.) introduced in easy_harvest.
- Bugs found are tracked to show improvement; the register is private, the
  docs public.
- One integration branch, one PR at the end; important bugs ship early from
  `main`.
- Apollo and leonardomso/rust-skills as inspiration.
- `rust-version = "1.100"`.

## 9. Left to the builder

- File names and exact layout under `docs/quality/`.
- Rule file split and globs, within the ~40-line always-loaded budget.
- Branch names and the theme order of rebuild branches (architecture last).
- The script for the `#[expect]` count.
- Which feedback variant, by the criteria in 6.4.
