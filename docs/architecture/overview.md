> **Status (2026-12-26):** current — introduction, constraints and context of easy_harvest (arc42 chapters 1 to 3).

# Overview

## 1 Introduction and goals

easy_harvest is a desktop app for time tracking against the Harvest service
(https://www.getharvest.com). It shows the day's time entries, runs a
work-day timer (start, break, end), books time to projects and tasks, and
computes overtime, holiday and project-budget statistics. Overtime and vacation use the pensum of
each day: a pensum change has a date, and the changes form a history
([ADR-0007](../decisions/0007-pensum-history.md)). The data folder holds what
was entered, and the balances are calculated from it and from Harvest
([ADR-0008](../decisions/0008-shared-files-hold-facts.md)). A team-lead view
lists team members and can show a member's entries (impersonation).

It is one Cargo package with a library (`easy_harvest`) and a binary of the
same name. The binary only starts the app; everything else lives in the library.

## 2 Architecture constraints

- Rust 1.100, edition 2024; GUI framework iced 0.14, started with
  `iced::daemon` so the process stays alive when the window is closed.
- Targets Linux, Windows and macOS; platform code sits behind `cfg` (autostart,
  tray, data directory).
- Local data is plain JSON files in a data directory; there is no database
  and no server of its own.
- The app updates itself from GitHub releases.

## 3 Context and scope

| Neighbour | Direction | What |
|---|---|---|
| User | in/out | the iced window, the system tray menu |
| Harvest API (`api.harvestapp.com/v2`) | out | time entries, timers, projects, budgets, users, company |
| Harvest ID (`id.getharvest.com/api/v2/accounts`) | out | the accounts of a token, when the user connects |
| GitHub releases API and release assets | out | update check, download of the new binary and its SHA-256 digest |
| OS keyring | in/out | the Harvest API token |
| Data directory (JSON files) | in/out | settings, pensum and vacation, work days, favorites, templates, caches (see [building-blocks.md](building-blocks.md)) |
| OS autostart and desktop integration | out | autostart entry, freedesktop icon |
| Default browser | out | opens the releases page and Harvest links |
