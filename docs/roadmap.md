> **Status (2026-12-17):** current — the forward plan of easy_harvest: the Rust quality rebuild.

# Roadmap

The rebuild is described in [the design](superpowers/specs/2026-12-16-rust-quality-design.md).
Behaviour of the app does not change while it runs; a bug found is fixed on `main`
when it is important.

| Item | Status | What |
|---|---|---|
| Plan 1: foundation | done | [plan](superpowers/plans/2026-12-16-rust-quality-foundation.md): baseline, docs approach, research, lint profile, rule files, dependency checks, CI |
| Owner checkpoints | checkpoint 1 done; checkpoint 2 awaits review | [checkpoint 1](quality/checkpoint-1.md) after plan 1, [checkpoint 2](quality/checkpoint-2.md) after the rebuild themes and the crate split |
| Feedback (ADR-0003) | decided, hook in place | [ADR-0003](decisions/0003-agent-lint-feedback.md): clippy findings reach the agent through a PostToolUse hook (`.claude/hooks/clippy-feedback.sh`); remaining: owner acceptance of the ADR |
| Plan 2: rebuild branches | themes done, at checkpoint 2 | [plan 2 of the rebuild](superpowers/plans/2026-12-16-rust-quality-plan-2-rebuild.md): one branch per theme, each reviewed by the owner; architecture last, after its decisions |
| Plan 3: move to buenzli | planned | the rules move into agent-buenzli, easy_harvest migrates to managed rules, then evaluation |
