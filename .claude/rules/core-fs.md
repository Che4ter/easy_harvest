---
paths:
  - "**/src/**/*.rs"
---
<!-- GENERATED v1 by core/scripts/fetch-rules; do not edit. Edit the playbook, or override paths in buenzli.toml. Sources, in order:
  agent-buenzli cea1dea7806432e3ae69484e221351fb2f4f10ef core/rules/core-fs.md
-->

<!-- core/rules/core-fs.md · loads on the write layer and the code that shows write results -->

# Files and their replacement

`(policy)`: a project decision, not an official doc; a project overlay may differ.

## Loading, saving and replacing

- **FS-01** `(policy)` Where an atomic rename replaces a create that refused an existing target, re-check the target (absent, or the exact value read earlier) immediately before the rename on every path, keep the refusing create for the absent path, and create the temp file in the destination directory. *prevents* silently overwriting a file that appeared during a slow step; a rename failing across file systems. *(test: a destination file created during the slow step; a refusal, the file intact)*
- **FS-02** `(policy)` Loading a persisted file tells its states apart: missing (start with defaults), corrupt (set it aside as a backup first) and unreadable (permission, offline, I/O error, a newer format the program cannot keep); after an unreadable load or a failed backup, nothing saves over that file. *prevents* defaults replacing data that could not be read for a moment. *(test: an unreadable and a newer file; the save is refused, the file unchanged)*
- **FS-03** `(policy)` A save of a file another process or device may also change reads it again right before, applies only this change and replaces it atomically (FS-01), never the whole state loaded earlier; if both sides changed one part, or a file loaded before is now missing or corrupt, the save is refused until the user confirms it, or merged by a rule the spec names, and reported; a planned step this stops stays pending, never marked done. *prevents* one device undoing another's change, or a file gone for a moment coming back almost empty. *(test: it changes between load and save, both changes survive; it vanishes, the save is refused, a step due meanwhile runs once it is back)*
