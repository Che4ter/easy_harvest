> **Status (2026-12-29):** history — shipped in 5e3d952; design of the warning about conflict copies, approved (Philipp, 2026-12-29)
Spec review: pass (2026-12-29, three independent rounds against the code)

# Warning about conflict copies: design

**Date:** 2026-12-27, amended 2026-12-29 after the review · **Size:** small

A first version is on `main` since 8394472. What the amendment changes in it is listed under [Changes to the first version](#changes-to-the-first-version).

## Why

When two computers change the same file before their folder has synced, the sync program keeps one version and puts the other beside it under another name, for example `settings-PC2.json`. The app reads only the file with the right name. What is in the copy does not count, and today nobody is told.

## Goals

- The app names each such copy and says what to do.
- It merges, renames and deletes no copy, and does not look into one. Only a change of the data folder takes copies along, byte for byte.

Not a goal: folders a sync program has doubled as a whole, copies it keeps elsewhere, and copies in `cache/`, whose content is loaded again.

## What is a copy

A file in the data folder or in `work_days/` whose name

- begins with the name of a file of the app without `.json`, or with a month such as `2025-01`, in upper or lower case,
- goes on with a character that is no letter and no digit,
- ends in `.json`,
- and is a file. A folder is none, and neither is a link to a folder or to nothing. When it cannot be told what a link leads to, it counts as a file, so that nothing is hidden.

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

The rule does not see a mark before the name (`Copy of settings.json`) or behind the ending (`settings.json.conflict1`), nor a copy of `harvest_token`, the file of an old version. No program of the table makes the first two.

A copy the user made, such as `settings-old.json`, is named too. The text fits it: the app does not read it.

## What the user sees

One line in the red banner:

> The app does not read this copy of a file in the data folder: settings-PC2.json. A sync program makes one when two computers change the same file. Compare it with the file of the app, enter here what is missing, then delete the copy.

With several copies it names the first three and how many more there are.

- The app looks at the start, when a page is opened, on a new day, when the window is shown and after a change of the data folder, together with the look at the files of other computers.
- The line stays over page changes until the copies are gone or the user closes the banner with **×**. The banner has one ×, so closing another line closes this one too.
- Closing counts for the copies the line has named. Those behind "and 2 more" are told at the next look.
- Copies that were closed come again at the next start. A new copy is told at the next look.
- The setup does not show it: its folder may still be loading. There is no look either while the page about a folder of a newer version is open.
- The data folder and `work_days/` are looked at separately. When one cannot be listed, what is known of its copies stays, told or closed, and the copies in the other are told as usual. That it cannot be listed is not said here. A missing `work_days/` holds no copy, but only when the data folder itself could be listed: with the drive disconnected both are missing, and then everything known stays.

### When the data folder is changed

- **To a folder without data:** the app copies its files there, and the copies in the data folder go along like those in `work_days/` do already. Otherwise the line would go while the copy stays behind unread, and who deletes the old folder would lose what is in it. They follow the rules of every other file: nothing is overwritten, and one that cannot be read or copied stops the change, which is taken back and names the file. When a file of the same name is in the new folder already, the text says that it is there. When the data folder cannot be listed, the change stops too.
- **To a folder that holds data:** nothing is copied, as before, so the copies stay with the files they belong to. The note after the change names the old folder.
- In the new folder every copy is told, also one that was closed in the old one. The line about the old folder goes, also when the new one cannot be listed.

## Approaches

1. **By name (chosen).** Needs no knowledge about the program in use and opens no file.
2. **By the pattern of each program.** Fewer false hits, but a list that is never complete: Dropbox translates its names.
3. **Merge the copy.** The version both computers started from is not known, so a merge could bring back what was deleted.

## Structure and data

- `easy_harvest_store::conflict_copies`: finds the copies of each of the two folders, sorted, with one result per folder, so that an error in one does not hide the other. The only outside input is file names; control characters are replaced before they are shown.
- It takes the names of the stores from `files::FILES` and the months from `leftovers::is_of_month`, so a new store is covered when it is in that list.
- `easy_harvest_store::migrate::Copied::add_data_files` asks it for the copies in the data folder and copies them after the stores, so that a copy that was cut off leaves no conflict copy without its stores. Temporary names, check and `undo` are the same.
- `leftovers::is_temp_name` also knows the temporary name of such a copy, `settings-PC2.4711-3.tmp`, by the same rule for names. Today it knows only those of the stores and of everything that begins with a month, so the clean-up and `undo` would leave the file.
- `src/app/conflict_copies.rs`: the text, and which copies were named and closed. That is kept in `Notices`, by full path, so another folder begins anew. Nothing is saved.
- `Notices::clear`, which empties the banner on a page change, leaves this line: it tells of no failure that would be said again.
- The look is synchronous like the look at the files beside it.
- The look lists two folders and opens no file. Its cost is the number of names in them.
- No new dependency, no file format, no field of the root state.

## Screens, actors and data flow

| Flow | Screen (new/existing) | Route, access scope | Actor, where checked | Reads from | Writes through, dedupe key | Updated by (topic, message) | Reference module, difference |
|---|---|---|---|---|---|---|---|
| Conflict copies are named | the banner (existing) | above every page | the user of the computer, no check | `easy_harvest_store::conflict_copies` | nothing | the look at the files, `Topic::ConflictCopies` | `follow_older_version`, closed per copy and without a mark in a file |
| Conflict copies go along to a new folder | Settings, Data Folder, and the folder page after a log out (both existing) | Settings page, folder page | the user of the computer, no check | `easy_harvest_store::conflict_copies` | `Copied::add_data_files`, a file that is there is never overwritten | the look after the change, `Topic::ConflictCopies` | the copies in `work_days/`, which go along already |

## Tests

- Store: each example of the table is found, in both folders; no file the app makes is; a link to a folder or to nothing is not; each folder that cannot be listed gives its own error beside the copies of the other, a missing `work_days/` gives none, unless the data folder is missing too.
- Clean-up: an old temporary file of a copy in the data folder is removed, `report-PC2.1.tmp` stays.
- Change of the folder: copies in both folders are in the new one with the same content; a copy that cannot be copied stops the change and leaves nothing behind; a link to a folder with the name of a copy does not stop it; a folder with data gets none; a file of the same name in the new folder stays as it is, and the text says that it is there; `undo` also removes the temporary file of a copy when a newer version has put its number into the new folder meanwhile.
- App: told at the start and at each look; stays over a page change; closed copies stay closed, a new one is told alone; goes when the copy is deleted; a deleted one that comes back is told again; nothing in the folder is changed; of five copies, closing silences the three that were named and the next look tells the other two; with `work_days/` not listable a new copy in the data folder is told, a month copy in the line stays in it, and a closed one is still closed when `work_days/` can be listed again and the next look has run; with the whole data folder away the line stays, and what was closed stays closed when it is back.

## Changes to the first version

1. The copies in the data folder go along when the folder is changed. `docs/usage.md` says so.
2. × counts only for the copies that were named.
3. A folder that cannot be listed no longer hides the copies in the other one.
4. A link to a folder or to nothing is no copy. With change 1 it would stop a change of the folder.
5. The clean-up and `undo` know the temporary files of the copies that change 1 takes along.
6. The error text of a change of the folder says when a file is in the new folder already.
