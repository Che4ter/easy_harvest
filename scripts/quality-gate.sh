#!/usr/bin/env bash
# The local quality gate; CI runs the same steps (.github/workflows/ci.yml). Stops at the first failure.
# Needs: rustfmt, clippy, jq (hook test), the x86_64-pc-windows-gnu target (+ mingw linker), cargo-deny
#   (cargo install --locked cargo-deny@0.22.3), cargo-shear (cargo install cargo-shear --version 1.14.1
#   --locked), uvx (optional; the zizmor and shellcheck steps are skipped without it), cargo-about and
#   cargo-cyclonedx (optional; the step with the license texts and the SBOM is skipped without them;
#   versions and commands in the CI job `documents`).
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n==> %s\n' "$*"; }

step "cargo fmt --check"
cargo fmt --check

# CARGO_BUILD_WARNINGS=deny fails the step on a cargo lint (`missing_lints_inheritance`,
# `unused_dependencies`); `-D warnings` reaches only rustc and clippy (RSDEP-07).
step "CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked -- -D warnings"
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked -- -D warnings

step "CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-gnu -- -D warnings"
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked --target x86_64-pc-windows-gnu -- -D warnings

# `--all-targets` turns the `test-utils` features on, which hides what only tests use.
step "CARGO_BUILD_WARNINGS=deny cargo check --workspace --locked"
CARGO_BUILD_WARNINGS=deny cargo check --workspace --locked

# RUSTDOCFLAGS="-D warnings" turns a broken intra-doc link or a rustdoc lint into a failure.
step "RUSTDOCFLAGS=-D warnings cargo doc --workspace --no-deps --locked"
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked

step "disallowed paths in clippy.toml resolve"
scripts/check-disallowed.sh

step "core clippy.toml repeats the root's, its bans resolve"
scripts/check-disallowed.sh crates/easy_harvest_core/clippy.toml

step "core dependency boundary (host and Windows target)"
scripts/check-core-deps.sh

step "check-disallowed extraction test"
scripts/test-check-disallowed.sh

step "cargo test --workspace --locked"
cargo test --workspace --locked

step "a budget line rises only with its reason"
scripts/check-budgets.sh

step "clippy-feedback hook test"
scripts/test-clippy-feedback.sh

# Pinned like the CI job `linux`; 1.14.1 was published to crates.io on 2026-11-13.
step "cargo shear (unused dependencies)"
cargo shear --locked --deny-warnings

step "cargo deny check"
cargo deny check

step "cargo deny check (scripts/clippy-probe lockfile)"
cargo deny --manifest-path scripts/clippy-probe/Cargo.toml --config deny.toml check

step "deny.toml, about.toml and sbom.sh name the same licenses and platforms"
scripts/check-license-lists.sh

# Pinned like the CI job `documents`. Fedora's own Rust has no notices of the standard library, so
# the first script needs a toolchain from rustup.
step "license texts and SBOM of a release"
if cargo about --version >/dev/null 2>&1 && cargo cyclonedx --version >/dev/null 2>&1; then
    documents=$(mktemp -d)
    trap 'rm -rf "$documents"' EXIT
    scripts/third-party-licenses.sh "$documents"
    scripts/sbom.sh "$documents"
else
    echo "skipped: cargo-about or cargo-cyclonedx missing"
fi

# Pinned like the CI job `zizmor`; 1.33.1 was published to PyPI on 2026-11-22.
step "zizmor .github/workflows"
if command -v uvx >/dev/null 2>&1; then
    uvx zizmor@1.33.1 .github/workflows
else
    echo "skipped: uvx missing"
fi

# Pinned like the CI job `linux`; shellcheck-py 0.11.0.1 (ShellCheck 0.11.0) was published to PyPI
# on 2025-08-09 (0.12.0.1 followed on 2026-12-16, too new).
step "shellcheck scripts and hook"
if command -v uvx >/dev/null 2>&1; then
    uvx --from shellcheck-py==0.11.0.1 shellcheck scripts/*.sh .claude/hooks/clippy-feedback.sh
else
    echo "skipped: uvx missing"
fi

printf '\nquality gate: all steps passed\n'
