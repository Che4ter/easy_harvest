---
status: accepted
date: 2026-12-16
decision-makers: owner
category: process
accepted-risk: false
---

# Adopt the agent-buenzli docs format 1 for easy_harvest

## Context and Problem Statement

easy_harvest had specs and plans under `docs/superpowers/` and a quality
baseline, but no docs index, no decision log and no status lines. The Rust
quality rebuild ([design](../superpowers/specs/2026-12-16-rust-quality-design.md), section 6.5) introduces the agent-buenzli docs approach here first.

## Decision Drivers

* Decisions of the rebuild (lint profile, feedback mechanism) need a numbered, durable record.
* Readers need to tell current documents from history.

## Considered Options

* not recorded at the time

## Decision Outcome

Chosen option: "adopt docs format 1", as ruled by the owner in the approved design. Steps run by the migration: status lines (step 1), indexes and the architecture pages (step 4), this record and the `buenzli.toml` answer (step 7). There were no decision records or product log to convert, so steps 2, 3 and 5 did not apply. Specs and plans got status lines in step 1; the specs stay with the separate spec-format choice. `buenzli docs check` runs in CI (job `docs` in `.github/workflows/ci.yml`, step 6), with the released binary pinned by version and SHA-256.

### Consequences

* Good, because every current document is indexed and carries a dated status line.
* Bad, because the index and status lines need upkeep with each change.

### Confirmation

`buenzli docs check --root .` exits 0.

## More Information

Sources: [design](../superpowers/specs/2026-12-16-rust-quality-design.md), [plan 1](../superpowers/plans/2026-12-16-rust-quality-foundation.md).
Owner list: empty.
