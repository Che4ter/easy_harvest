> **Status (2026-12-23):** current — what an IT department needs to know: systems, rollout, updates, addresses, proxy, certificates, release files and where things are.

# For IT departments

[SECURITY.md](../SECURITY.md) lists what the app stores and what it sends to whom.

## Systems

| System | Status |
|---|---|
| Windows | Full support. Tray icon in the notification area of the taskbar |
| Linux, X11 or Wayland with AppIndicator | Full support. Tray icon over D-Bus (StatusNotifierItem) |
| macOS 12 or newer, Apple Silicon only | Supported, but no tray icon (closing the window ends the app), no start with the computer, and updates are installed by hand |

The Linux program is built for x86-64 and needs glibc 2.35 or newer and GTK 3.

## Rollout to many computers

- There is no installer. Copy the program file from the [releases page](https://github.com/Che4ter/easy_harvest/releases/latest) to its folder.
- The programs are not signed with a certificate. Windows and macOS warn at the first start. On a managed computer the choice to start the app anyway can be missing. Then you have to allow the program.
- If users may not write to the program folder, the app cannot update itself. It then tells them about a new version, and you replace the file. If they shall not see this either, [switch updates off](#switching-updates-off).
- If a person has several computers with one data folder, update all of them at once, and close the old version on all of them first. The [reason](usage.md#several-computers) is in Usage.
- Allow the [addresses](#addresses) below.
- Each user goes through the [first start](../README.md#first-start) and needs their own Harvest Personal Access Token. There is no company file with prepared settings.
- On Windows the app suggests the folder `EasyHarvest` in the company's OneDrive, see [Where things are](#where-things-are).
- Only one copy of the app runs per user on a computer.

## Switching updates off

Put a file named `updates-off` (no extension, any content) into the folder of the program file. The app then makes no request to GitHub, offers no version, and its settings say "Updates are managed by your IT."

On macOS put the file beside `Easy Harvest.app`, for example into `/Applications`, not into the app. Inside, it would break the signature of the app.

GitHub answers 60 requests an hour for one internet address without a login, and an office often has only one address. The app spreads its checks and tries again later, so the banner for a new version can come an hour or two late.

How updates work without this file is in [Usage](usage.md#updates).

## Addresses

All requests use HTTPS on port 443.

| Address | What for |
|---|---|
| `api.harvestapp.com` | all Harvest data |
| `id.getharvest.com` | finds the account of the user when they connect. Without it they type the account ID |
| `api.github.com` | the check for a new version |
| `github.com`, `release-assets.githubusercontent.com` | the download of an update (Windows and Linux). GitHub chooses the second address and can change it |

The last two rows are not needed with `updates-off`.

Buttons that open Harvest or the release page use the browser (`<company>.harvestapp.com`, `github.com`). Windows and macOS may contact the issuer of a certificate to check it.

## Proxy

- On Windows and macOS the app uses the proxy of the system settings.
- The environment variable `HTTPS_PROXY` works on every system. On Linux it is the only way.
- A proxy script (PAC, WPAD) is not read.
- A proxy that demands a Windows login (NTLM or Kerberos) is not supported.
- A Windows setting with one proxy per protocol (`http=proxy:8080;https=proxy:8080`) does not work, because the app then expects encryption on the way to the proxy itself. Set the environment variable `HTTPS_PROXY=http://proxy:8080` there.
- A change of the system settings needs no restart. When a connection fails, the app reads them again.

## Certificates

The app trusts the certificates that the system trusts, including a company's own root certificate.

## Release files

Beside the programs, a release holds:

- the license texts of everything built in: `THIRD-PARTY-LICENSES.txt` and `RUST-LIBRARY-LICENSES.html`
- a CycloneDX list of the components per system: `easy_harvest-<system>.cdx.json`

This list is made from the lockfile. It also names some optional crates that are not built in, for example `ring` and `quinn`. A scanner can report them although the program does not hold them.

No file is signed with a certificate, and there is no build attestation. The app for macOS has an ad-hoc signature. It shows that the app is complete, not who made it.

## Where things are

| | Windows | macOS | Linux |
|---|---|---|---|
| Data folder, if the user chooses no other | see below | `~/Library/Application Support/easy_harvest` | `~/.local/share/easy_harvest` |
| Settings folder: `bootstrap.json`, which names the data folder | `%APPDATA%\easy_harvest` | `~/Library/Application Support/easy_harvest` | `~/.config/easy_harvest` |
| Log: one file per day, the last 14 are kept | `%LOCALAPPDATA%\easy_harvest\logs` | `~/Library/Caches/easy_harvest/logs` | `~/.local/state/easy_harvest/logs` |
| Token | Credential Manager, `harvest_api_token.easy_harvest` | Keychain, `easy_harvest` | keyring, `keyring:harvest_api_token@easy_harvest` |
| Start with the computer | registry `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `EasyHarvest` | none | `~/.config/autostart/easy_harvest.desktop` |

On Windows the app suggests the first of these data folders that fits:

1. `EasyHarvest` in the OneDrive of the company (normally `OneDrive - <company>`), if the user is logged in there with a work account and folder 2 or 3 holds no data yet
2. `%USERPROFILE%\OneDrive\EasyHarvest`, if there is a folder named exactly `OneDrive`
3. `%APPDATA%\easy_harvest`

No log is written while the log folder lies inside the data folder. If the log cannot be created, the settings say so below the data folder.
