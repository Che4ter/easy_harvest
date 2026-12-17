#!/usr/bin/env bash
# Usage: prune-prereleases.sh <stable-tag> < release-tags
#
# Reads release tag names on stdin and prints, one per line, every tag of the exact form
# vMAJOR.MINOR.PATCH-beta.N (N >= 1, no leading zeros) whose MAJOR.MINOR.PATCH is <= that
# of <stable-tag>. Components are compared numerically, one at a time. Exits 2 unless
# <stable-tag> is exactly vMAJOR.MINOR.PATCH.
set -euo pipefail

stable_re='^v(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})$'
beta_re='^v(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})\.(0|[1-9][0-9]{0,8})-beta\.[1-9][0-9]*$'

if [[ $# -ne 1 || ! $1 =~ $stable_re ]]; then
    echo "usage: $0 vMAJOR.MINOR.PATCH < tags" >&2
    exit 2
fi
s_major=${BASH_REMATCH[1]}
s_minor=${BASH_REMATCH[2]}
s_patch=${BASH_REMATCH[3]}

while IFS= read -r tag || [[ -n $tag ]]; do
    [[ $tag =~ $beta_re ]] || continue
    major=${BASH_REMATCH[1]}
    minor=${BASH_REMATCH[2]}
    patch=${BASH_REMATCH[3]}
    if ((major < s_major ||
        (major == s_major && (minor < s_minor ||
            (minor == s_minor && patch <= s_patch))))); then
        printf '%s\n' "$tag"
    fi
done
