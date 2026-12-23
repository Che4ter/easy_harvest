# Easy Harvest

A desktop app for quickly booking and reviewing time entries in [Harvest](https://www.getharvest.com/), without opening the web UI.

## What it does

- **Day view** — see and edit time entries for any day; a live progress bar tracks how much of your recorded work time has been booked into Harvest, with an indicator showing overtime or unbooked hours
- **Work day tracker** — record start, break, and end times to track actual hours at work; past days can be edited at any time
- **Vacation** — log vacation entries in bulk across a date range (weekends and public holidays skipped automatically, half holidays booked as half a day)
- **Stats** — year-to-date balance, overtime, holiday days used and remaining; manual overtime adjustments
- **Billable overview** — per-project billable breakdown for the year, filterable by month
- **Project budgets** — define hour budgets across one or more projects and track usage with a live progress bar; a search finds a project, its client or a budget
- **Bookings** — what was booked on one or more projects, by everybody whose time Harvest lets you see; filter by person, text or missing note
- **Entry templates** — save project+task+notes combinations for entries you book often (e.g. "Travel Luzern-Olten")
- **Team** — for team leads: overtime and vacation of the members, see [Team lead mode](#team-lead-mode)
- **Settings** — work profile (weekly hours, vacation days), the pensum with its changes by date, carryover values, Swiss public holidays, data folder, and launch at startup (Linux and Windows)

The API token is stored in the credential store of the system (GNOME Keyring, KWallet, Windows Credential Manager, macOS Keychain). It is never written to disk in plain text: if the store is unavailable, the token is kept only until the app is closed.

[SECURITY.md](SECURITY.md) lists what the app keeps, what it sends to whom, and how to report a security problem.

## Platform

| OS | Status |
|---|---|
| Linux (X11 / Wayland with AppIndicator) | Full support, system tray icon via D-Bus SNI |
| Windows | Full support, system tray icon in the taskbar notification area |
| macOS 12 or newer, Apple Silicon only | Supported — no system tray (closing the window exits the app), no launch at startup, updates are installed by hand |

On GNOME Wayland, tray icons require the [AppIndicator and KStatusNotifierItem Support](https://extensions.gnome.org/extension/615/appindicator-support/) shell extension. Without it, closing the window quits the app.

## Install

The programs are on the [releases page](https://github.com/Che4ter/easy_harvest/releases/latest). They are not signed with a certificate, so Windows and macOS warn at the first start. The app for macOS has an ad-hoc signature: it shows that the app is complete, not who made it. There is no installer: put the program where it shall stay. A folder that you can write to lets the app update itself (Linux and Windows).

### Windows

1. Download `easy_harvest-windows-x86_64.exe` and move it to a folder of yours, for example `%LOCALAPPDATA%\Programs\EasyHarvest`.
2. Start it. If Windows shows "Windows protected your PC", choose **More info → Run anyway**. On a managed computer this choice can be missing; then your IT has to allow the program.

### macOS

Only for Macs with Apple Silicon (M1 or newer). There is no program for Intel Macs.

1. Download `easy_harvest-macos-aarch64.zip`, open it and drag `Easy Harvest.app` to `/Applications`.
2. Start it. macOS does not open it and says that it cannot verify the developer, or that the app is free of malware. Close the message.
3. Open **System Settings → Privacy & Security**, scroll down to the message about Easy Harvest, choose **Open Anyway** and confirm with **Open**. You may have to repeat this for each new version. A managed Mac can forbid it; then your IT has to allow the app.

If macOS says instead that the app **is damaged**, there is no **Open Anyway**. Then remove the mark that the browser gave to the download, and start the app again:

```sh
xattr -dr com.apple.quarantine "/Applications/Easy Harvest.app"
```

Do this only with a file from the releases page above. The steps follow [Apple's description](https://support.apple.com/en-us/102445); we have not tried them, nor the command, on a Mac with this app.

### Linux

Needs x86-64, glibc 2.35 or newer (for example Ubuntu 22.04, Debian 12) and GTK 3. The tray icon also needs `libayatana-appindicator3` or `libappindicator3`; without it the app runs without a tray icon and ends when its window is closed. The token needs a running keyring (GNOME Keyring or KWallet).

```sh
mkdir -p ~/.local/bin
mv ~/Downloads/easy_harvest-linux-x86_64 ~/.local/bin/easy_harvest
chmod +x ~/.local/bin/easy_harvest
~/.local/bin/easy_harvest
```

### First start

The setup asks for:

1. the data folder (see [Data](#data)); it suggests the OneDrive of your company,
2. a Harvest Personal Access Token from <https://id.getharvest.com/developers>; the app finds your account with it,
3. whether the usual values fit you: 41 hours a week, 100 %, 25 vacation days, and the task you book vacation on.

Nothing is written into the data folder before the last page. On a second computer choose the same folder once OneDrive has loaded it: the app then asks only for the token.

If the folder has files of Easy Harvest but no settings, OneDrive may still be loading: wait, the page looks again by itself. **Set up anew** is for settings that are really gone. Your pensum stays, and the old history is kept as `pensum_history.json.before-setup`.

## Updates

The app asks GitHub for a newer version at the start and once a day while it runs, or an hour later if GitHub could not be reached. It installs nothing on its own:

- **Linux and Windows:** a banner offers the version. **Update now** downloads it, compares its SHA-256 checksum with the one GitHub names for the file, replaces the program and restarts it. If the new version does not start, the previous one is put back.
- **macOS:** a banner links to the release. Install it by hand as above.
- **Write-protected folder:** if the app may not write to its program folder, the banner says so and links to the release. Your IT, or you with the needed rights, replaces the program.
- **Test versions:** **Settings → Receive test versions** also offers versions that are not finished (`-beta.N`). The setting is stored in the data folder, so it counts for every computer that uses this folder.

A check that fails shows no message; the reason is in the [log](#where-things-are).

## For IT departments

**Switching updates off.** Put a file named `updates-off` (no extension, any content) into the folder of the program file. The app then makes no request to GitHub, offers no version, and its settings say "Updates are managed by your IT." On macOS put the file beside `Easy Harvest.app`, for example into `/Applications`, not into the app: that would break its signature.

**Addresses.** All requests use HTTPS on port 443:

| Address | What for |
|---|---|
| `api.harvestapp.com` | all Harvest data |
| `id.getharvest.com` | finds your account when you connect; without it you type the account ID |
| `api.github.com` | the check for a new version |
| `github.com`, `release-assets.githubusercontent.com` | the download of an update (Linux and Windows). GitHub chooses the second address and can change it |

The last two rows are not needed with `updates-off`. Buttons that open Harvest or the release page use the browser (`<company>.harvestapp.com`, `github.com`). Windows and macOS may contact the issuer of a certificate to check it.

**Proxy.** On Windows and macOS the app uses the proxy of the system settings. The environment variable `HTTPS_PROXY` works on every system and is the only way on Linux. A proxy script (PAC, WPAD) is not read. A proxy that demands a Windows login (NTLM or Kerberos) is not supported. A Windows setting with one proxy per protocol (`http=proxy:8080;https=proxy:8080`) does not work, because the app then expects encryption on the way to the proxy itself; set the environment variable `HTTPS_PROXY=http://proxy:8080` there. A change of the system settings needs no restart: when a connection fails, the app reads them again.

**Certificates.** The app trusts the certificates that the system trusts, including a company's own root certificate.

**Release files.** Beside the programs, a release holds the license texts of everything built in (`THIRD-PARTY-LICENSES.txt`, `RUST-LIBRARY-LICENSES.html`) and a CycloneDX list of the components per system (`easy_harvest-<system>.cdx.json`). This list is made from the lockfile and also names some optional crates that are not built in, for example `ring` and `quinn`; a scanner can report them although the program does not hold them. No file is signed with a certificate, and there is no build attestation.

## Team lead mode

**Settings → Team Lead Mode** adds the **Team** page. The switch is shown to Harvest administrators.

- Add the members in the settings, each with pensum, vacation days, first work day and carryover. The Team page shows their overtime and their vacation booked and remaining, worked out from their Harvest entries.
- **Impersonate** shows the app as this member sees it, read-only. Nothing can be booked or changed for the member.
- A project budget can count the hours of **Me + team**.

The app shows only what Harvest gives to your token. The names and values of the members are stored in `team_settings.json` and `pensum_history.json` in your data folder; whoever can read this folder can read them. The members are not told by the app.

## Building

A build from source shows the version in `Cargo.toml`. That number is not raised for a release, so it can be lower than the release with the same code, and the app then offers that release as an update.

### Linux

Requires Rust (stable) and GTK 3 + D-Bus development headers for the tray:

```sh
# Fedora / RHEL
sudo dnf install gtk3-devel dbus-devel

# Ubuntu / Debian
sudo apt install libgtk-3-dev libdbus-1-dev
```

```sh
cargo run --release
```

### Windows

Requires Rust (stable). No extra system libraries needed.

```sh
cargo run --release
```

### macOS

Requires Rust (stable). No extra system libraries needed.

```sh
cargo run --release
```

To distribute as a proper `.app` bundle (so the app appears in Finder and Spotlight), install [`cargo-bundle`](https://github.com/burtonageo/cargo-bundle) and run:

```sh
cargo install cargo-bundle --version 0.12.0 --locked
cargo bundle --release
```

This produces `target/release/bundle/osx/Easy Harvest.app`. You can drag it to `/Applications` like any other Mac app.

### Cross-compiling for Windows (from Linux)

Install the target and MinGW toolchain once:

```sh
rustup target add x86_64-pc-windows-gnu

# Fedora / RHEL
sudo dnf install mingw64-gcc

# Ubuntu / Debian
sudo apt install gcc-mingw-w64-x86-64
```

Then build:

```sh
cargo build --release --target x86_64-pc-windows-gnu
```

The binary is produced at `target/x86_64-pc-windows-gnu/release/easy_harvest.exe`.

## Releasing

A release is a pushed tag; nothing else is edited by hand.

- **Stable:** `git tag vX.Y.Z && git push origin vX.Y.Z`
- **Test version (beta):** `git tag vX.Y.Z-beta.1 && git push origin vX.Y.Z-beta.1`; the next one is `-beta.2`.

The release workflow accepts only `vMAJOR.MINOR.PATCH` and `vMAJOR.MINOR.PATCH-beta.N` (N ≥ 1, no leading zeros) and fails on any other tag. It writes the tag's version into `Cargo.toml` and `Cargo.lock` of its own checkout before building (the version in the repository is not bumped), and publishes a beta as a GitHub pre-release. After a stable `vX.Y.Z` is published, it deletes the test versions `-beta.N` of `X.Y.Z` and lower, release and tag. Pre-releases with another name stay.

**Before a stable release** open the workflow `cargo-deny` on GitHub and look at the last weekly run. It looks up known vulnerabilities of the dependencies every Monday. GitHub mails a failed run only to the person who last changed its cron line, and it switches the schedule off after 60 days without activity in the repository. If the last run is older than a week, enable the workflow again and start it by hand.

The app offers a beta only to users who turned on **Settings → Receive test versions**; everyone else is offered stable releases only. A beta user is moved to the next higher stable release (for `1.14.0-beta.2` that is `1.14.0`); there are no downgrades.

## Data

All state (settings, pensum history, favorites, work day records, templates, overtime adjustments, project budgets, team settings) is stored as JSON in the data folder you choose during setup. Pointing this at a OneDrive or Dropbox folder syncs everything across devices. A change is applied to what the file holds at that moment, so the changes of two computers both stay.

Changing the data folder in Settings copies all existing files to the new location. If that folder already holds Easy Harvest data, that data is used instead and nothing is overwritten. The files in the previous folder stay where they are.

Only one copy of the app runs per user on a computer.

An old version stored the token as the plain file `harvest_token` in the data folder. The app moves it to the credential store, or leaves it out if a token is there already, deletes the file and tells you. Copies may remain in the history of a synced folder: create a new token in Harvest and delete the old one.

### Where things are

| | Windows | macOS | Linux |
|---|---|---|---|
| Data folder, if you choose no other | `%USERPROFILE%\OneDrive\EasyHarvest` if there is a folder named exactly `OneDrive`, else `%APPDATA%\easy_harvest` | `~/Library/Application Support/easy_harvest` | `~/.local/share/easy_harvest` |
| Settings folder: `bootstrap.json`, which names the data folder | `%APPDATA%\easy_harvest` | `~/Library/Application Support/easy_harvest` | `~/.config/easy_harvest` |
| Log: one file per day, the last 14 are kept | `%LOCALAPPDATA%\easy_harvest\logs` | `~/Library/Caches/easy_harvest/logs` | `~/.local/state/easy_harvest/logs` |
| Token | Credential Manager, `harvest_api_token.easy_harvest` | Keychain, `easy_harvest` | keyring, `keyring:harvest_api_token@easy_harvest` |
| Launch at startup | registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `EasyHarvest` | none | `~/.config/autostart/easy_harvest.desktop` |

No log is written while the log folder lies inside the data folder. If the log cannot be created, the settings say so below the data folder.

The OneDrive folder of a company account is normally named `OneDrive - <company>`. The setup suggests it (Windows), unless the folder in the table holds data already.

## Uninstall

Your time entries stay in Harvest. The start and end of your work days, breaks, adjustments and templates are only in the data folder: keep it if you still need them. Look up its path first, in **Settings**.

Go through the steps in this order. The settings are not shown any more after **Log out**.

**Never delete a folder that is or holds your data folder, if you keep your records.**

### Windows

1. In the app, open **Settings** and switch **Launch at startup** to **Disabled**.
2. **Settings → Log out**. This deletes the token from the Credential Manager.
3. Right-click the tray icon and choose **Quit Easy Harvest**. Closing the window is not enough.
4. Delete the program file and what may lie beside it: the file with the same name and `.old` at the end, `updates-off`, and after an interrupted update `.easy_harvest-update-<number>.tmp`.
5. Delete the folder `%LOCALAPPDATA%\easy_harvest` (log).
6. Delete the folder `%APPDATA%\easy_harvest` (settings). **If this is also your data folder and you keep your records, delete only `bootstrap.json` in it.**
7. Delete the data folder, if you do not keep your records.

### macOS

1. **Settings → Log out**. This deletes the token from the Keychain.
2. Close the window. This ends the app.
3. Delete `Easy Harvest.app` and, if there is one, the file `updates-off` beside it.
4. Delete the folder `~/Library/Caches/easy_harvest` (log).
5. Delete the folder `~/Library/Application Support/easy_harvest` (settings). **If this is also your data folder and you keep your records, delete only `bootstrap.json` in it.** It is the data folder unless you chose another one.
6. Delete the data folder, if you do not keep your records.

### Linux

1. In the app, open **Settings** and switch **Launch at startup** to **Disabled**.
2. **Settings → Log out**. This deletes the token from the keyring.
3. Choose **Quit Easy Harvest** in the menu of the tray icon. Without a tray icon, close the window.
4. Delete the program file and what may lie beside it: the file with the same name and `.old` at the end, `updates-off`, and after an interrupted update `.easy_harvest-update-<number>.tmp`.
5. Delete the folder `~/.local/state/easy_harvest` (log), the folder `~/.config/easy_harvest` (settings) and the file `~/.local/share/icons/hicolor/128x128/apps/easy_harvest.png`.
6. Delete the data folder, if you do not keep your records.

### On every system

- If the data folder is synced, deleting it also deletes the data on your other computers. If you changed the data folder once, the earlier one still holds its files.
- If the data folder is synced, **Log out** also clears the account ID and the web address for your other computers. At its next start the app there asks for the token again. If another computer uses another account by now, its ID and web address stay.
- Last, delete the Personal Access Token at <https://id.getharvest.com/developers>, unless another computer uses it.

### If you are logged out already, or the program is gone

The entry for the start with the system and, if you did not log out, the token are then still there. Delete them by hand:

| | Entry for the start | Token |
|---|---|---|
| Windows | in a command prompt: `reg delete HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v EasyHarvest /f` | Control Panel → Credential Manager → Windows Credentials: `harvest_api_token.easy_harvest` |
| macOS | none | Keychain Access: `easy_harvest` |
| Linux | delete `~/.config/autostart/easy_harvest.desktop` | in the password app of your desktop: `keyring:harvest_api_token@easy_harvest` |

An error that the entry was not found means that it was not switched on. Then go on with the step that quits the app.

## Notes

- Swiss public holidays (central cantons) are used for working day calculations and vacation entry creation.
- Expected hours per day are the full-time weekly hours × the pensum of that day, divided by 5.
- **Settings → Pensum** lists the pensum since the start and every change with its date. A change can be entered ahead; earlier days keep their pensum, and the carryover of past years is calculated again when a change affects them. If your pensum changed before you started with this list, add that change first, with its date and the pensum since then, and only then edit "since start" to the pensum before it. A team lead keeps the same list for each member; it does not change the member's own app.
- Vacation days that were not taken stay days when the pensum changes. Another number of vacation days per year counts from the current year on; a past year keeps the number it was calculated with or, if an older version calculated it, the number set at the first start of this version. **Recalculate All** applies today's number to past years too.
- **Settings → Carryover** takes the figure your company gives you, or what you had left before you started with the app: vacation in days, overtime in hours, with a minus for days you took too many or hours you owe. It counts in place of the calculated one, also after **Recalculate All**, and the days stay the same when the pensum is corrected.
- **Vacation → Extra vacation days** is for days that count once, for example 5 days for a service anniversary, or a negative number for a cut. Each entry has a year, and what is left is carried over. For a team member the list is on their card in the settings. If you raised the vacation days per year for such days before, first set them back, then add the entry; for a past year press **Recalculate All** afterwards. Otherwise the days count twice.
- v1.13.0 and older do not count the extra vacation days. On the same data folder they leave the list as it is.
- A team member without own vacation tasks uses those of the team lead.
- A balance of half a hundredth of an hour or less is shown as 0.00, because Harvest keeps two decimals.
- After a pensum change the app lists vacation that is still booked with the old hours. "Correct … bookings in Harvest" gives your own bookings the new hours. A booking that may be right already, for example 4.1 h after a change from 100 to 50 %, is left out and has its own button. Locked ones and those of team members are only listed. Manual adjustments and typed carryovers in the affected years are named too, because they may no longer be right.
- Harvest API entries that are locked or billed cannot be edited from the app.
