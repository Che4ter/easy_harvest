#!/usr/bin/env bash
# Usage: prepare-release.sh <tag> <notes-file>
#
# Writes the notes of the release <tag> to <notes-file> and prints `latest=true` or `latest=false`
# for the output of the workflow step. Needs `gh` with write access: only then the list of
# releases names the drafts too.
#
# Notes that the release has already stay: somebody wrote them by hand, into a draft made before
# the tag was pushed or into the release. Those of a test version begin with a sentence that leads
# to the normal version.
#
# Any failure of `gh` ends the script: without the list a fix for an older version would become
# "Latest", which the app offers to everybody.
set -euo pipefail

tag=$1
notes=$2

releases=$(gh release list --limit 200 --json tagName,isDraft,isPrerelease \
    --jq '.[] | "\(.tagName) \(if .isDraft or .isPrerelease then "other" else "stable" end)"')

: > "$notes"
if grep -qxF "$tag" <<< "$(cut -d ' ' -f 1 <<< "$releases")"; then
    gh release view "$tag" --json body --jq .body | tr -d '\r' > "$notes"
fi
if ! grep -q '[^[:space:]]' "$notes"; then
    # The notes of a stable version start at the previous stable one: its betas get deleted.
    # No empty array: the bash of macOS (3.2) takes it for an unset variable.
    exclude=''
    if [[ $tag != *-* ]]; then exclude='*-*'; fi
    previous=$(git describe --tags --abbrev=0 --exclude "$exclude" HEAD^ 2>/dev/null || true)
    git log "${previous:+$previous..}HEAD" --pretty='tformat:- %s' > "$notes"
fi
if [[ $tag == *-* ]]; then
    hint="This is a test version. The normal version is at https://github.com/$GH_REPO/releases/latest"
    if ! grep -qF "$hint" "$notes"; then
        written=$(< "$notes")
        printf '%s\n\n%s\n' "$hint" "$written" > "$notes"
    fi
fi

# A fix for an older version must not become "Latest".
newest=$({ sed -n 's/ stable$//p' <<< "$releases"; echo "$tag"; } |
    grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' | sort -V | tail -n 1 || true)
if [[ $newest == "$tag" ]]; then echo "latest=true"; else echo "latest=false"; fi
