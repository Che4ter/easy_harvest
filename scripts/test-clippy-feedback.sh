#!/usr/bin/env bash
# Tests .claude/hooks/clippy-feedback.sh against the payloads in scripts/fixtures/clippy-feedback/
# on a throwaway one-file crate (builds in a few seconds). Needs cargo with clippy, and jq.
set -euo pipefail
cd "$(dirname "$0")/.."
HOOK=$PWD/.claude/hooks/clippy-feedback.sh
FIX=$PWD/scripts/fixtures/clippy-feedback

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
crate=$work/crate
mkdir -p "$crate/src"
cat >"$crate/Cargo.toml" <<'TOML'
[package]
name = "clippy-feedback-fixture"
version = "0.0.0"
edition = "2024"
publish = false

[workspace]
TOML
LIB_OK='//! Fixture for the clippy-feedback hook test.

/// Returns the first value, or 0 for an empty slice.
pub fn first_or_zero(v: &[u32]) -> u32 {
    if v.len() == 0 {
        return 0;
    }
    v[0]
}
'
# Line 11 does not compile; the edited lines (3 and 5) stay as they are.
LIB_BROKEN="$LIB_OK"'
/// Does not compile.
pub fn broken() -> u32 { "not a number" }
'
echo "README" >"$crate/README.md"

export CLAUDE_PROJECT_DIR=$crate
export CLIPPY_FEEDBACK_TARGET_DIR=$work/target
export CLIPPY_FEEDBACK_LOG=$work/hook.log
failed=0
fail() { echo "FAIL: $*" >&2; failed=1; }

# run <fixture> -> sets $out, $code; fails the test on a non-zero exit.
run() {
	: >"$CLIPPY_FEEDBACK_LOG"
	local payload
	payload=$(sed -e "s#@FILE@#$crate/src/lib.rs#g" -e "s#@DIR@#$crate#g" "$FIX/$1")
	code=0
	out=$("$HOOK" <<<"$payload") || code=$?
	[[ $code -eq 0 ]] || fail "$1: exit $code, want 0 (fail open)"
}
context() { jq -r '.hookSpecificOutput.additionalContext' <<<"$out"; }
has() { local ctx; ctx=$(context); grep -q -- "$1" <<<"$ctx"; } # has <regex>: additionalContext has a matching line
clippy_runs() { grep -c . "$CLIPPY_FEEDBACK_LOG" || true; }

printf '%s' "$LIB_OK" >"$crate/src/lib.rs"

# 1. An edit on the len_zero line reports len_zero at that line.
run edit-len-zero.json
if ! has '^src/lib.rs:5:8: warning\[clippy::len_zero\]'; then
	fail "edit-len-zero: no len_zero at src/lib.rs:5 in: $out"
else
	echo "ok: edit on the len_zero line reports it"
fi

# 1b. The same without structuredPatch (lines found from new_string).
run edit-no-patch.json
jqv="$(jq --version)"
jqv="${jqv#jq-}"
if [[ "$jqv" =~ ^1\.[0-6]($|\.) ]]; then
	# The hook skips this fallback on jq < 1.7 (byte offsets on non-ASCII text).
	if [[ -n "$out" ]]; then
		fail "edit-no-patch: jq $jqv: want no output, got: $out"
	else
		echo "ok: edit without hunks is skipped on jq $jqv"
	fi
elif ! has '^src/lib.rs:5:8: warning\[clippy::len_zero\]'; then
	fail "edit-no-patch: no len_zero at src/lib.rs:5 in: $out"
else
	echo "ok: edit without hunks still finds the edited line"
fi

# 2. An edit on another line of the same file reports nothing, though clippy ran.
run edit-other-line.json
if [[ -n "$out" ]]; then
	fail "edit-other-line: want no output, got: $out"
elif [[ $(clippy_runs) -ne 1 ]]; then
	fail "edit-other-line: want one clippy run, log has $(clippy_runs)"
else
	echo "ok: edit on another line reports nothing"
fi

# 3. A non-.rs edit runs no clippy and prints nothing.
run edit-not-rust.json
if [[ -n "$out" || $(clippy_runs) -ne 0 ]]; then
	fail "edit-not-rust: want no output and no clippy run, got '$out' and $(clippy_runs) run(s)"
else
	echo "ok: non-.rs edit runs no clippy"
fi

# 4. A crate that does not compile: an advisory line, exit 0.
printf '%s' "$LIB_BROKEN" >"$crate/src/lib.rs"
run edit-other-line.json
if ! has '^clippy-feedback: cargo clippy failed (exit [0-9]*) before it could lint src/lib.rs'; then
	fail "build-fails: want the advisory, got: $out"
else
	echo "ok: failing build gives an advisory and exit 0"
fi

# 5. A .rs file in a second crate outside the project: no output, no clippy run, no target/ there.
foreign=$work/foreign
mkdir -p "$foreign/src"
sed -e 's/clippy-feedback-fixture/foreign-fixture/' "$crate/Cargo.toml" >"$foreign/Cargo.toml"
printf '%s' "$LIB_OK" >"$foreign/src/lib.rs"
: >"$CLIPPY_FEEDBACK_LOG"
payload=$(sed -e "s#@FILE@#$foreign/src/lib.rs#g" -e "s#@DIR@#$foreign#g" "$FIX/edit-len-zero.json")
code=0
out=$("$HOOK" <<<"$payload") || code=$?
if [[ $code -ne 0 || -n "$out" || $(clippy_runs) -ne 0 || -e "$foreign/target" ]]; then
	fail "foreign-crate: want no output, no clippy run, no target/; got exit $code, '$out', $(clippy_runs) run(s), target/ $([[ -e $foreign/target ]] && echo exists || echo absent)"
else
	echo "ok: a .rs outside the project is ignored"
fi

# 6. A file of a workspace member: the member is linted alone. The root package does not compile, so a
# workspace-wide run would fail; a root-only run would never see the member.
mkdir -p "$crate/member/src"
cat >"$crate/member/Cargo.toml" <<'TOML'
[package]
name = "clippy-feedback-member"
version = "0.0.0"
edition = "2024"
publish = false
TOML
printf '%s' "$LIB_OK" >"$crate/member/src/lib.rs"
sed -i 's/^\[workspace\]$/[workspace]\nmembers = ["member"]/' "$crate/Cargo.toml"
printf '%s' "$LIB_BROKEN" >"$crate/src/lib.rs"
: >"$CLIPPY_FEEDBACK_LOG"
payload=$(sed -e "s#@FILE@#$crate/member/src/lib.rs#g" -e "s#@DIR@#$crate#g" "$FIX/edit-len-zero.json")
code=0
out=$("$HOOK" <<<"$payload") || code=$?
if [[ $code -ne 0 ]] || ! has '^member/src/lib.rs:5:8: warning\[clippy::len_zero\]'; then
	fail "member: want len_zero at member/src/lib.rs:5 (exit 0), got exit $code: $out"
else
	echo "ok: an edit in a workspace member lints that package only"
fi

[[ $failed -eq 0 ]] && echo "clippy-feedback: all tests passed"
exit "$failed"
