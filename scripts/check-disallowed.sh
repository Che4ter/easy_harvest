#!/usr/bin/env bash
# Proves every path in clippy.toml's disallowed-methods/-types resolves: clippy silently ignores
# a path it cannot resolve, so a typo or a moved item would turn a ban into nothing.
# Compiles scripts/clippy-probe under the root clippy.toml and requires one diagnostic per path.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD

paths=$(sed -n 's/.*{ *path *= *"\([^"]*\)".*/\1/p' clippy.toml | sort -u)
[[ -n $paths ]] || { echo "check-disallowed: no paths found in clippy.toml" >&2; exit 1; }

out=$(CLIPPY_CONF_DIR=$ROOT CARGO_TARGET_DIR=$ROOT/target/clippy-probe \
    cargo clippy --locked --manifest-path scripts/clippy-probe/Cargo.toml \
    --message-format=short -- -W clippy::disallowed_methods -W clippy::disallowed_types 2>&1 || true)

missing=0
while IFS= read -r p; do
    if ! grep -qF "\`$p\`" <<<"$out" || ! grep -F "\`$p\`" <<<"$out" | grep -q disallowed; then
        echo "check-disallowed: clippy did not report \`$p\`; the path does not resolve or the probe misses it" >&2
        missing=1
    fi
done <<<"$paths"
if (( missing )); then
    echo "$out" | tail -40 >&2
    exit 1
fi
echo "check-disallowed: all $(wc -l <<<"$paths") banned paths resolve"
