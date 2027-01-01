---
paths:
  - "docs/**/specs/*.md"
  - "docs/**/plans/*.md"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 27cb675705e9a66d6062b0411f4aee5398858a61 core/rules/core-spec.md
-->

<!-- core/rules/core-spec.md · loads on specs and plans, delivered also by the spec hook -->

# Specs for changes across screens or roles

`(policy)` marks a rule that rests on a project decision, not on an official doc; a project overlay may record a different decision.

Applies when a spec adds or changes a route, a screen, a role's access to a screen, or data shown on more than one screen. A spec that does none of these says so in one line (for example directly under the title; `spec-check` reads it anywhere outside a code fence): `Screens, actors and data flow: not applicable: <reason>`. A plan that has no spec says so in its spec line: `**Spec:** none: <reason>`, with a non-empty reason; the spec hook, `buenzli spec-check --plan` and `buenzli spec-check --staged` then stay silent (a bare `**Spec:** none`, or another form such as `None: <reason>` or `none - <reason>`, gets a note that asks for this form). Rules on code never reach a spec, so these load on the spec and plan files themselves (`docs/**/specs/*.md`, `docs/**/plans/*.md`). The example domain is a library's lending desk: a librarian and an invited guest reader.

**Spec format 1.** A spec or plan starts with its status line, and the spec review verdict is the second line ([core/docs-approach/README.md](https://github.com/Che4ter/agent-buenzli/blob/main/core/docs-approach/README.md) section 2):

```text
> **Status (YYYY-MM-DD):** current — draft | in review | approved (<who>, <date>) | building in <plan path>
> **Status (YYYY-MM-DD):** history — shipped in <sha> | superseded by <path>
Spec review: <verdict> (<date>, <findings file>)
```

Specs live in `docs/specs/` or `docs/superpowers/specs/`, plans in `docs/plans/` or `docs/superpowers/plans/` (both match the paths above); a spec is one file, never a folder.

One row, with all eight columns:

| Flow | Screen (new/existing) | Route, access scope | Actor, where checked | Reads from | Writes through, dedupe key | Updated by (topic, message) | Reference module, difference |
|---|---|---|---|---|---|---|---|
| Guest reserves a book | `GuestReservationScreen` (new) | `/guest/reservations`, guest scope | invited guest, `Lending.Access.guest?/1` | `Lending.Loans.available/1` | `Lending.Reservations.create/2`, request id | `reservations:<book id>`, `{:reserved, book_id}` | `Lending.Screens.Loans`, adds the guest scope |

## The flow table

- **SPEC-01** The spec has a section `## Screens, actors and data flow` with one table row per (screen, actor) pair it touches, and the columns `Flow | Screen (new/existing) | Route, access scope | Actor, where checked | Reads from | Writes through, dedupe key | Updated by (topic, message) | Reference module, difference`; a spec that touches no screen, route or access carries the line `Screens, actors and data flow: not applicable: <reason>` instead, on its own line (a line that starts with it, outside a code fence; for example directly under the title, after the status and review lines, but `spec-check` reads it anywhere) with a non-empty reason, never both; a project without a UI sets `[spec] ui = false` in `buenzli.toml`, needs neither and carries the section `## Structure and boundaries` instead. *prevents* boundaries chosen mid-implementation. *(check: buenzli spec-check)*
- **SPEC-02** Every existing module or function a row names resolves in the code, and a new one is marked `(new)`: the names checked are the backtick names in the columns `Screen`, `Reads from`, `Writes through, dedupe key` and `Reference module, difference`, and a name followed directly by ` (new)` is exempt. *prevents* a plan built on a name that does not exist or that has another arity. *(check: buenzli spec-check)*

## Boundaries

- **SPEC-03** `(policy)` One screen serves one audience: a second actor on an existing screen gets its own screen that reuses the components, and this is mandatory when the second audience is low-trust (an invited guest, an external reviewer); a trusted second audience may share the screen when the row states the reason and the number of branches the shared module gains. *prevents* a shared screen that grows a conditional per audience until one branch leaks. *(review: how many audience conditionals does the shared module gain, and is the second audience low-trust?)*
- **SPEC-04** What an actor must not see is removed by one named engine or context function with its own test, never in a view module. *prevents* a hidden field that a second view, an export or a broadcast shows again. *(review: where is the test?)*
- **SPEC-05** Each mechanism the change needs (dedupe, actor re-check, row lock, upload store, URL or token building, outage state) names the existing module it reuses, or says "none exists" with the search that showed it. *prevents* a second, slightly different copy of a mechanism the code base already has. *(review: does an existing module do the job that the spec does not name?)*
- **SPEC-06** Every read reachable from a broadcast handler is listed with its bound and with the stack's broadcast-read rule or marker that allows it (Elixir: PUB-06). *prevents* an unbounded query per open screen on every message. *(review: what bounds each read behind a broadcast?)*
- **SPEC-07** The same job on two screens has one shape: the spec names the screen whose implementation the other shares. *prevents* two screens that do one job in two ways. *(review: does the job on screen B reuse the implementation of screen A?)*
- **SPEC-12** `(policy)` For each date or time a person types, the spec names the range that is accepted (earliest, latest, longest span) and the one parser all forms use; outside it the form keeps the text and names the date it read. *prevents* year 0206 stored for 2026, and work for every day of a span of centuries. *(test: a year with a swapped digit and a span over the limit are refused)*

## Plan and review

- **SPEC-08** The plan maps every Flow of the spec to exactly one task that owns it end to end, with one line `Flow: <flow name> (trace: <test name>; query-count: <test name>)` inside that task's `### Task N:` section, where the query-count part is `query-count: none: <reason>` when no work grows per row; a flow that another plan builds gets one line outside the tasks instead: `Flow: <flow name> (elsewhere: <plan file>)`, or `(elsewhere: not planned yet: <reason>)` while no plan owns it. *prevents* a flow that no task owns or that two tasks half-build. *(check: buenzli spec-check --plan)*
- **SPEC-09** `(policy)` The spec is committed without code and reviewed with the rubric of [core/process/spec-review.md](https://github.com/Che4ter/agent-buenzli/blob/main/core/process/spec-review.md) before the plan is written, and "Approved" is written by the owner, never by the authoring agent; the gate refuses a commit that adds or changes a spec together with files outside `docs/**`, `test/fixtures/**` and `**/testdata/**` (the default allow-list, configurable in `buenzli.toml` `[spec]`). *prevents* a spec approved by the agent that wrote it, or reviewed only after the code exists. *(check: buenzli spec-check --staged, opt-in gate)*
- **SPEC-11** `(policy)` Each task of a plan names its model tier (cheap, mid, strongest) with a short reason, chosen by how hard the task's idiom is, not by its size; its review runs on the strongest tier where a mistake in thinking is expensive (concurrency, saving, merging, file formats, access), else on the mid tier; the model is named on every dispatch of an agent ([core/process/working-with-agents.md](https://github.com/Che4ter/agent-buenzli/blob/main/core/process/working-with-agents.md) section 8). A plan whose tasks are all done in one session without agents says so once. *prevents* mechanical work on the most expensive model, and the hardest layer on too weak a one. *(review: does each task name a tier and a reason that fits?)*

## Per stack

| Neutral term | Elixir |
|---|---|
| Screen | LiveView (module, one audience each) |
| Route, access scope | route and `live_session` |
| SPEC-03, SPEC-04 | one LiveView per audience; the "must not see" filter lives in the context function, not in the template or LiveView |
| SPEC-06 | PUB-06 |
| SPEC-08 trace test, query-count test | LV-43, TEST-12 |
