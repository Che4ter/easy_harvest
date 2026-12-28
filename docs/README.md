> **Status (2026-12-26):** current — the docs index, docs format 1. Playbook: [agent-buenzli](https://github.com/Che4ter/agent-buenzli) docs format 1 (release 0.5.0).

# Documentation

Every current document is listed here with its Diátaxis type
(https://diataxis.fr/). Read the current ones; history is for archaeology. The
[README](../README.md) and [SECURITY.md](../SECURITY.md) are in the repository root.

## Current

| Document | Type | Audience | Covers |
|---|---|---|---|
| [usage.md](usage.md) | how-to | users | updates, data folder, pensum, vacation days, carryover, bookings, team lead mode |
| [it.md](it.md) | reference | IT departments | rollout, updates off, addresses, proxy, certificates, release files, paths |
| [uninstall.md](uninstall.md) | how-to | users, IT departments | removing the app, with or without the records |
| [development.md](development.md) | how-to | developers | building, cross-compiling, releasing |
| [roadmap.md](roadmap.md) | record | everyone | what is done, what waits for a release, what is planned |
| [decisions/README.md](decisions/README.md) | record | everyone, reviewers first | decision log (MADR) |
| [architecture/README.md](architecture/README.md) | explanation | developers, agents | lean arc42 map |
| [architecture/overview.md](architecture/overview.md) | explanation | developers, agents | goals, constraints, context |
| [architecture/building-blocks.md](architecture/building-blocks.md) | explanation | developers, agents | codemap of `src/`, target crates, architecture invariants |
| [architecture/runtime.md](architecture/runtime.md) | explanation | developers, agents | startup, the facts, past years, schema version, booking, self-update |
| [decisions/0002-lint-profile.md](decisions/0002-lint-profile.md) | record | everyone, reviewers first | ADR-0002: lint profile and rebuild themes |
| [decisions/0003-agent-lint-feedback.md](decisions/0003-agent-lint-feedback.md) | record | everyone, reviewers first | ADR-0003: clippy findings reach the agent through a hook |
| [decisions/0004-error-handling.md](decisions/0004-error-handling.md) | record | everyone, reviewers first | ADR-0004: error types per layer, reporting, logging |
| [decisions/0005-time-handling.md](decisions/0005-time-handling.md) | record | everyone, reviewers first | ADR-0005: jiff behind a time facade, injected clock |
| [decisions/0006-crate-structure.md](decisions/0006-crate-structure.md) | record | everyone, reviewers first | ADR-0006: crate structure (accepted) |
| [decisions/0007-pensum-history.md](decisions/0007-pensum-history.md) | record | everyone, reviewers first | ADR-0007: the pensum history and its file |
| [decisions/0008-shared-files-hold-facts.md](decisions/0008-shared-files-hold-facts.md) | record | everyone, reviewers first | ADR-0008: shared files hold facts, every computer calculates |
| [quality/baseline-2026-12-16.md](quality/baseline-2026-12-16.md) | record | developers | quality baseline before the rebuild |
| [quality/checkpoint-1.md](quality/checkpoint-1.md) | record | developers, owner | plan 1 checkpoint: numbers against the baseline, decisions, open questions |
| [quality/checkpoint-1-measurements.md](quality/checkpoint-1-measurements.md) | record | developers | generated measurements for checkpoint 1 |
| [quality/checkpoint-2.md](quality/checkpoint-2.md) | record | developers, owner | plan 2 checkpoint: numbers against the baseline and checkpoint 1, themes, open questions |
| [quality/checkpoint-2-measurements.md](quality/checkpoint-2-measurements.md) | record | developers | generated measurements for checkpoint 2 |
| [superpowers/specs/2026-12-16-rust-quality-design.md](superpowers/specs/2026-12-16-rust-quality-design.md) | record | developers | design of the Rust quality rebuild |
| [superpowers/specs/2026-12-16-midnight-split-design.md](superpowers/specs/2026-12-16-midnight-split-design.md) | record | developers | design of the midnight split |
| [superpowers/specs/2026-12-17-crate-split-design.md](superpowers/specs/2026-12-17-crate-split-design.md) | record | developers | design of the crate split (ADR-0006) |
| [superpowers/specs/2026-12-17-test-channel-design.md](superpowers/specs/2026-12-17-test-channel-design.md) | record | developers | design of the test versions |
| [superpowers/specs/2026-12-22-pensum-history-design.md](superpowers/specs/2026-12-22-pensum-history-design.md) | record | developers | design of the pensum history and of half vacation days (ADR-0007) |
| [superpowers/specs/2026-12-23-extra-vacation-design.md](superpowers/specs/2026-12-23-extra-vacation-design.md) | record | developers | design of the list of extra vacation days (ADR-0007, amendment 1) |
| [superpowers/specs/2026-12-23-setup-flow-design.md](superpowers/specs/2026-12-23-setup-flow-design.md) | record | developers | design of the first-time setup and of the question about the start day |
| [superpowers/specs/2026-12-26-carryover-from-facts-design.md](superpowers/specs/2026-12-26-carryover-from-facts-design.md) | record | developers | design of `employment.json` and of the calculated carryover (ADR-0008) |
| [superpowers/specs/2026-12-27-conflict-copy-warning-design.md](superpowers/specs/2026-12-27-conflict-copy-warning-design.md) | record | developers | design of the warning about conflict copies of a sync program |
| [superpowers/plans/2026-12-28-booking-faults.md](superpowers/plans/2026-12-28-booking-faults.md) | record | developers | plan: faults around bookings, budgets and limits |
| [superpowers/specs/2026-08-18-team-lead-view-design.md](superpowers/specs/2026-08-18-team-lead-view-design.md) | record | developers | team lead view |
| [superpowers/specs/2026-10-05-unsubmitted-weeks-warning-design.md](superpowers/specs/2026-10-05-unsubmitted-weeks-warning-design.md) | record | developers | unsubmitted-weeks warning |

## History

Older specs and plans (each has a `history` status line):
[keyring v4 spec](superpowers/specs/2026-06-27-keyring-v4-upgrade-design.md),
[impersonation plan](superpowers/plans/2026-08-18-impersonation.md),
[team lead roster plan](superpowers/plans/2026-08-18-team-lead-roster.md),
[unsubmitted-weeks plan](superpowers/plans/2026-10-05-unsubmitted-weeks-warning.md),
[rebuild plan 1](superpowers/plans/2026-12-16-rust-quality-foundation.md),
[rebuild plan 2](superpowers/plans/2026-12-16-rust-quality-plan-2-rebuild.md),
[midnight split plan](superpowers/plans/2026-12-17-midnight-split.md),
[test versions plan](superpowers/plans/2026-12-17-test-channel.md),
[pensum history plan](superpowers/plans/2026-12-22-pensum-history.md),
[extra vacation days plan](superpowers/plans/2026-12-23-extra-vacation.md),
[first-time setup plan](superpowers/plans/2026-12-23-setup-flow.md).
Nothing was moved.

## Upkeep

- Every document starts with `> **Status (YYYY-MM-DD):** current — <one line>` or `> **Status (YYYY-MM-DD):** history — <one line>`; the date is the day the text was last checked true. Decision records `decisions/NNNN-*.md` are exempt: their front matter carries the status.
- Adding, moving or retiring a current document updates this index in the same change.
- The last task of every plan updates the docs it touched.
