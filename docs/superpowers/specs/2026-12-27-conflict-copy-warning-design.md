> **Status (2026-12-27):** current — in review
Spec review: not yet

# Warning about conflict copies: design

**Date:** 2026-12-27 · **Size:** small

## Why

When two computers change the same file before their folder has synced, the sync program keeps one version and puts the other beside it under another name, for example `settings-PC2.json`. The app reads only the file with the right name. What is in the copy does not count, and today nobody is told.

## Goals

- The app names each such copy and says what to do.
- It reads, merges, renames and deletes no copy.

Not a goal: folders a sync program has doubled as a whole, copies it keeps elsewhere, and copies in `cache/`, whose content is loaded again.

## What is a copy

A file in the data folder or in `work_days/` whose name

- begins with the name of a file of the app without `.json`, or with a month such as `2025-01`, in upper or lower case,
- goes on with a character that is no letter and no digit,
- and ends in `.json`.

Backups (`settings.json.corrupt`, `employment.json.before-setup`), temporary files (`.tmp`) and placeholders (`settings.json.nextcloud`) do not end in `.json`. The rule looks at names only, because every program has its own:

| Program | Example | Known from |
|---|---|---|
| OneDrive | `settings-PC2.json` | documentation (work accounts) |
| Dropbox | `settings (Chell's conflicted copy 2026-12-27).json`, translated in other languages | documentation |
| Nextcloud, ownCloud | `settings (conflicted copy 2026-12-27 101500).json` | source code |
| Syncthing | `settings.sync-conflict-20261227-101500-KMQQN77.json` | source code |
| iCloud on macOS | `settings 2.json` | documentation, archived |
| Synology Drive, Resilio Sync | `settings_PC2_Dec-27-1015-2026_Conflict.json`, `settings.Conflict.json` | documentation, seen in search results only |
| Google Drive, pCloud | `settings (1).json`, `settings [conflicted].json` | reports of users only |

A copy the user made, such as `settings-old.json`, is named too. The text fits it: the app does not read it.

## What the user sees

One line in the red banner:

> The app does not read this copy of a file in the data folder: settings-PC2.json. A sync program makes one when two computers change the same file. Compare it with the file of the app, enter here what is missing, then delete the copy.

With several copies it names the first three and how many more there are.

- The app looks at the start, when a page is opened, on a new day, when the window is shown and after a change of the data folder, together with the look at the files of other computers.
- The line stays over page changes until the copies are gone or the user closes it with **×**. Copies that were closed come again at the next start; a new copy is told at once.
- The setup does not show it: its folder may still be loading.
- When the folder cannot be listed, nothing changes. The files themselves have lines for that.

## Approaches

1. **By name (chosen).** Needs no knowledge about the program in use and opens no file.
2. **By the pattern of each program.** Fewer false hits, but a list that is never complete: Dropbox translates its names.
3. **Merge the copy.** The version both computers started from is not known, so a merge could bring back what was deleted.

## Structure and data

- `easy_harvest_store::conflict_copies` (new): `find(data_dir) -> Result<Vec<PathBuf>, StoreError>`, sorted. The only outside input is file names; control characters are replaced before they are shown.
- `src/app/conflict_copies.rs` (new): the text, and which copies were told and closed. That is kept in `Notices`, by full path, so another folder begins anew. Nothing is saved.
- The look is synchronous like the look at the files beside it.
- No new dependency, no file format, no field of the root state.

## Screens, actors and data flow

| Flow | Screen (new/existing) | Route, access scope | Actor, where checked | Reads from | Writes through, dedupe key | Updated by (topic, message) | Reference module, difference |
|---|---|---|---|---|---|---|---|
| Conflict copies are named | the banner (existing) | above every page | the user of the computer, no check | `easy_harvest_store::conflict_copies::find` (new) | nothing | the look at the files, `Topic::ConflictCopies` (new) | `follow_older_version`, closed per copy and without a mark in a file |

## Tests

- Store: each example of the table is found, in both folders; no file the app makes is; a folder that cannot be listed is an error, a missing `work_days/` is not.
- App: told at the start and at each look; stays over a page change; closed copies stay closed, a new one is told alone; goes when the copy is deleted; a deleted one that comes back is told again; nothing in the folder is changed.
