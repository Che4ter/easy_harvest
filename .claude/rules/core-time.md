---
paths:
  - "**/src/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli f455fa1990c4514ee9998f4ed75608c634829a8c core/rules/core-time.md
-->

<!-- core/rules/core-time.md · loads on domain code -->

# Domain time and real-world time

`(policy)`: a project decision, not an official doc; a project overlay may differ.

Domain time belongs to what the product models: instants stored in its records, compared with them, shown to users, or used as a domain deadline, expiry or cutoff. Real-world time is outside the model: credential and token validity, rate-limit windows, file ages, log stamps, account confirmation. That domain time is a value tests can supply is a stack rule (Elixir: ELX-03; Android: KT-15). The rules below apply where a project has one domain time source.

- **TIME-01** `(policy)` Real-world time reads the system clock directly and carries a marker with its reason at the read; it does not go through the domain time source. *prevents* a frozen test clock breaking token expiry or rate limits; a blanket ban burying domain sites under markers. *(check: NoSystemClock with a reasoned marker, where the stack has it (Elixir: `# clock-ok: <reason>`); review elsewhere)*
- **TIME-02** `(policy)` Never compare a domain-time instant with a column the persistence layer stamped from the system clock (automatic created/updated stamps); a column that domain logic compares is stamped from the domain time source. *prevents* drift when a test or replay moves the domain clock. *(review: where does each side of the comparison come from?)*
