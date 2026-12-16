#!/usr/bin/env bash
# Tests the clippy.toml extraction of scripts/check-disallowed.sh (--extract-only, no clippy run)
# against the fixtures in scripts/fixtures/check-disallowed/.
set -euo pipefail
cd "$(dirname "$0")/.."
SCRIPT=$PWD/scripts/check-disallowed.sh
FIX=$PWD/scripts/fixtures/check-disallowed
fails=0

fail() { echo "FAIL: $*" >&2; fails=$((fails + 1)); }

# expect_paths <fixture> <expected output>: exit 0 and exactly this stdout.
expect_paths() {
    local out
    if ! out=$("$SCRIPT" --extract-only "$FIX/$1" 2>/dev/null); then
        fail "$1: extraction failed"
    elif [[ $out != "$2" ]]; then
        fail "$1: expected [$2], got [$out]"
    fi
}

# expect_error <fixture> <message fragment>: non-zero exit, nothing on stdout, fragment on stderr.
expect_error() {
    local out err rc=0
    out=$("$SCRIPT" --extract-only "$FIX/$1" 2>"$FIX/../.err.$$") || rc=$?
    err=$(<"$FIX/../.err.$$")
    rm -f "$FIX/../.err.$$"
    if (( rc == 0 )); then
        fail "$1: expected failure, got exit 0 with [$out]"
    elif [[ -n $out ]]; then
        fail "$1: expected no stdout, got [$out]"
    elif [[ $err != *"$2"* ]]; then
        fail "$1: expected message containing [$2], got [$err]"
    fi
}

expect_error one-line-plain.toml "plain-string entries"
expect_error one-line-single-quoted.toml "plain-string entries"
expect_error one-line-mixed.toml "plain-string entries"
expect_paths one-line-table.toml "a::b"
expect_paths commented-out.toml "a::b"
expect_paths multi-line.toml "$(<"$FIX/multi-line.expected")"
# The fixture is a frozen copy of the clippy.toml of 2026-12-16 (11 paths).
[[ $(grep -c . "$FIX/multi-line.expected") == 11 ]] || fail "multi-line.expected: expected 11 paths"

# An unknown option must not silently run the full check.
for args in "--extract" "--extract-only" "--bogus x"; do
    rc=0
    # shellcheck disable=SC2086
    "$SCRIPT" $args >/dev/null 2>&1 || rc=$?
    (( rc == 2 )) || fail "[$args]: expected exit 2, got $rc"
done

if (( fails )); then
    echo "test-check-disallowed: $fails failure(s)" >&2
    exit 1
fi
echo "test-check-disallowed: all cases passed"
