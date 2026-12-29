> **Status (2026-12-29):** history — shipped in 79c9c1b; design of the test versions (update channel)

# Test channel for updates — design

**Date:** 2026-12-17
**Status:** approved by the owner (2026-12-17)
**Size:** small change (short design)

## Why

The owner tests new versions on a Windows laptop. Today that means downloading
the executable by hand and copying it into place. The app's self-update
(download, SHA-256 check, replace, restart) already exists but only offers
stable releases. A test channel lets the owner get a pre-release through the
same update banner.

## Goals

- A setting "Receive test versions" (off by default) in the settings view.
- With it on, the update check offers the highest release, stable or beta.
- Publishing a stable release removes the betas it supersedes.

## Non-goals

- Builds of arbitrary branches from CI (Actions artifacts need a GitHub token
  the app does not have). A test version is always a tagged pre-release.
- Downgrades, including from a beta back to the lower stable version.
- Signed updates (EHSEC-14, planned separately).

## Anti-goals

- A colleague without the setting ever being offered a beta.
- A mistyped tag (e.g. `-bta.1`) becoming an update for anyone.

## Design

- **Tag format.** Exactly `vMAJOR.MINOR.PATCH` (stable) or
  `vMAJOR.MINOR.PATCH-beta.N` (test version, N ≥ 1). Every other tag is ignored by
  the app. The release workflow already publishes a tag containing `-` as a
  GitHub pre-release.
- **Ordering.** SemVer: `1.13.0-beta.1 < 1.13.0-beta.2 < 1.13.0`. `parse_semver`
  (update crate, `release.rs`) returns a version that carries the optional
  beta number; the comparison is "strictly greater" as today.
- **Setting.** `Settings` (core) gains `update_channel: UpdateChannel`
  (`Stable`, the default, or `Test`; stored as `"test"`),
  `#[serde(default, skip_serializing_if = "UpdateChannel::is_stable")]`, so existing
  `settings.json` bytes do not change and older versions ignore the field.
  It lives in `settings.json` and so syncs over OneDrive to all of the
  owner's machines on that data folder (owner: fine). A checkbox in the
  settings view; changing it triggers a new update check.
- **Update check.** Setting off: unchanged (`/releases/latest`, stable only).
  Setting on: `GET /repos/<slug>/releases?per_page=30`, drop drafts, keep
  tags that parse, take the highest; offer it if strictly greater than the
  running version. The running version may itself be a beta
  (`CARGO_PKG_VERSION` = `1.13.0-beta.1` for a beta build). Asset lookup,
  download size cap, checksum and install are reused unchanged.
- **Back to stable.** Turning the setting off leaves the beta installed until
  a higher stable release exists (for `1.13.0-beta.2` that is `1.13.0`).
- **Cleanup.** When the release workflow publishes a stable `vX.Y.Z`, a step
  deletes every pre-release whose version is `≤ X.Y.Z` (GitHub release and
  tag), after the stable release is published. Betas of a higher version stay.
- **Rule.** EHSEC-15 becomes: install only a strictly greater
  `MAJOR.MINOR.PATCH` — stable, or `-beta.N` when the user turned on test
  versions — than the running version; its tests cover beta ordering and that
  a beta is never offered with the setting off.

*(Amended 2026-12-17: an enum instead of a fourth `bool` on `Settings`, which
clippy's `struct_excessive_bools` rejects; same meaning, default off.)*

## Approaches considered

| | Source of test versions | Trade-off |
|---|---|---|
| **A (chosen)** | Tagged pre-releases on GitHub | reuses the release workflow, assets and checksum; needs a tag per test build |
| B | CI artifacts of any branch | no tag needed, but artifact downloads need a GitHub token in the app — ruled out |

Tag label: `-beta.N` only (owner's question rc vs beta): already used in the
release workflow's comment, and "rc" would promise that exactly this build
ships, which intermediate test builds do not.

## Left to the builder

- Checkbox wording and placement in the settings view.
- How the cleanup step lists and deletes releases (`gh` CLI in the workflow
  is fine; least-privilege `permissions`, zizmor clean).
- Tests: `parse_semver` beta cases, channel selection with the setting on and
  off against the stub server, settings round trip without the field.
