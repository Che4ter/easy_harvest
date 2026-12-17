#!/usr/bin/env bash
# Proves every path in a clippy.toml's disallowed-methods/-types resolves: clippy silently ignores
# a path it cannot resolve, so a typo or a moved item would turn a ban into nothing.
# Compiles scripts/clippy-probe under the given clippy.toml (default: the root's) and requires one
# diagnostic per path. A member's clippy.toml replaces the root's for that crate, so for any file
# but the root's it first checks that the file repeats every root key and every root ban.
#
#   check-disallowed.sh [<clippy.toml>]       superset check (non-root file), then the probe
#   check-disallowed.sh --extract-only <file>  print the banned paths of <file>
#   check-disallowed.sh --superset-only <base> <file>  only the superset check of <file> over <base>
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

# settings <clippy.toml>: one normalised line per top-level setting other than a disallowed-*
# array, `key=value` with the whitespace outside strings and the comments removed, sorted. A
# setting that spans lines (an array of strings) is one line, so every line of it is compared.
settings() {
    awk '
        {
            line = $0; out = ""; instr = 0
            for (i = 1; i <= length(line); i++) {
                c = substr(line, i, 1)
                if (instr) { out = out c; if (c == q) instr = 0; continue }
                if (c == "#") break
                if (c == "\"" || c == sq) { q = c; instr = 1; out = out c; continue }
                if (c ~ /[[:space:]]/) continue
                if (c == "[" || c == "{") depth++
                else if (c == "]" || c == "}") {
                    depth--
                    # Trailing comma, also when it ended the previous line.
                    if (substr(out, length(out)) == "," ) out = substr(out, 1, length(out) - 1)
                    else if (out == "" && substr(entry, length(entry)) == ",") entry = substr(entry, 1, length(entry) - 1)
                }
                out = out c
            }
            if (!open) {
                if (out !~ /^[a-z][a-z0-9-]*=/) { depth = 0; next }
                skip = (out ~ /^disallowed-(methods|types)=/)
                entry = ""
                open = 1
            }
            if (!skip) entry = entry out
            if (depth <= 0) { open = 0; depth = 0; if (!skip) print entry }
        }' sq="'" "$1" | LC_ALL=C sort -u
}

# check_superset <base> <file>: every setting of <base> other than a disallowed-* array appears
# in <file> (compared as a whole, over all its lines), and every banned path of <base> is banned
# in <file>. Prints what is missing on stderr and returns 1.
check_superset() {
    local base=$1 file=$2 base_paths file_paths missing missing_keys
    base_paths=$(extract_paths "$base") || return 1
    file_paths=$(extract_paths "$file") || return 1
    missing=$(LC_ALL=C comm -23 <(echo "$base_paths") <(echo "$file_paths"))
    missing_keys=$(LC_ALL=C comm -23 <(settings "$base") <(settings "$file"))
    if [[ -n $missing || -n $missing_keys ]]; then
        echo "check-disallowed: $file does not repeat everything of $base (it replaces that file):" >&2
        local line
        while IFS= read -r line; do
            [[ -z $line ]] || echo "  missing ban: $line" >&2
        done <<<"$missing"
        while IFS= read -r line; do
            [[ -z $line ]] || echo "  missing key: $line" >&2
        done <<<"$missing_keys"
        return 1
    fi
}

usage() {
    echo "usage: check-disallowed.sh [<clippy.toml> | --extract-only <clippy.toml> | --superset-only <base> <clippy.toml>]" >&2
    exit 2
}
case ${1:-} in
    --extract-only)
        [[ $# -eq 2 ]] || usage
        extract_paths "$2"
        exit
        ;;
    --superset-only)
        [[ $# -eq 3 ]] || usage
        check_superset "$2" "$3"
        exit
        ;;
    -*) usage ;;
esac
[[ $# -le 1 ]] || usage

ROOT=$(cd "$(dirname "$0")/.." && pwd)
conf=${1:-$ROOT/clippy.toml}
[[ $(basename "$conf") == clippy.toml && -f $conf ]] || {
    echo "check-disallowed: $conf is not a clippy.toml" >&2
    exit 2
}
# Absolute before the `cd`: a relative argument names a file of the caller's directory.
conf_dir=$(cd "$(dirname "$conf")" && pwd)
conf=$conf_dir/clippy.toml
cd "$ROOT"
if [[ $conf_dir != "$ROOT" ]]; then
    check_superset clippy.toml "$conf"
fi
paths=$(extract_paths "$conf")

# One target directory per configuration: clippy does not re-lint when only CLIPPY_CONF_DIR changes.
target=$ROOT/target/clippy-probe/$(tr / _ <<<"${conf_dir#"$ROOT"}")
out=$(CLIPPY_CONF_DIR=$conf_dir CARGO_TARGET_DIR=$target \
    cargo clippy --locked --manifest-path scripts/clippy-probe/Cargo.toml \
    --message-format=short -- -W clippy::disallowed_methods -W clippy::disallowed_types 2>&1 || true)

missing=0
while IFS= read -r p; do
    # No `grep | grep -q` here: under pipefail the early exit of `grep -q` can SIGPIPE the
    # first grep and fail the pipeline although the line matched.
    hits=$(grep -F "\`$p\`" <<<"$out" || true)
    if ! grep -q disallowed <<<"$hits"; then
        echo "check-disallowed: clippy did not report \`$p\` under $conf; the path does not resolve or the probe misses it" >&2
        missing=1
    fi
done <<<"$paths"
if (( missing )); then
    echo "$out" | tail -40 >&2
    exit 1
fi
echo "check-disallowed: all $(wc -l <<<"$paths") banned paths of ${conf#"$ROOT"/} resolve"
