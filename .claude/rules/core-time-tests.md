---
paths:
  - "**/tests/**/*.rs"
  - "**/src/**/tests.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli 0cc6840c268b9de5f4fb49e78d78ad6be87730e9 core/rules/core-time-tests.md
-->

<!-- core/rules/core-time-tests.md · loads on tests -->

# Domain time in tests

`(policy)` marks a rule that rests on a project decision, not on an official doc. Domain and real-world time: `core-time.md`.

- **TIME-03** `(policy)` A test that freezes the domain clock reads time only from the domain time source; a test that does not freeze it may read the wall clock. *prevents* frozen-clock tests that pass by accident on the wall clock, without marker noise in tests that do not depend on time. *(planned check: the no-system-clock lint scoped to test files that freeze the domain clock)*
