#!/usr/bin/env bash
# Claude Code PostToolUse hook (Edit|Write|MultiEdit): clippy findings on the lines the call changed,
# returned as additionalContext next to the tool result. Decision and measurements:
# docs/decisions/0003-agent-lint-feedback.md. Test: scripts/test-clippy-feedback.sh.
#
# Lints the package of the edited file (`--manifest-path` from `cargo locate-project` in the file's folder).
#
# Reads the hook payload (JSON) on stdin; prints one hookSpecificOutput JSON or nothing; always exits 0
# (fail open): a non-.rs file, a missing jq or cargo, a failed build or a timeout never blocks the agent.
# Env:
#   CLIPPY_FEEDBACK_BUDGET      seconds for the clippy run (default 45, clamped to 1..50 so budget plus
#                               the 5 s kill grace stays under the 60 s hook timeout). On timeout clippy is killed, the
#                               agent gets one line saying this edit was not checked, and the next edit
#                               continues the partly built target dir.
#   CLIPPY_FEEDBACK_TARGET_DIR  CARGO_TARGET_DIR of the hook's clippy run (default <target>/clippy-feedback,
#                               so the agent's own cargo builds never hold its lock).
#   CLIPPY_FEEDBACK_LOG         append one JSON line per run (file, seconds, exit, lock waits, findings).
#   CLIPPY_FEEDBACK=off         disable.
set -uo pipefail

[[ "${CLIPPY_FEEDBACK:-on}" == "off" ]] && exit 0
command -v jq >/dev/null 2>&1 || exit 0
command -v cargo >/dev/null 2>&1 || exit 0

payload="$(cat)"
budget="${CLIPPY_FEEDBACK_BUDGET:-45}"
# Budget plus the 5 s kill grace must stay under the 60 s hook timeout in .claude/settings.json.
[[ "$budget" =~ ^[0-9]+$ && "$budget" -ge 1 ]] || budget=45
budget=$((10#$budget))
(( budget <= 50 )) || budget=50
max_items=12

tool="$(jq -r '.tool_name // empty' <<<"$payload" 2>/dev/null)"
file="$(jq -r '.tool_input.file_path // empty' <<<"$payload" 2>/dev/null)"
case "$tool" in Edit | MultiEdit | Write) ;; *) exit 0 ;; esac
[[ "$file" == *.rs && -f "$file" ]] || exit 0

# Confinement: only files of this project, only its own workspace. A .rs elsewhere (another crate, with
# build scripts that clippy would run) is ignored silently.
proj="$(realpath "${CLAUDE_PROJECT_DIR:-$PWD}" 2>/dev/null)" || exit 0
abs="$(realpath "$file" 2>/dev/null)" || exit 0
[[ "$abs" == "$proj"/* ]] || exit 0
root="$(cd "$(dirname "$abs")" && cargo locate-project --workspace --message-format plain 2>/dev/null)" || exit 0
root="$(realpath "$(dirname "$root")" 2>/dev/null)" || exit 0
[[ "$root" == "$proj" ]] || exit 0
# The package of the edited file: its own manifest, so a workspace member is linted alone (not the
# whole workspace, and not only the root package).
manifest="$(cd "$(dirname "$abs")" && cargo locate-project --message-format plain 2>/dev/null)" || exit 0
[[ -f "$manifest" ]] || exit 0
rel="${abs#"$root"/}"

tmp="$(mktemp -d)" || exit 0
trap 'rm -rf "$tmp"' EXIT

emit() { # $1 = text for the agent
	jq -cn --arg t "$1" '{hookSpecificOutput: {hookEventName: "PostToolUse", additionalContext: $t}}'
}

log() { # $1 seconds, $2 exit, $3 lock waits, $4 findings
	[[ -n "${CLIPPY_FEEDBACK_LOG:-}" ]] || return 0
	jq -cn --arg f "$rel" --arg s "$1" --arg x "$2" --arg l "$3" --arg n "$4" --arg at "$(date +%s)" \
		'{at: ($at|tonumber), file: $f, seconds: ($s|tonumber), exit: ($x|tonumber), lock_waits: ($l|tonumber), findings: ($n|tonumber)}' \
		>>"$CLIPPY_FEEDBACK_LOG" 2>/dev/null || true
}

# The changed lines (new-side line numbers), one per line; 0 means every line (a new file).
lines="$tmp/lines"
if jq -e '.tool_response.structuredPatch | type == "array" and length > 0' <<<"$payload" >/dev/null 2>&1; then
	# The hunks Claude Code reports: "+" lines; a pure deletion marks the line where it happened.
	jq -r '.tool_response.structuredPatch[] |
		reduce .lines[] as $l ({n: .newStart, out: []};
			if ($l | startswith("+")) then .out += [.n] | .n += 1
			elif ($l | startswith("-")) then .out += [.n]
			else .n += 1 end) | .out[]' <<<"$payload" >"$lines" 2>/dev/null
elif [[ "$tool" == "Write" ]]; then
	# No hunks: a new file counts whole, a tracked file by its diff against HEAD.
	if git -C "$root" ls-files --error-unmatch -- "$rel" >/dev/null 2>&1; then
		git -C "$root" diff -U0 --no-color HEAD -- "$rel" 2>/dev/null | awk '/^@@ / {
			split($3, a, ","); s = substr(a[1], 2) + 0; n = (a[2] == "" ? 1 : a[2] + 0)
			if (n == 0) { print (s == 0 ? 1 : s); next }
			for (i = 0; i < n; i++) print s + i }' >"$lines"
	else
		echo 0 >"$lines"
	fi
else
	# Edit without hunks: the lines where each new_string landed. jq < 1.7 returns byte offsets from
	# indices() on non-ASCII text, which would shift the lines, so the fallback needs jq >= 1.7.
	jqv="$(jq --version 2>/dev/null)"
	jqv="${jqv#jq-}"
	[[ "$jqv" =~ ^([0-9]+)\.([0-9]+) ]] || exit 0
	(( BASH_REMATCH[1] > 1 || BASH_REMATCH[2] >= 7 )) || exit 0
	jq -r --rawfile src "$file" '
		[.tool_input.new_string // empty, (.tool_input.edits // [] | .[].new_string)] | .[] |
		select(length > 0) as $new | ($src | indices($new))[] as $at |
		($src[0:$at] | split("\n") | length) as $start |
		range($start; $start + ($new | split("\n") | length))' <<<"$payload" >"$lines" 2>/dev/null
fi
[[ -s "$lines" ]] || exit 0

target_dir="${CLIPPY_FEEDBACK_TARGET_DIR:-${CARGO_TARGET_DIR:-$root/target}/clippy-feedback}"
start="$(date +%s%N)"
# timeout signals the whole process group, so rustc and clippy-driver children stop with cargo.
(cd "$root" && CARGO_TARGET_DIR="$target_dir" exec timeout -k 5 "$budget" \
	cargo clippy --manifest-path "$manifest" --all-targets --message-format=json) >"$tmp/out.json" 2>"$tmp/err.txt"
status=$?
secs="$(awk -v s="$start" -v e="$(date +%s%N)" 'BEGIN { printf "%.2f", (e - s) / 1e9 }')"
waits="$(grep -c 'Blocking waiting for file lock' "$tmp/err.txt")"

if [[ $status -eq 124 || $status -eq 137 ]]; then
	log "$secs" "$status" "$waits" 0
	emit "clippy-feedback: clippy did not finish within ${budget} s (cold build or lock wait); $rel was not checked after this edit."
	exit 0
fi

findings="$(jq -rs --arg rel "$rel" --rawfile ch "$lines" '
	($ch | split("\n") | map(select(length > 0) | tonumber)) as $c |
	[ .[] | select(.reason == "compiler-message") | .message |
	  select(.level == "warning" or .level == "error") | . as $m |
	  ($m.spans[] | select(.is_primary and .file_name == $rel)) as $sp |
	  select(any($c[]; . == 0 or (. >= $sp.line_start and . <= $sp.line_end))) |
	  [$sp.line_start, $sp.column_start,
	   "\($sp.file_name):\($sp.line_start):\($sp.column_start): \($m.level)[\($m.code.code // "-")]: \($m.message)" +
	   ([$m.children[] | select(.level == "help") | . as $h | [$h.spans[].suggested_replacement // empty] |
	     select(length > 0) | "\($h.message): `\(.[0])`"] | if length > 0 then " (help: \(.[0]))" else "" end)]
	] | unique | sort_by([.[0], .[1]]) | .[][2]' "$tmp/out.json" 2>/dev/null)"
count=0
[[ -n "$findings" ]] && count="$(wc -l <<<"$findings")"
log "$secs" "$status" "$waits" "$count"

if [[ $count -gt 0 ]]; then
	more=""
	[[ $count -gt $max_items ]] && more=$'\n'"... and $((count - max_items)) more."
	errors="$(grep -c ': error\[' <<<"$findings")"
	tail_msg=""
	[[ $errors -lt $count ]] && tail_msg="Fix each warning, or keep one with #[expect(<lint>, reason = \"...\")] (RS-01)."
	[[ $errors -gt 0 ]] && tail_msg="${tail_msg:+$tail_msg }$errors error(s) do not compile: fix them, an #[expect] does not help."
	emit "clippy on the lines you just changed in $rel ($count):"$'\n'"$(head -n "$max_items" <<<"$findings")$more"$'\n'"$tail_msg"
elif [[ $status -ne 0 ]]; then
	emit "clippy-feedback: cargo clippy failed (exit $status) before it could lint $rel; no clippy findings for this edit. The build errors come from rust-analyzer or cargo build."
fi
exit 0
