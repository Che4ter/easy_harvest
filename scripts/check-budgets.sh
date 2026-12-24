#!/usr/bin/env bash
# A number in a budget file may rise only with its reason behind it: `<name> <numbers>  # <why>`.
#
#   check-budgets.sh [<main>]   compares the budget files with those where HEAD left <main>
#                               (origin/main); on <main> itself with those one commit before
#
# A new line counts as a rise from 0, and the reason of an earlier rise is none for the next one. A
# budget file that is new since then is not compared. Whether a reason is good, a reviewer says.
set -euo pipefail
main=${1:-origin/main}
cd "$(git rev-parse --show-toplevel)"

base=$(git merge-base "$main" HEAD) || { echo "no common commit with $main: fetch it" >&2; exit 2; }
[ "$base" != "$(git rev-parse HEAD)" ] || base=$(git rev-parse HEAD^1)

status=0
for file in structure-budget.txt expect-budget.txt; do
    git cat-file -e "$base:$file" 2>/dev/null || continue
    git show "$base:$file" | awk -v file="$file" '
        {
            reason = index($0, "#") ? substr($0, index($0, "#") + 1) : ""
            sub(/#.*/, "")
            gsub(/^[ \t]+|[ \t]+$/, "", reason)
        }
        NF == 0 { next }
        FILENAME == "-" { now[$1] = $2; target[$1] = $3; why[$1] = reason; next }
        ($2 + 0 > now[$1] + 0 || $3 + 0 > target[$1] + 0) && (reason == "" || reason == why[$1]) {
            printf "%s: \"%s %d %d\" is above \"%s %d %d\": write the reason of this rise behind it, # <why>\n", \
                file, $1, $2, $3, $1, now[$1], target[$1]
            failed = 1
        }
        END { exit failed }
    ' - "$file" || status=1
done
exit "$status"
