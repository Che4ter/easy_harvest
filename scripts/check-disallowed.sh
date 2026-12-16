#!/usr/bin/env bash
# Proves every path in clippy.toml's disallowed-methods/-types resolves: clippy silently ignores
# a path it cannot resolve, so a typo or a moved item would turn a ban into nothing.
# Compiles scripts/clippy-probe under the root clippy.toml and requires one diagnostic per path.
set -euo pipefail

# extract_paths <clippy.toml>: prints the banned paths, sorted and unique, or prints the reason on
# stderr and returns 1.
#
# Extraction without a TOML parser (the CI image's python 3.10 has no tomllib), so every shape it
# cannot read fails loudly instead of being skipped:
# - `path = "…"` is found anywhere on a line, so a `{ … }` entry may span lines (a TOML basic
#   string cannot span lines, so the key and its value always share one);
# - a `path` key whose value is not a double-quoted string fails the count check below;
# - a plain-string entry (`"a::b"`, which clippy accepts) inside a disallowed-* array fails, also
#   when the whole array is on one line. The awk scans characters from the array's `[`: a `"` at
#   brace depth 0 starts a plain string (`'…'` literal strings count too, they have no escapes);
#   strings inside `{ … }` and `#` comments are skipped.
extract_paths() {
    local file=$1 toml all_paths n_keys n_found plain
    toml=$(grep -v '^[[:space:]]*#' "$file" || true)
    all_paths=$(grep -oE '(^|[{,[:space:]])path[[:space:]]*=[[:space:]]*"[^"]*"' <<<"$toml" \
        | sed -E 's/.*"([^"]*)"$/\1/' || true)
    n_keys=$(grep -oE '(^|[{,[:space:]])"?path"?[[:space:]]*=' <<<"$toml" | wc -l || true)
    n_found=$(grep -c . <<<"$all_paths" || true)
    if (( n_keys != n_found )); then
        echo "check-disallowed: $file has $n_keys \`path\` keys but $n_found are \`path = \"…\"\`;" \
            "write each as a double-quoted string" >&2
        return 1
    fi
    plain=$(awk '
        /^[[:space:]]*#/ { next }
        {
            line = $0
            if (!inside) {
                if (line !~ /^[[:space:]]*disallowed-(methods|types)[[:space:]]*=/) next
                sub(/^[^=]*=[[:space:]]*/, "", line)
                inside = 1; depth = 0
                if (sub(/^\[/, "", line) == 0) next
            }
            instr = 0; start = 0
            for (i = 1; i <= length(line); i++) {
                c = substr(line, i, 1)
                if (instr) { if (c == q) instr = 0; continue }
                if (c == "#") break
                if (c == "\"" || c == sq) { q = c; instr = 1; if (depth == 0) plain_hit = 1; continue }
                if (c == "{") depth++
                else if (c == "}") depth--
                else if (c == "]" && depth == 0) { inside = 0; break }
            }
            if (plain_hit) { print file ":" FNR ": " $0; plain_hit = 0 }
        }' file="$file" sq="'" "$file")
    if [[ -n $plain ]]; then
        echo "check-disallowed: plain-string entries; write each as { path = \"…\", reason = \"…\" }:" >&2
        echo "$plain" >&2
        return 1
    fi
    LC_ALL=C sort -u <<<"$all_paths" | grep . || {
        echo "check-disallowed: no paths found in $file" >&2
        return 1
    }
}

usage() { echo "usage: check-disallowed.sh [--extract-only <clippy.toml>]" >&2; exit 2; }
case ${1:-} in
    --extract-only)
        [[ $# -eq 2 ]] || usage
        extract_paths "$2"
        exit
        ;;
    "") ;;
    *) usage ;;
esac
[[ $# -eq 0 ]] || usage

cd "$(dirname "$0")/.."
ROOT=$PWD
paths=$(extract_paths clippy.toml)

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
