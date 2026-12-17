#!/usr/bin/env bash
# Usage: apply-release-version.sh <tag> [<root>]
#
# The pushed release tag is the single source of the release version. Writes the tag minus
# its leading "v" into [workspace.package] version of <root>/Cargo.toml and into the
# Cargo.lock entries of the workspace members (the packages named easy_harvest or
# easy_harvest_*), so a --locked build works. <root> defaults to the current directory.
# Exits 2 unless <tag> is exactly vMAJOR.MINOR.PATCH or vMAJOR.MINOR.PATCH-beta.N
# (N >= 1, no leading zeros). Nothing is committed; the workflow does this on its own checkout.
set -euo pipefail

num='(0|[1-9][0-9]{0,8})'
tag_re="^v${num}\\.${num}\\.${num}(-beta\\.[1-9][0-9]{0,8})?\$"

if [[ $# -lt 1 || $# -gt 2 || ! $1 =~ $tag_re ]]; then
    echo "usage: $0 vMAJOR.MINOR.PATCH[-beta.N] [root]" >&2
    exit 2
fi
version=${1#v}
root=${2:-.}

# Rewrites the `version = "..."` line that follows a line matching the awk regex $2, up to
# the next table header. Every match is rewritten, and no match at all is an error.
rewrite() {
    local file=$1 anchor=$2 tmp
    [[ -f $file ]] || { echo "missing $file" >&2; exit 1; }
    tmp=$(mktemp)
    # ENVIRON, not -v: -v would process the backslashes of the anchor.
    ANCHOR=$anchor VERSION=$version awk '
        /^\[/ { armed = 0 }
        $0 ~ ENVIRON["ANCHOR"] { armed = 1; hit++ }
        armed && /^version = "/ { print "version = \"" ENVIRON["VERSION"] "\""; armed = 0; next }
        { print }
        END { exit hit == 0 ? 3 : 0 }
    ' "$file" >"$tmp" || { rm -f "$tmp"; echo "no match in $file" >&2; exit 1; }
    mv "$tmp" "$file"
}

rewrite "$root/Cargo.toml" '^\[workspace\.package\]$'
rewrite "$root/Cargo.lock" '^name = "easy_harvest(_[a-z]+)?"$'
