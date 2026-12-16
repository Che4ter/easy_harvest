> **Status (2026-12-16):** current — the forward plan of easy_harvest: the Rust quality rebuild.

# Roadmap

The rebuild is described in [the design](superpowers/specs/2026-12-16-rust-quality-design.md).
Behaviour of the app does not change while it runs; a bug found is fixed on `main`
when it is important.

| Item | Status | What |
|---|---|---|
| Plan 1: foundation | in progress | [plan](superpowers/plans/2026-12-16-rust-quality-foundation.md): baseline, docs approach, research, lint profile, rule files, dependency checks, CI |
| Owner checkpoint | planned | review of plan 1 before the next plans |
| Plan 2: feedback | planned | the feedback loop from lints and checks back to the agent, as a spike and a local hook |
| Plan 3: rebuild branches | planned | one branch per theme, each reviewed by the owner; architecture last, after its decisions |
| Plan 4: move to buenzli | planned | the rules move into agent-buenzli, easy_harvest migrates to managed rules, then evaluation |
