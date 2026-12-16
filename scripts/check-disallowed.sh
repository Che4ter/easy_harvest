#!/usr/bin/env bash
# Proves every path in clippy.toml's disallowed-methods/-types resolves: clippy silently ignores
# a path it cannot resolve, so a typo or a moved item would turn a ban into nothing.
# Compiles scripts/clippy-probe under the root clippy.toml and requires one diagnostic per path.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD

# Extraction without a TOML parser (the CI image's python 3.10 has no tomllib), so every shape it
# cannot read fails loudly instead of being skipped:
# - `path = "…"` is found anywhere on a line, so a `{ … }` entry may span lines (a TOML basic
#   string cannot span lines, so the key and its value always share one);
# - a `path` key whose value is not a double-quoted string fails the count check below;
# - a plain-string entry (`"a::b"`, which clippy accepts) inside a disallowed-* array fails.
toml=$(grep -v '^[[:space:]]*#' clippy.toml || true)
all_paths=$(grep -oE '(^|[{,[:space:]])path[[:space:]]*=[[:space:]]*"[^"]*"' <<<"$toml" \
    | sed -E 's/.*"([^"]*)"$/\1/' || true)
n_keys=$(grep -oE '(^|[{,[:space:]])"?path"?[[:space:]]*=' <<<"$toml" | wc -l || true)
n_found=$(grep -c . <<<"$all_paths" || true)
if (( n_keys != n_found )); then
    echo "check-disallowed: clippy.toml has $n_keys \`path\` keys but $n_found are \`path = \"…\"\`;" \
        "write each as a double-quoted string" >&2
    exit 1
fi
plain=$(awk '/^[[:space:]]*#/ { next }
             /^[[:space:]]*disallowed-(methods|types)[[:space:]]*=/ { inside = 1; next }
             inside && /^[[:space:]]*\]/ { inside = 0 }
             inside && /^[[:space:]]*"/ { print "clippy.toml:" FNR ": " $0 }' clippy.toml)
if [[ -n $plain ]]; then
    echo "check-disallowed: plain-string entries; write each as { path = \"…\", reason = \"…\" }:" >&2
    echo "$plain" >&2
    exit 1
fi
paths=$(sort -u <<<"$all_paths")
[[ -n $paths ]] || { echo "check-disallowed: no paths found in clippy.toml" >&2; exit 1; }

out=$(CLIPPY_CONF_DIR=$ROOT CARGO_TARGET_DIR=$ROOT/target/clippy-probe \
    cargo clippy --locked --manifest-path scripts/clippy-probe/Cargo.toml \
    --message-format=short -- -W clippy::disallowed_methods -W clippy::disallowed_types 2>&1 || true)

missing=0
while IFS= read -r p; do
    # No `grep | grep -q` here: under pipefail the early exit of `grep -q` can SIGPIPE the
    # first grep and fail the pipeline although the line matched.
    hits=$(grep -F "\`$p\`" <<<"$out" || true)
    if ! grep -q disallowed <<<"$hits"; then
        echo "check-disallowed: clippy did not report \`$p\`; the path does not resolve or the probe misses it" >&2
        missing=1
    fi
done <<<"$paths"
if (( missing )); then
    echo "$out" | tail -40 >&2
    exit 1
fi
echo "check-disallowed: all $(wc -l <<<"$paths") banned paths resolve"
