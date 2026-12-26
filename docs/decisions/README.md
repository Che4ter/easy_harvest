> **Status (2026-12-26):** current — the decision log index (MADR, https://adr.github.io/madr/).

# Decisions

One record per decision, `NNNN-<slug>.md`, in the MADR 4.0.0 form. Numbers are unique, monotonic and never reused; gaps are allowed, and a withdrawn record stays with `status: rejected`. A number is final when it lands on the main branch. A changed decision gets a new record and the old one stays with `status: superseded by ADR-NNNN`, or `accepted; partly superseded by ADR-NNNN (<what>)` when only part of it changed; a clarification that keeps the decision is an `## Amendment (<date>, <who>)` section in the record. Reviewers read this index before reporting a finding: a finding that contradicts a record is not a finding unless it gives a "revisit if" reason.

| ADR | Title | Category | Status | Date |
|---|---|---|---|---|
| [ADR-0001](0001-adopt-docs-format-1.md) | Adopt the agent-buenzli docs format 1 | process | accepted | 2026-12-16 |
| [ADR-0002](0002-lint-profile.md) | Lint profile for easy_harvest | quality | proposed | 2026-12-16 |
| [ADR-0003](0003-agent-lint-feedback.md) | Clippy findings reach the coding agent through a PostToolUse hook | process | proposed | 2026-12-16 |
| [ADR-0004](0004-error-handling.md) | Error handling per layer | quality | accepted | 2026-12-16 |
| [ADR-0005](0005-time-handling.md) | Time handling: jiff behind a facade, injected clock | architecture | accepted | 2026-12-16 |
| [ADR-0006](0006-crate-structure.md) | Crate structure: five library crates and the app package | architecture | accepted | 2026-12-17 |
| [ADR-0007](0007-pensum-history.md) | The pensum is a history by date in a file of its own | data | accepted; partly superseded by ADR-0008 (the computed carryover in the file, amendments 2 and 3) | 2026-12-23 |
| [ADR-0008](0008-shared-files-hold-facts.md) | Shared files hold facts, every computer calculates what a year starts with | data | proposed | 2026-12-26 |

**Category legend**: `architecture`, `security`, `testing`, `process`, `data`, `ops`, `quality`.
