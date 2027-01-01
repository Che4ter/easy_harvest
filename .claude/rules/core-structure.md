---
paths:
  - "**/src/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 27cb675705e9a66d6062b0411f4aee5398858a61 core/rules/core-structure.md
-->

<!-- core/rules/core-structure.md · loads on the code of a stack, where packages and modules grow · the stack's code-layer file holds its form (folders, names, and the complexity tool and threshold where the stack defines one) -->

# Structure while code is written

`(policy)`: a project decision, not an official doc; a project overlay may differ. "Package" means the stack's unit of code (package, module, context, crate).

## Boundaries

- **STRUCT-01** A package has one responsibility you can name; when no name is a meaningful prefix for everything in it, split it where the responsibilities part. *prevents* a package that mixes intake, storage and rendering and grows with every feature. *(review: does the name prefix every export?)*
- **STRUCT-02** A new concern (a transport client, storage, rendering, backup, an import) gets its own package, never a branch inside an existing package or function. *prevents* functions that serve two modes through a nil-able parameter or switch on the same kind in several places. *(planned check: a complexity signal per stack, threshold in the stack line; a function over it is read for a boundary to move, never cut to fit a number)*
- **STRUCT-03** `(policy)` A view, UI or web layer never owns another feature's queries or writes; it calls the package that owns that data. *prevents* domain rules hidden in a screen, missed when data changes.
- **STRUCT-04** `(policy)` Dependencies point one way, from the entry layer (command, UI, web, transport) to the domain code to storage and outside services, and the domain code imports no entry layer. *prevents* a domain package that needs its screen or server to be tested or reused. *(review: does domain code import an entry layer?)*

## Code that earns its place

- **STRUCT-05** `(policy)` Code that only tests reach is wired into a production path or not merged. *prevents* a feature that passes review and tests but no user can run.
- **STRUCT-06** `(policy)` A cap (a list size, a batch length, a retry count, a cut-off) states the measurement it rests on, or is marked unmeasured in a comment. *prevents* a guessed limit silently losing data as input grows.
- **STRUCT-07** `(policy)` A limit, deadline or condition of the domain has one named definition; every screen, job and message calls it. *prevents* two places that disagree once one changes.
