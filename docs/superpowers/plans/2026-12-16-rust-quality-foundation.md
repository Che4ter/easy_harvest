> **Status (2026-12-16):** current — plan 1 of the Rust quality rebuild: foundation (in progress)

# Rust quality, plan 1: foundation — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Everything the rebuild stands on: tracked docs in buenzli format, a measured baseline, the private bug register, the research, a first lint profile with rules and clippy.toml, a CI that gates every push, and a decision on how agents get clippy findings while they work. Ends at the owner checkpoint (spec §7, step 3/4).

**Architecture:** Two repos. easy_harvest: integration branch `rebuild/rust-quality` off `main`; this plan's work on `rebuild/foundation` off it, in worktree `.worktrees/foundation`. agent-buenzli-private: branch `rust-stack/r1` off `origin/release/0.6.0`, own worktree (repo rule: a branch in its own worktree, never `git stash`); it holds the private evidence (bug register, research).

**Tech Stack:** Rust 1.100 (edition 2024), clippy, rustfmt, cargo-deny, GitHub Actions, rust-analyzer, buenzli 0.5.0 (`docs-migrate` skill, `buenzli docs check`).

**Spec:** `docs/superpowers/specs/2026-12-16-rust-quality-design.md` (approved by the owner 2026-12-16). Read it first; section numbers below refer to it.

**Later plans** (written after the checkpoint, from this plan's results): plan 2 rebuild themes (§6.6), plan 3 move into buenzli (§6.7), plan 4 evaluation (§6.8).

## Global Constraints

- `cargo build --all-targets` and `cargo clippy --all-targets` produce **zero warnings**, on `x86_64-unknown-linux-gnu` and `--target x86_64-pc-windows-gnu`, after every commit. A lint enters `[lints]` only in the commit that makes it clean.
- `rust-version = "1.100"`, edition 2024; no toolchain change.
- Behaviour of the app does not change in this plan. A bug found is recorded (Task 2's register) and fixed only on `main` if the owner calls it important (§6.6), never silently in a config commit.
- Public repo: nothing that lists an unfixed security weakness or an open review finding is committed to easy_harvest. Those go to `agent-buenzli-private/evidence/projects/easy_harvest/`.
- Never commit `.claude/settings.local.json`, `api.txt`, `*.token`, `.tokensave`, `.serena`, `.worktrees`, `target`, `export`.
- Commits are GPG-signed (smartcard). If signing fails, stop and ask the owner to run the commit (`! git commit …`); never disable signing. No `Co-Authored-By` trailer.
- Never push, never merge into `main`; merging `rebuild/foundation` into `rebuild/rust-quality` happens after the owner's checkpoint review.
- Every rule line follows buenzli's grammar: `agent-buenzli-private/core/templates/rule-file-template.md`.

## Review Focus

1. **Un-ignoring `/.claude` commits a secret or local file** (`settings.local.json`, worktrees). Expected: only `.claude/rules/**` and an explicit allowlist are tracked. Test in Task 1 Step 3.
2. **The `#[expect]` budget test misses forms**: multi-line attributes, several lints in one attribute, `#![expect(...)]` inner attributes, `cfg_attr(..., expect(...))`. Expected: each lint in each form is counted once per occurrence. Tests in Task 6.
3. **Baseline counts double** (lib and test targets both report the same site). Expected: counts are deduplicated by (lint, file, line, column). Test in Task 2 Step 2.
4. **`cfg(windows)` code is linted only on Linux**. Expected: every lint gate runs for both targets, locally (`scripts/quality-gate.sh`) and in CI. Task 6.
5. **cargo-deny rejects today's dependency tree** (licenses like `Unicode-3.0`, `Zlib`, `MPL-2.0`; duplicate crates from iced/windows) and the CI is red from day one. Expected: config derived from the current tree, every allowance with a comment; `cargo deny check` green. Task 6.

---

### Task 1: Branches, worktrees, tracked docs

**Files:**
- Modify: `.gitignore`
- Move (private): `docs/reviews/*` → `~/SourceCode/agent-buenzli-private/evidence/projects/easy_harvest/reviews/`
- Track: `docs/superpowers/specs/*.md`, `docs/superpowers/plans/*.md` (after the screen in Step 2)

**Interfaces:**
- Produces: worktree `.worktrees/foundation` on `rebuild/foundation`; buenzli worktree `~/SourceCode/agent-buenzli-private/.worktrees/rust-stack-r1` on `rust-stack/r1` (check the repo's CLAUDE.md for its worktree location convention first and use that instead if it names one).

- [ ] **Step 1:** In easy_harvest: `git branch rebuild/rust-quality main && git worktree add .worktrees/foundation -b rebuild/foundation rebuild/rust-quality`. In agent-buenzli-private: `git fetch && git worktree add <location> -b rust-stack/r1 origin/release/0.6.0`. Copy the spec and this plan (both currently untracked under ignored `docs/`) into the foundation worktree.
- [ ] **Step 2: Screen docs before tracking.** For each file in `docs/superpowers/{specs,plans}/` and `docs/reviews/`: does it list an unfixed finding or a security weakness? Known hits by grep (`deferred|P3|security`): the 2026-06 review spec/plans, `2026-06-26-p3-fixes.md`, `2026-08-18-team-lead-*`, `2026-10-05-*`. Read each hit; files with open findings move to `evidence/projects/easy_harvest/` in the buenzli worktree (keep the relative path), others stay. All of `docs/reviews/` moves. Write the list of moved files and why into `evidence/projects/easy_harvest/README.md` (status line format of buenzli docs).
- [ ] **Step 3: `.gitignore`.** Replace `/.claude` and `/docs` with:
  ```gitignore
  /.claude/*
  !/.claude/rules/
  !/.claude/settings.json
  ```
  `.claude/settings.json` holds the project-scope plugin enablement the owner set (`enabledPlugins` for `agent-buenzli@agent-buenzli`); add `extraKnownMarketplaces` for `agent-buenzli` (URL `https://github.com/Che4ter/agent-buenzli.git`) and `rust-analyzer-lsp@claude-plugins-official` to `enabledPlugins` so a clone gets both offered. Check that it holds no permissions, paths or other local settings before committing.
  Verify: `git status --porcelain --ignored .claude` shows `settings.local.json` and `worktrees/` as ignored (`!!`), and `git check-ignore -v .claude/rules/x.md .claude/settings.json` prints nothing.
- [ ] **Step 4:** Commit in easy_harvest (`docs: track docs and rules, private review files moved out`), commit in buenzli worktree (`evidence: easy_harvest project folder, review files`).

### Task 2: Baseline and bug register

**Files:**
- Create: `scripts/quality-baseline.sh`
- Create: `docs/quality/baseline-2026-12-16.md` (generated)
- Create (buenzli worktree): `evidence/projects/easy_harvest/bug-register.md`

**Interfaces:**
- Produces: `scripts/quality-baseline.sh [--target <triple>]` → Markdown on stdout; reused for the end evaluation (plan 4), so its sections are stable: `## Clippy by lint`, `## Panic sites`, `## Lint overrides`, `## Tests`, `## Size`, `## Dependencies`.

- [ ] **Step 1:** Script measures, for host and `x86_64-pc-windows-gnu`: `cargo clippy --all-targets --message-format=json -- -W clippy::pedantic -W clippy::nursery -W clippy::cargo -W <the restriction lints of Microsoft M-STATIC-VERIFICATION>` (list fetched from https://microsoft.github.io/rust-guidelines/guidelines/universal/index.html, version noted in the output header); outside `tests/`, `*/tests.rs` and `#[cfg(test)]` modules: counts of `.unwrap()`, `.expect(`, `panic!`, `unreachable!`, `todo!`, `unimplemented!` (slice indexing is measured by clippy's `indexing_slicing`, not by grep); `#[allow(` and `#[expect(` counts; `cargo test -- --list` test count; the 20 largest files and (via clippy `too_many_lines` with threshold 1) the 20 longest functions; `cargo tree -e normal --prefix none | sort -u | wc -l`; `cargo deny check` summary if installed, else "not installed".
- [ ] **Step 2:** Dedupe clippy findings by `(code, file_name, line_start, column_start)` from the primary span (Review Focus 3). Check: running the script twice gives identical output; the `must_use_candidate` count is about half the raw 234 (it was double-counted lib+test).
- [ ] **Step 3:** Run it on the unchanged code of `rebuild/foundation` (before Task 5), write `docs/quality/baseline-2026-12-16.md` with the commit sha and toolchain in its header and buenzli status line `> **Status (2026-12-16, <sha>):** current — baseline before the rebuild`.
- [ ] **Step 4:** Bug register, buenzli format status line, then a table: `| ID | Date | Where | What goes wrong | Severity | Found by | Category | Fixed in | Regression test |`. Category is `found by rule/lint` or `known before` (§6.1). Severity P1–P3 as defined in the 2026-06 review register (private). Pre-fill the 14 deferred findings of the 2026-06 review as `known before`, unfixed.
- [ ] **Step 5:** Commit both repos.

### Task 3: Documentation approach (`docs-migrate`)

**Files:** created by the skill: `docs/README.md`, `docs/decisions/README.md`, `docs/architecture/`, `docs/roadmap.md`, status lines on tracked docs.

**Interfaces:**
- Produces: `docs/decisions/NNNN-*.md` MADR numbering that Tasks 5 and 7 use: `0001` is the record of adopting docs format 1 (if the skill writes one), then lint profile, then feedback mechanism.

- [ ] **Step 1:** The owner enabled the `agent-buenzli` plugin with `--scope project` before this plan started (check: `claude plugin list` shows it enabled). Run the `docs-migrate` skill in the foundation worktree. It works on its own branch and commits; merge its branch into `rebuild/foundation`.
- [ ] **Step 2:** `docs/architecture/` gets a lean arc42 of today's easy_harvest (context, building blocks: `app`, `ui`, `state`, `harvest` client, `stats`, self-update; runtime view of a booking and of the update) — describes, does not judge; the research (Task 4) judges.
- [ ] **Step 3:** Verify: `buenzli docs check --root .` exits 0.
- [ ] **Step 4:** Commit.

### Task 4: Research

**Files:**
- Create (buenzli worktree): `evidence/research/rust-stack-2026-12-16.md`

Run as three parallel research agents (one per strand), merged by the controller into the one file. Each agent gets the spec §4 sources and returns candidates in this table, one row per candidate:

`| Cand. | Strand | Rule (one checkable sentence, with API names) | Prevents | Source (URL, section, version/date read) | Check (clippy lint / clippy.toml key / cargo-deny / rustfmt / test / review) | easy_harvest hits | False alarms seen | Verdict (adopt / adapt / drop + why) |`

- [ ] **Step 1: Strand A, code:** idioms, naming, API and types, errors and panics (incl. `thiserror` for library errors, how the binary reports), async/tokio, tests, dependencies and supply chain. Primary: Microsoft Pragmatic Rust Guidelines (`agents/all.txt`), Rust API Guidelines, clippy docs, Cargo lints. Inspiration: Apollo rust-best-practices, leonardomso/rust-skills, Rust Design Patterns.
- [ ] **Step 2: Strand B, security:** ANSSI Secure Rust, Microsoft (unsafe, FFI), plus easy_harvest's surfaces: self-update (`src/` self-update module, `self-replace`, `sha2`), keyring and the API token (logs, Debug impls, memory), reqwest (TLS, redirects, timeouts), file writes, `windows-sys`/`winreg` calls. Security weaknesses found go straight into the private bug register (Task 2), not into the research table text.
- [ ] **Step 3: Strand C, architecture:** functional core / imperative shell in Rust apps; I/O placement; error types per layer; lib/bin split; iced 0.14 Elm architecture (state growth, `Task`, message enums, view functions); Cargo workspace crates as compile-time boundaries. Output additionally: a sketch of a target structure for easy_harvest (crates/modules, what moves where), clearly marked as proposal for an ADR.
- [ ] **Step 4:** Controller merges, removes duplicates, and fills "easy_harvest hits" with `rg`/clippy counts for every candidate with a check. Status line `current — research for the rust stack, read 2026-12-16`.
- [ ] **Step 5:** Commit in the buenzli worktree.

### Task 5: Lint profile, clippy.toml, rule files

**Files:**
- Modify: `Cargo.toml` (`[lints.rust]`, `[lints.clippy]`, `[lints.cargo]`)
- Create: `clippy.toml`
- Create: `.claude/rules/rust-digest.md`, `.claude/rules/rust-code.md`, and further `rust-*.md` per topic as the research yields (errors, security, testing, ui, deps, design)
- Create: `docs/decisions/NNNN-lint-profile.md`
- Modify: source files touched by mechanical fixes

**Interfaces:**
- Consumes: Task 4's table (verdicts and checks), Task 2's baseline counts.
- Produces: the lint decision table in the ADR: `| Lint | Group | Baseline count | Decision (now / rebuild theme <name> / drop) | Reason |`. Plan 2 takes every "rebuild theme" row as its work list.

- [ ] **Step 1: Decide every lint.** Start set: Microsoft M-STATIC-VERIFICATION (groups `cargo`, `complexity`, `correctness`, `pedantic`, `perf`, `style`, `suspicious` at `warn` with `priority = -1`, plus its restriction lints) and the research's adopted checks. For each lint with a baseline count: `now` if `cargo clippy --fix` or ≤ ~10 hand edits make it clean without behaviour change; `rebuild theme <name>` if it needs real work (expected: `unwrap_used`/`expect_used`, casts, `too_many_lines`, `missing_errors_doc`); `drop` with a reason if it is noise for an application (candidates: `must_use_candidate`, `doc_markdown` — decide on the measured sites, not on this list). Write the ADR.
- [ ] **Step 2: Apply the `now` lints.** Add them to `[lints]`, run `cargo clippy --fix --allow-dirty --all-targets` for both targets, hand-fix the rest. Lints with decision `rebuild theme` are **not** in `[lints]` yet (zero-warnings constraint). Always on from now: `allow_attributes_without_reason = "deny"`, `allow_attributes = "deny"` (convert the 3 files with `#[allow` to `#[expect(..., reason = "...")]`), `[lints.cargo] unused_dependencies = "warn"`.
- [ ] **Step 3: clippy.toml.** `allow-unwrap-in-tests = true`, `allow-expect-in-tests = true`, `allow-panic-in-tests = true`; `disallowed-methods` with `reason` (and `replacement` where clippy supports it) for the research's bans; the clock rule (TIME-01 equivalent): `chrono::Local::now`, `chrono::Utc::now`, `std::time::SystemTime::now` are disallowed in domain modules — count today's call sites first; if they are many, the ban is a rebuild theme, not `now` (Step 1 rule applies).
- [ ] **Step 4: Rule files.** From the adopted/adapted rows: digest + `rust-code.md` loaded on `**/*.rs` together ≤ 40 non-blank lines; other files scoped by `paths:` (`src/ui/**` for UI rules, `tests/**` and `**/tests.rs` for tests, `Cargo.toml`/`Cargo.lock`/`deny.toml`/`clippy.toml` for deps, `docs/**/specs/*.md` and `docs/**/plans/*.md` for design). Provisional prefixes `RS-`, `RSERR-`, `RSSEC-`, `RSTEST-`, `RSDEP-`, `RSDESIGN-`, `RSUI-`; each line ends in its check from the ADR. First line of each file: header comment saying "hand-written, moves to agent-buenzli stacks/rust (plan 3)".
- [ ] **Step 5: Verify.** Zero warnings, both targets: `cargo clippy --all-targets` and `cargo clippy --all-targets --target x86_64-pc-windows-gnu`; `cargo test` green (396 tests today; count must not fall); `git diff --stat` reviewed for any non-mechanical change, which must be explained in the commit message.
- [ ] **Step 6:** Commit per sub-step (lints+fixes, clippy.toml, rules, ADR) so a reviewer can reject one.

### Task 6: Gates — expect budget, cargo-deny, rustfmt, CI

**Files:**
- Create: `tests/expect_budget.rs`, `expect-budget.txt`
- Create: `deny.toml`
- Create: `scripts/quality-gate.sh`
- Create: `.github/workflows/ci.yml`

**Interfaces:**
- Produces: `expect-budget.txt`, one line per lint: `<lint path> <max count>` (e.g. `clippy::too_many_lines 4`), sorted; the integration test is the CI gate and the ratchet plan 2 lowers.

- [ ] **Step 1: Failing tests** in `tests/expect_budget.rs` for the counter `fn count_expects(src: &str) -> BTreeMap<String, usize>` (private to the test file): `#[expect(clippy::a, reason = "x")]` → `{clippy::a: 1}`; `#[expect(clippy::a, clippy::b, reason = "x")]` → both 1; a multi-line attribute spanning 3 lines → counted; `#![expect(clippy::a, reason = "x")]` → counted; `#[cfg_attr(test, expect(clippy::a, reason = "x"))]` → counted; `// #[expect(clippy::a)]` in a comment → not counted; `"#[expect(clippy::a)]"` in a string → not counted.
- [ ] **Step 2:** Run `cargo test --test expect_budget` → FAIL (function missing).
- [ ] **Step 3:** Implement the counter (token-level scan without new dependencies: skip comments and string literals, find `expect(` after `#[`/`#![`/`cfg_attr(…,`), and the gate test `expect_budget_holds`: walk `src/` and `tests/`, compare with `expect-budget.txt`; fail on a lint over budget (message names lint, count, budget, files) **and** on a lint under budget ("lower the budget in expect-budget.txt to N" — the ratchet).
- [ ] **Step 4:** Run → PASS; generate `expect-budget.txt` from today's counts.
- [ ] **Step 5: cargo-deny.** `cargo install --locked cargo-deny` (owner's machine; the 3-day cooldown does not apply to `cargo install`, so pin the version that is ≥ 3 days old). `deny.toml` from `cargo deny init`, then: `[advisories]` default (deny), `[licenses] allow` = exactly the licenses in today's tree, each line commented with the crates needing it; `[bans] multiple-versions = "warn"`; `[sources] unknown-registry = "deny"`, `unknown-git = "deny"`. Verify `cargo deny check` exits 0. A real advisory found → bug register row, not an ignore.
- [ ] **Step 6: `scripts/quality-gate.sh`** runs in order and stops on the first failure: `cargo fmt --check`; `cargo clippy --all-targets -- -D warnings`; same with `--target x86_64-pc-windows-gnu`; `cargo test`; `cargo deny check`. Verify it exits 0.
- [ ] **Step 7: CI** `.github/workflows/ci.yml` on `push` (all branches) and `pull_request`: job `linux` (ubuntu, the gate script minus the Windows clippy line), job `windows` (windows-latest: `cargo clippy --all-targets -- -D warnings`, `cargo test`), job `deny` (`EmbarkStudios/cargo-deny-action`). Actions pinned by full commit sha with a version comment, like `release.yml`; the Linux job installs the GTK/appindicator packages `release.yml` installs. Validate locally with `actionlint` if installed; the first real run happens when the owner pushes the branch.
- [ ] **Step 8:** Commit (test + budget; deny; gate script; CI — four commits).

### Task 7: Feedback spike — clippy findings while the agent works

**Files:**
- Create: `docs/decisions/NNNN-agent-lint-feedback.md`
- Create (if the chosen variant needs it): `.claude/hooks/clippy-feedback.sh` and the hook entry in `.claude/settings.json` (tracked: add `!/.claude/hooks/` to `.gitignore`; `settings.json` is tracked since Task 1)

Variants (spec §6.4): (a) a locally registered rust-analyzer LSP with `initializationOptions` `{"check": {"command": "clippy"}}` (a test plugin in a temp marketplace; the official `rust-analyzer-lsp` disabled during the test); (b) PostToolUse hook on `Edit|Write|MultiEdit` of `*.rs`: `cargo clippy --all-targets --message-format=json`, findings filtered to the edited file and the lines the edit touched, returned as `additionalContext`; (c) the same as a Stop hook over all files changed in the turn.

- [ ] **Step 1:** For each variant, in a throwaway clone (`git clone` into the scratchpad), with a fresh Claude Code session: introduce `if v.len() == 0 {}` (clippy `len_zero`) and record whether the finding reaches the agent, after how long, and in which turn.
- [ ] **Step 2:** Two parallel subagents editing different files in the same clone: record Cargo lock waits ("Blocking waiting for file lock") and total delay for (b) and (c).
- [ ] **Step 3:** Decide by the spec criteria (same or next turn; no lock stalls; works without LSP; cost per edit) and write the ADR with the measurements.
- [ ] **Step 4:** If (b) or (c) wins: implement the hook for easy_harvest. Test cases (shell, `scripts/test-clippy-feedback.sh` with fixture payloads): a payload editing a `.rs` line with a `len_zero` finding → output contains `len_zero`; a payload editing a different line of the same file → no finding reported; a non-`.rs` edit → no clippy run (exit 0, empty output); clippy failing to compile → advisory message, exit 0 (fail open). If (a) wins: document the plugin setup in the ADR and `docs/README.md`.
- [ ] **Step 5:** Commit.

### Task 8: Owner checkpoint

- [ ] **Step 1:** Run `scripts/quality-gate.sh` and `scripts/quality-baseline.sh`; write `docs/quality/checkpoint-1.md`: what changed against the baseline (numbers), the lint decision table summary, the rule files and their line budget, the feedback decision, bug register summary (counts only; public), open questions for plan 2.
- [ ] **Step 2:** Hand the owner: the checkpoint file, the ADRs, the research file path (private), the bug register path (private). Ask for review of `rebuild/foundation`, then the merge into `rebuild/rust-quality` and a push of both branches (owner's action, GPG + push).
- [ ] **Step 3:** After approval: write plan 2 (rebuild themes from the ADR's "rebuild theme" rows plus the architecture ADR from Task 4 Strand C).
