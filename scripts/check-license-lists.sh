#!/usr/bin/env bash
# Usage: check-license-lists.sh [<folder>]   (default: the repository)
#
# The lists that belong together say the same:
# - the licenses cargo-deny allows (`allow` in deny.toml) and those the license file of a release
#   accepts (`accepted` in about.toml), both for every crate alike;
# - the platforms of the license file (`targets` in about.toml) and of the SBOMs (scripts/sbom.sh).
# Exits 1 and shows the difference otherwise.
set -euo pipefail
cd "${1:-$(dirname "$0")/..}"

fail() {
    echo "check-license-lists: $1" >&2
    exit 1
}

# list <key> <file>: the strings of the array `key = [ ... ]`, one per line. The array may lie on
# one line or on many; a comment ends at the line's end.
list() {
    local found
    found=$(sed -E 's/^(([^"#]|"[^"]*")*)#.*/\1/' "$2" \
        | awk -v key="$1" '$0 ~ "^" key "[[:space:]]*=[[:space:]]*\\[" { on = 1 } on { print } /\]/ { on = 0 }' \
        | { grep -oE '"[^"]*"' || true; } | tr -d '"' | LC_ALL=C sort)
    if [[ -z $found ]]; then fail "no list '$1' in $2"; fi
    printf '%s\n' "$found"
}

# same <what> <name> <list> <name> <list>
same() {
    if ! diff --label "$2" --label "$4" -u <(printf '%s\n' "$3") <(printf '%s\n' "$5"); then
        fail "$2 and $4 name different $1"
    fi
    echo "check-license-lists: $2 and $4 name the same $(wc -l <<<"$3") $1"
}

# Licenses for a single crate would be in one of the files only.
if grep -nE '^[[:space:]]*(exceptions[[:space:]]*=|\[\[licenses\.(exceptions|clarify)\]\])' deny.toml; then
    fail "deny.toml has a rule for a single crate; allow its license for all, in about.toml too"
fi
# Anywhere in a line: a crate can have its own list as `crate = { accepted = [...] }`.
if [[ $(grep -vE '^[[:space:]]*#' about.toml | grep -cE 'accepted[[:space:]]*=') != 1 ]]; then
    fail "about.toml has more than one 'accepted' list, or none"
fi

allowed=$(list allow deny.toml)
accepted=$(list accepted about.toml)
same licenses deny.toml "$allowed" about.toml "$accepted"

targets=$(list targets about.toml)
sbom=$(sed -nE 's/^sbom ([^ ]+) .*/\1/p' scripts/sbom.sh | LC_ALL=C sort)
same platforms about.toml "$targets" scripts/sbom.sh "$sbom"
