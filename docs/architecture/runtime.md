> **Status (2026-12-17):** current — runtime view of startup, booking time and self-update in easy_harvest 1.12.0 (arc42 chapter 6).

# Runtime view

The app follows iced's model: `EasyHarvest::update(Message)` changes state and
returns a `Task`; async work (HTTP, file reads) runs inside `Task::perform` and
comes back as a `Message`; `view` renders state. Named exceptions run
synchronously in `update`: the midnight split and its later check
(`recheck_split`), the read and save of the month a work-day transition or edit
changes (`app::work_day_save`), the read and save of a changed store
(`store::Tracked`), and `sync_tray_phase`.

## Startup

1. `main` claims to be the only running copy (`instance::claim`): a second one
   shows a message and ends. Then it installs the icon and calls `app::run()`,
   which starts `iced::daemon`.
2. `EasyHarvest::new` loads bootstrap config, settings, the current month's work
   days, favorites, templates and the other stores from the data directory, and
   reads the API token from the OS keyring. When `midnight_split_since` is
   unset it records today's date there, saving `settings.json` only when the
   file was read. When `settings.json` could not be read, no settings save
   writes it for the rest of the session. Before the first frame it runs
   the midnight split synchronously, so a work day left running over one or
   more midnights is shown ended at 24:00 with its continuation on each later
   day; the banner names that day, because another computer may have ended it
   and the sync may still be on its way. Every file that is damaged or cannot be
   read is named in the banner too, and so is a chosen data folder that is not
   there.
3. With a token and an account id it builds a `HarvestClient` and opens the day
   page; otherwise it opens settings. It opens the window and starts the
   background tasks (fetching the user, entries, project assignments and the
   update check). Once the user is known, missing year carryovers are
   calculated year by year; a failed request ends the chain, stores nothing and
   is tried again at the next start.

## Booking time (new entry)

1. The user fills the entry form (`EntryForm`: project query, hours, notes) and
   submits: `EntryMsg::Submit` runs `submit_entry`.
2. `submit_entry` validates the form, marks it `submitting` (so the button is
   disabled), records the project/task use in favorites and saves them.
3. It starts a task that calls `HarvestClient::create_time_entry`; when the user
   typed hours and asked for a running timer it then calls `restart_timer`.
4. The result returns as `EntryMsg::Created`. On success the handler updates the
   budget figures, clears other running flags when the new entry runs, appends
   the entry if it belongs to the displayed day and closes the form. On error
   it clears `submitting` and shows the message. While impersonating, the
   response is ignored.

Editing an entry takes the same path through `update_time_entry` and
`EntryMsg::Updated`.

## Self-update

1. At startup `check_for_update_task` (`src/app/update_check.rs`) asks the
   GitHub releases API for a release on the channel of the `update_channel`
   setting (`easy_harvest_update::release`) and compares its tag with the
   running version, which the app passes in. On `Stable` it reads the latest
   release and never offers a pre-release; on `Test` it reads the release list
   and offers the highest `-beta.N` or stable tag. Errors are ignored; a newer
   release gives `UpdateState::Available`. Toggling the setting in Settings
   withdraws an offer or failed install, then starts a new check unless a
   download or install is running; a result from a channel the setting has since
   left is dropped. To release, push a tag `vX.Y.Z` or `vX.Y.Z-beta.N`: the release
   workflow rejects any other tag, writes the tag's version into the workspace
   version and the `Cargo.lock` member entries of its own checkout before it
   tests and builds (`scripts/apply-release-version.sh`), and publishes a `-beta.N` tag as a
   pre-release. Cargo.toml's version is not bumped by hand and nothing is committed back. A
   stable release deletes the betas it supersedes.
2. The user chooses "Update now" (`Message::StartUpdate`): state `Downloading`,
   `update_installer::download_bytes` fetches the platform asset and stops at the
   release's declared size (at most 64 MiB).
3. `Message::UpdateDownloaded` checks the bytes against the release's SHA-256
   digest. A mismatch ends in `UpdateState::Failed`; a match moves to
   `Installing`.
4. `install_and_relaunch` writes and syncs a temporary file next to the executable, swaps
   it in by renaming (`easy_harvest_update::swap`; the previous version stays as
   `<name>.old`), starts the new process and watches it for three seconds; on success the
   app exits (`UpdateInstalled(Ok)`). If any step fails, or the new version ends with a
   failure in that time, the previous version is put back and the state is a retryable
   `Failed`. Only if it cannot be put back (`InstallError::RelaunchFailed`) is the state
   `UpdateState::InstalledNeedsManualRestart` (`src/app/update.rs`). Unix removes the kept
   version at once, Windows at the next start (`remove_replaced_version`).
