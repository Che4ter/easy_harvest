#!/usr/bin/env bash
# Usage: check-license-lists.sh [<deny.toml> <about.toml>]
#
# The licenses cargo-deny allows (`allow` in deny.toml) and those the license file of a release
# accepts (`accepted` in about.toml) are the same. Exits 1 and shows the difference otherwise.
set -euo pipefail
cd "$(dirname "$0")/.."

# list <key> <file>: the strings of the top-level or table array `key = [ ... ]`, one per line.
list() {
    local found
    found=$(sed -n "/^$1 = \\[/,/^\\]/p" "$2" | sed -nE 's/^[[:space:]]*"([^"]+)".*/\1/p' | LC_ALL=C sort)
    if [[ -z $found ]]; then
        echo "check-license-lists: no list '$1' in $2" >&2
        exit 1
    fi
    printf '%s\n' "$found"
}

deny=${1:-deny.toml}
about=${2:-about.toml}
allowed=$(list allow "$deny")
accepted=$(list accepted "$about")
if ! diff --label "$deny" --label "$about" -u <(printf '%s\n' "$allowed") <(printf '%s\n' "$accepted"); then
    echo "check-license-lists: $deny and $about name different licenses" >&2
    exit 1
fi
echo "check-license-lists: $deny and $about name the same $(wc -l <<<"$allowed") licenses"
