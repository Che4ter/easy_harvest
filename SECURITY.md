# Security

## Report a problem

Report a security problem in private: [open a private report on GitHub](https://github.com/Che4ter/easy_harvest/security/advisories/new) (repository page → **Security** → **Report a vulnerability**). You need a GitHub account. Please do not open a public issue for it.

Useful details: the version (at the end of the Settings page), the system, the steps, and what an attacker gains. Leave out tokens and the data of real people.

A fix is published as a new release. Older versions are not changed.

## What the app keeps, and where

The paths per system are in the [README](README.md#where-things-are).

| What | Where | Notes |
|---|---|---|
| Harvest Personal Access Token | the credential store of the system | never in a file. If the store refuses it, the app keeps it in memory until it is closed |
| Settings: Harvest account ID and web address, weekly hours, vacation days, carryover, pensum history, overtime adjustments with their reasons | data folder, JSON files | |
| Work days: start, breaks and end of each day | data folder, `work_days/` | |
| Favorites, entry templates with their notes, project budgets | data folder, JSON files | |
| Team lead mode: names and Harvest user IDs of the members, their pensum, vacation days, first work day, carryover and adjustments with reasons | data folder, `team_settings.json` | entered by the team lead |
| Projects, clients and tasks you can book on | data folder, `cache/` | |
| For Harvest administrators: name, e-mail address, weekly capacity and status of the company's Harvest users | data folder, `cache/company_users.json` | loaded when an administrator opens the Settings or Team page, also without team lead mode; renewed after 24 hours at the next such visit |
| Path of the data folder | settings folder, `bootstrap.json` | |
| Log: errors and warnings with file paths; no token and no answers from Harvest | log folder, 14 daily files | |

- The files are **not encrypted**. On Linux and macOS the app creates its data files and folders for the user alone (0600 and 0700). On Windows the rights of the folder apply.
- If the data folder is synced (OneDrive, Dropbox), all of it except the token goes to that service. On Windows the suggested folder lies in OneDrive if there is a folder named exactly `OneDrive`. The folder of a company account has another name and is not suggested.
- Harvest time entries are held in memory only.
- A file that cannot be read is kept beside the new one as `*.json.corrupt`.
- **Settings → Log out** deletes the token, the account ID, the web address and both caches. The other files stay.

## What it sends, and to whom

There is no telemetry and no server of this project. The app itself talks to two services, only over HTTPS and with certificates checked:

| To | What | When |
|---|---|---|
| Harvest, `api.harvestapp.com` | the token and account ID with every request; the time entries you create, change or delete, with their notes; the user IDs and dates of the entries it reads, in team lead mode also those of the members | while you use the app |
| GitHub, `api.github.com`, `github.com` and its download server | the version of the app, and like every request the IP address. Nothing from Harvest and no name | the update check at the start and once a day, and the download you start |

On Windows and Linux the file `updates-off` beside the program stops all requests to GitHub ([README](README.md#for-it-departments)).

## Updates, and what is missing

- An update is installed only when the user asks for it. Its SHA-256 checksum must match the one GitHub names for the file.
- The programs and the updates are **not signed with a certificate**, and there is no build attestation. The ad-hoc signature of the app for macOS shows only that the app is complete, not who made it. The checksum comes from GitHub like the file, so it finds a damaged download but does not prove who built it.
- A release holds a list of its components (CycloneDX) per system and their license texts. The list is made from the lockfile: it also names some optional crates that are not built in, for example `ring` and `quinn`.
- Known vulnerabilities in the dependencies are looked up with `cargo deny` at every change and once a week.
