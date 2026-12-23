# Easy Harvest

A desktop app for quickly booking and reviewing time entries in [Harvest](https://www.getharvest.com/), without opening the web UI.

## What it does

- **Day view** — see and edit time entries for any day; a live progress bar tracks how much of your recorded work time has been booked into Harvest, with an indicator showing overtime or unbooked hours
- **Work day tracker** — record start, break, and end times to track actual hours at work; past days can be edited at any time
- **Vacation** — log vacation entries in bulk across a date range (weekends and public holidays skipped automatically, half holidays booked as half a day)
- **Stats** — year-to-date balance, overtime, holiday days used and remaining; manual overtime adjustments
- **Billable overview** — per-project billable breakdown for the year, filterable by month
- **Project budgets** — define hour budgets across one or more projects and track usage with a live progress bar
- **Entry templates** — save project+task+notes combinations for entries you book often (e.g. "Travel Luzern-Olten")
- **Settings** — work profile (weekly hours, vacation days), the pensum with its changes by date, carryover values, Swiss public holidays, data folder, and launch-at-startup

The API token is stored in the system keyring (GNOME Keyring, KWallet, Windows Credential Manager, macOS Keychain). It is never written to disk in plain text: if the keyring is unavailable, the token is kept only until the app is closed.

## Platform

| OS | Status |
|---|---|
| Linux (X11 / Wayland with AppIndicator) | Full support, system tray icon via D-Bus SNI |
| Windows | Full support, system tray icon in the taskbar notification area |
| macOS | Supported — no system tray (closing the window exits the app) |

On GNOME Wayland, tray icons require the [AppIndicator and KStatusNotifierItem Support](https://extensions.gnome.org/extension/615/appindicator-support/) shell extension.

## Building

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
cargo install cargo-bundle
cargo bundle --release
```

This produces `target/release/bundle/osx/Easy Harvest.app`. You can drag it to `/Applications` like any other Mac app.

> **Note:** Without code signing the app will be blocked by Gatekeeper on first launch. Right-click → Open to bypass it, or sign with an Apple Developer certificate.

**Launch at startup** is managed via a `LaunchAgent` plist written to `~/Library/LaunchAgents/com.easyharvest.plist`. The toggle in Settings handles this automatically.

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

The first run shows a wizard to set the data folder and connect to Harvest (Personal Access Token + Account ID from harvestapp.com → Settings → Developers).

> **Windows SmartScreen:** Because the binary is not code-signed, Windows may show a "Windows protected your PC" warning on first launch. Click **More info → Run anyway** to proceed. This is expected for unsigned open-source apps.

## Releasing

A release is a pushed tag; nothing else is edited by hand.

- **Stable:** `git tag v1.13.0 && git push origin v1.13.0`
- **Test version (beta):** `git tag v1.13.0-beta.1 && git push origin v1.13.0-beta.1`; the next one is `-beta.2`.

The release workflow accepts only `vMAJOR.MINOR.PATCH` and `vMAJOR.MINOR.PATCH-beta.N` (N ≥ 1, no leading zeros) and fails on any other tag. It writes the tag's version into `Cargo.toml` and `Cargo.lock` of its own checkout before building (the version in the repository is not bumped), publishes a beta as a GitHub pre-release, and, when a stable `vX.Y.Z` is published, deletes every pre-release of `X.Y.Z` or lower.

The app offers a beta only to users who turned on **Settings → Receive test versions**; everyone else is offered stable releases only. A beta user is moved to the next higher stable release (for `1.13.0-beta.2` that is `1.13.0`); there are no downgrades.

## Data

All state (settings, pensum history, favorites, work day records, templates, overtime adjustments, project budgets) is stored as JSON in the data folder you choose during setup. Pointing this at a OneDrive or Dropbox folder syncs everything across devices. A change is applied to what the file holds at that moment, so the changes of two computers both stay.

Changing the data folder in Settings copies all existing files to the new location. If that folder already holds Easy Harvest data, that data is used instead and nothing is overwritten. The files in the previous folder stay where they are.

Only one copy of the app runs per user on a computer.

## Notes

- Swiss public holidays (central cantons) are used for working day calculations and vacation entry creation.
- Expected hours per day are the full-time weekly hours × the pensum of that day, divided by 5.
- **Settings → Pensum** lists the pensum since the start and every change with its date. A change can be entered ahead; earlier days keep their pensum, and the carryover of past years is calculated again when a change affects them. If your pensum changed before you started with this list, add that change first, with its date and the pensum since then, and only then edit "since start" to the pensum before it. A team lead keeps the same list for each member; it does not change the member's own app.
- Vacation days that were not taken stay days when the pensum changes. Another number of vacation days per year counts from the current year on; a past year keeps the number it was calculated with or, if an older version calculated it, the number set at the first start of this version. **Recalculate All** applies today's number to past years too.
- A balance of half a hundredth of an hour or less is shown as 0.00, because Harvest keeps two decimals.
- After a pensum change the app lists vacation that is still booked with the old hours. "Correct … bookings in Harvest" gives your own bookings the new hours. A booking that may be right already, for example 4.1 h after a change from 100 to 50 %, is left out and has its own button. Locked ones and those of team members are only listed. Manual adjustments and typed carryovers in the affected years are named too, because they may no longer be right.
- Harvest API entries that are locked or billed cannot be edited from the app.
