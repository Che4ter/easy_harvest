#!/usr/bin/env bash
# The local quality gate; CI runs the same steps (.github/workflows/ci.yml). Stops at the first failure.
# Needs: rustfmt, clippy, jq (hook test), the x86_64-pc-windows-gnu target (+ mingw linker), cargo-deny
#   (cargo install --locked cargo-deny@0.22.3).
set -euo pipefail
cd "$(dirname "$0")/.."

step() { printf '\n==> %s\n' "$*"; }

step "cargo fmt --check"
cargo fmt --check

step "cargo clippy --all-targets --locked -- -D warnings"
cargo clippy --all-targets --locked -- -D warnings

step "cargo clippy --all-targets --locked --target x86_64-pc-windows-gnu -- -D warnings"
cargo clippy --all-targets --locked --target x86_64-pc-windows-gnu -- -D warnings

step "disallowed paths in clippy.toml resolve"
scripts/check-disallowed.sh

step "cargo test --locked"
cargo test --locked

step "clippy-feedback hook test"
scripts/test-clippy-feedback.sh

step "cargo deny check"
cargo deny check

printf '\nquality gate: all steps passed\n'
