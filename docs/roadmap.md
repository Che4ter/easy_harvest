> **Status (2026-12-23):** current — the forward plan of easy_harvest: what is done, what waits for a release and what is planned.

# Roadmap

## Done and released

Released with v1.13.0 (2026-12-17).

| Item | What |
|---|---|
| Rust quality rebuild | [design](superpowers/specs/2026-12-16-rust-quality-design.md): [plan 1, foundation](superpowers/plans/2026-12-16-rust-quality-foundation.md) with [checkpoint 1](quality/checkpoint-1.md), [plan 2, rebuild themes and crate split](superpowers/plans/2026-12-16-rust-quality-plan-2-rebuild.md) with [checkpoint 2](quality/checkpoint-2.md) |
| Midnight split | [design](superpowers/specs/2026-12-16-midnight-split-design.md): a timer that runs over midnight is split into two days |
| Test versions | [design](superpowers/specs/2026-12-17-test-channel-design.md): `-beta.N` releases for users who ask for them |

## Done, waits for the next release

| Item | What |
|---|---|
| Pensum history and half vacation days | [design](superpowers/specs/2026-12-22-pensum-history-design.md), [ADR-0007](decisions/0007-pensum-history.md) |
| Extra vacation days | [design](superpowers/specs/2026-12-23-extra-vacation-design.md), [ADR-0007, amendment 1](decisions/0007-pensum-history.md#amendment-1-2026-12-23-extra-vacation-days) |
| First-time setup | [design](superpowers/specs/2026-12-23-setup-flow-design.md): five pages, the balance is shown before anything is saved; who uses the app already is asked once since when to count |
| License texts and component lists | attached to every release; `cargo deny` also runs every week |

## Open

| Item | Status | What |
|---|---|---|
| Owner acceptance of two decisions | open | [ADR-0002](decisions/0002-lint-profile.md) (lint profile) and [ADR-0003](decisions/0003-agent-lint-feedback.md) (clippy findings reach the agent through a hook) are in use, but still `proposed` |
| Plan 3: move to buenzli | planned | the rules move into agent-buenzli, easy_harvest migrates to managed rules, then evaluation |
| Signed updates | deferred | a signature the app checks before it installs an update; includes the question of code signing and build attestation. See [SECURITY.md](../SECURITY.md) |
| Linux build on another runner | due before April 2027 | GitHub removes `ubuntu-22.04` on 17 April 2027 and lets it fail on some days from 23 March on; then no release can be built. Build in a container with an old glibc (at most 2.35) instead |
| iced 0.15 | planned | own update after the rollout |
| Team details without typing | planned | a member copies their pensum, vacation days, start, carryover and corrections (date and hours, no reasons) as a text in the settings; the team lead pastes it on the Team page, sees old and new, and saves. No server |
| Choose team members from a list | planned | Harvest lets managers with assigned people read the list of users: offer it to them too, with a search field in case it holds the whole company. To be tried with a real manager account first |
| Overtime page loads at once | planned | Load the current year's statistics in the background after login and keep every loaded year in memory; the page shows the kept numbers at once and refreshes them in the background. The cache is dropped on a change of the viewed member or the data folder. No disk cache: it would add a file per machine and keep time entries on disk for a gain only on the first visit after start. |
