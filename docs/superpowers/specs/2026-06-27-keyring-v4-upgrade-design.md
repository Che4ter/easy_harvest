> **Status (2026-12-16):** history — design of the keyring v3 to v4 upgrade

# keyring v3 → v4 Upgrade Design

**Date:** 2026-06-27

## Goal

Upgrade `keyring` from `3.6.3` to `4.x` to eliminate the obsolete-feature warnings and track the maintained release.

## Current Usage

Three call sites, two files:

| File | Call |
|------|------|
| `src/state/settings.rs` | `Entry::new`, `get_password`, `set_password` |
| `src/app/settings.rs` | `Entry::new`, `delete_credential` |

All calls follow the same pattern: `Entry::new(...).ok().and_then(|e| e.method().ok())` — errors are silently swallowed, with a file-based fallback for `load_token`/`save_token`.

## What Changes in v4

- The three platform feature flags (`sync-secret-service`, `apple-native`, `windows-native`) are removed; v4 auto-selects the correct OS backend at compile time with no feature flags required.
- The core API (`Entry::new`, `get_password`, `set_password`, `delete_credential`) is unchanged — no source file edits expected.
- The `[target.*.dependencies]` blocks for keyring in `Cargo.toml` can be collapsed: the platform-specific entries exist solely to set feature flags that no longer exist.

## Changes Required

**`Cargo.toml`:**
1. Bump top-level `keyring = "3"` → `keyring = "4"`
2. Remove the three platform-specific `keyring` entries:
   - `[target.'cfg(target_os = "linux")'.dependencies]` keyring line (features = ["sync-secret-service"])
   - `[target.'cfg(target_os = "macos")'.dependencies]` keyring line (features = ["apple-native"])
   - `[target.'cfg(target_os = "windows")'.dependencies]` keyring line (features = ["windows-native"])

**Source files:** No changes expected. If `cargo build` reveals a broken call site, fix it.

## Out of Scope

- Changing error handling strategy (errors still silently swallowed with fallback)
- Removing the file-based token fallback
- Testing on macOS/Windows (tested on Linux dev machine; v4 auto-selection is designed to be drop-in)
