---
paths:
  - "**/src/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli f455fa1990c4514ee9998f4ed75608c634829a8c core/rules/core-writes.md
-->

<!-- core/rules/core-writes.md · loads on the write layer and the code that shows write results -->

# Writes and their failures

`(policy)`: a project decision, not an official doc; a project overlay may differ.

## Unknown outcomes

- **WRITE-01** `(policy)` A write that its caller may repeat without knowing whether the first attempt committed (a call that can time out after the commit, a retry by a client, job or tool) carries a dedupe key; only a create from a trusted operator's form, whose duplicate the operator sees and can delete, is exempt. *prevents* double effects when the first write had gone through. *(review: can this call time out or be retried after the write committed, and what does the second attempt do?)*
- **WRITE-02** `(policy)` The dedupe key is the natural key where one exists (one vote per user per poll, an order number, the id of the last message the client saw); otherwise a client request id that survives a reload or reconnect (a hidden form field, saved UI state, a tool argument), never one held only in server-side session state. *prevents* a key lost exactly when the client retries. *(review: where does the key live across a reconnect?)*
- **WRITE-06** `(policy)` The writer rejects a repeated dedupe key in the same transaction as the write (a unique constraint, or its own log). *prevents* a check-then-insert race letting both through. *(test: the same key twice yields one effect)*
- **WRITE-03** A timeout reply tells the user the action may not have gone through and how to check, never "try again". *prevents* users repeating a committed write. *(review: what does the timeout message ask the user to do?)*

## Concurrent deletes

- **WRITE-04** `(policy)` A write whose target or parent row another user can delete meanwhile returns a named not-found error when that happened; it never fails with an exception, panic or crash for it. *prevents* a crash losing unsaved input after a colleague's delete. *(test: per public write: create the row, delete its parent, call it, assert the not-found error)*
- **WRITE-07** `(policy)` The lookup that takes such a write's lock returns the not-found error itself, and the write passes it through unchanged. *prevents* a crash in the window between lookup and lock. *(test: as WRITE-04, with the parent deleted between lookup and lock where the stack can stage it)*

## Error messages

- **WRITE-05** `(policy)` One place (a module, package or file) maps every error reason a write can return to the message the user sees; views match reasons by name and take the text from there. *prevents* one reason worded differently, or a new one falling into a generic "something went wrong". *(test: every reason a write lists in its contract has a message)*
