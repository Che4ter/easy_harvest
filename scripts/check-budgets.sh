#!/usr/bin/env bash
# A number in a budget file may rise only with its reason behind it: `<name> <numbers>  # <why>`.
#
#   check-budgets.sh [<main>]   compares the budget files with those where HEAD left <main>
#                               (origin/main), on <main> itself with those one commit before, and
#                               with those of every commit since then
#
# So a file that is new since then is compared with the one first added, and each further rise needs
# another reason. A new line counts as a rise from 0. Whether a reason is good, a reviewer says.
set -euo pipefail
main=${1:-origin/main}
cd "$(git rev-parse --show-toplevel)"

base=$(git merge-base "$main" HEAD) || { echo "no common commit with $main: fetch it" >&2; exit 2; }
[ "$base" != "$(git rev-parse HEAD)" ] || base=$(git rev-parse HEAD^1)

status=0
for file in structure-budget.txt expect-budget.txt; do
    for commit in "$base" $(git rev-list "$base..HEAD" -- "$file"); do
        git cat-file -e "$commit:$file" 2>/dev/null || continue
        git show "$commit:$file" | awk -v file="$file" '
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
        ' - "$file" || { status=1; break; }
    done
done
exit "$status"
