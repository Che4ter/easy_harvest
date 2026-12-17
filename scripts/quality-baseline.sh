#!/usr/bin/env bash
# Quality baseline for easy_harvest. Prints Markdown on stdout, progress on stderr.
# Usage: scripts/quality-baseline.sh [--target <triple>]
#   Without --target, clippy and cargo tree run for the host and x86_64-pc-windows-gnu.
# Output is deterministic (sorted, no timestamps) so two runs on the same tree diff clean.
# Sections are stable and reused for the end evaluation: Clippy by lint, Panic sites,
# Lint overrides, Tests, Size, Dependencies.
set -euo pipefail

cd "$(dirname "$0")/.."
ROOT=$PWD
export LC_ALL=C

WIN_TARGET=x86_64-pc-windows-gnu
HOST_TARGET=$(rustc -vV | sed -n 's/^host: //p')
TARGETS=("$HOST_TARGET" "$WIN_TARGET")
if [[ ${1:-} == --target ]]; then
    [[ -n ${2:-} ]] || { echo "usage: $0 [--target <triple>]" >&2; exit 2; }
    TARGETS=("$2")
elif [[ $# -gt 0 ]]; then
    echo "usage: $0 [--target <triple>]" >&2
    exit 2
fi

TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT

# Lint set: Microsoft Rust Guidelines, M-STATIC-VERIFICATION, "last generated on: 2026-11-30"
# (https://microsoft.github.io/rust-guidelines/agents/all.txt, fetched 2026-12-16):
# the [lints.clippy] category list (nursery is the guideline's optional line, enabled here
# as the plan asks), its 21 restriction/nursery lints, and its [lints.rust] set.
GUIDELINES_VERSION="Microsoft Rust Guidelines, M-STATIC-VERIFICATION (last generated 2026-11-30)"
CLIPPY_LINTS=(
    -W clippy::cargo -W clippy::complexity -W clippy::correctness -W clippy::pedantic
    -W clippy::perf -W clippy::style -W clippy::suspicious -W clippy::nursery
    -W clippy::allow_attributes_without_reason -W clippy::as_pointer_underscore
    -W clippy::assertions_on_result_states -W clippy::clone_on_ref_ptr
    -W clippy::deref_by_slicing -W clippy::disallowed_script_idents -W clippy::empty_drop
    -W clippy::empty_enum_variants_with_brackets -W clippy::empty_structs_with_brackets
    -W clippy::fn_to_numeric_cast_any -W clippy::if_then_some_else_none
    -W clippy::map_err_ignore -W clippy::redundant_type_annotations
    -W clippy::renamed_function_params -W clippy::semicolon_outside_block
    -W clippy::undocumented_unsafe_blocks -W clippy::unnecessary_safety_comment
    -W clippy::unnecessary_safety_doc -W clippy::unneeded_field_pattern
    -W clippy::unused_result_ok -W clippy::too_long_first_doc_paragraph
    -W ambiguous_negative_literals -W missing_debug_implementations -W redundant_imports
    -W redundant_lifetimes -W trivial_numeric_casts -W unused_lifetimes
)
# Not in the guideline list but named by the plan: slice indexing is measured via clippy.
EXTRA_LINTS=(-W clippy::indexing_slicing)

SHA=$(git rev-parse --short HEAD)
echo "# Quality baseline"
echo
echo "- Commit: \`$SHA\`"
echo "- Toolchain: \`$(rustc -V)\`, \`$(cargo clippy -V)\`"
echo "- Lint set: $GUIDELINES_VERSION, plus \`clippy::indexing_slicing\`"
# shellcheck disable=SC2016 # the backticks are literal Markdown code spans, not a command substitution
TARGETS_MD=$(printf '`%s`, ' "${TARGETS[@]}")
echo "- Targets: ${TARGETS_MD%, }"
echo

for t in "${TARGETS[@]}"; do
    echo "clippy $t ..." >&2
    cargo clippy --workspace --all-targets --target "$t" --message-format=json \
        -- "${CLIPPY_LINTS[@]}" "${EXTRA_LINTS[@]}" >"$TMP/clippy-$t.json" 2>/dev/null && rc=0 || rc=$?
    echo "$rc" >"$TMP/clippy-$t.rc"
    # Cargo prints a diagnostic once, so with --all-targets lib code is reported by the
    # lib-test build. A second run without test targets attributes findings to lib or bin.
    cargo clippy --workspace --lib --bins --target "$t" --message-format=json \
        -- "${CLIPPY_LINTS[@]}" "${EXTRA_LINTS[@]}" >"$TMP/prod-$t.json" 2>/dev/null && rc=0 || rc=$?
    echo "$rc" >"$TMP/prod-$t.rc"
done

# Longest functions: too_many_lines with threshold 1 via a throwaway config dir, non-test
# code only, separate target dir so the main runs keep their cache.
mkdir "$TMP/conf"
echo 'too-many-lines-threshold = 1' >"$TMP/conf/clippy.toml"
echo "clippy too_many_lines ..." >&2
CLIPPY_CONF_DIR="$TMP/conf" cargo clippy --workspace --lib --bins --target-dir "$ROOT/target/quality-fnlen" \
    --message-format=json -- -W clippy::too_many_lines >"$TMP/fnlen.json" 2>/dev/null && rc=0 || rc=$?
echo "$rc" >"$TMP/fnlen.rc"

# Tests (host only: a foreign-target test binary cannot be listed).
echo "test list ..." >&2
cargo test --workspace -- --list >"$TMP/tests.txt" 2>/dev/null && rc=0 || rc=$?
echo "$rc" >"$TMP/tests.rc"
cargo test --workspace -- --list --ignored >"$TMP/ignored.txt" 2>/dev/null && rc=0 || rc=$?
echo "$rc" >"$TMP/ignored.rc"

for t in "${TARGETS[@]}"; do
    cargo tree -e normal --prefix none --target "$t" 2>/dev/null >"$TMP/tree-$t.raw" && rc=0 || rc=$?
    echo "$rc" >"$TMP/tree-$t.rc"
    sort -u "$TMP/tree-$t.raw" | wc -l >"$TMP/tree-$t.txt"
done
if cargo deny --version >/dev/null 2>&1; then
    cargo deny check 2>&1 | tail -n 1 >"$TMP/deny.txt" || true
else
    echo "not installed" >"$TMP/deny.txt"
fi

python3 -I - "$ROOT" "$TMP" "$HOST_TARGET" "${TARGETS[@]}" <<'PY'
import collections, json, os, re, sys

root, tmp, host = sys.argv[1:4]
targets = sys.argv[4:]
failed = []  # visible failures; printed in place, and the script exits non-zero at the end


def warn(text):
    failed.append(text)
    print(f"**WARNING:** {text}")
    print()


def rc_of(name):
    try:
        return int(open(f"{tmp}/{name}.rc").read().strip())
    except (OSError, ValueError):
        return -1


def messages(path):
    """Yield (target kind, message) of each compiler-message; kind is lib, bin, test or other."""
    with open(path) as f:
        for line in f:
            try:
                m = json.loads(line)
            except ValueError:
                continue
            if m.get("reason") != "compiler-message":
                continue
            tgt = m.get("target") or {}
            kinds = tgt.get("kind") or []
            if "test" in kinds:  # target.test is true for lib and bin too, so it is not used
                kind = "test"
            elif any(k in ("lib", "rlib", "cdylib", "dylib", "staticlib", "proc-macro") for k in kinds):
                kind = "lib"
            elif "bin" in kinds:
                kind = "bin"
            else:
                kind = "other"
            yield kind, m["message"]


def clippy_findings(path):
    """Return ({key: set of target kinds}, raw count, build errors, compiler-message count)."""
    keys, raw, errors, seen = collections.defaultdict(set), 0, 0, 0
    for kind, msg in messages(path):
        seen += 1
        if msg["level"] not in ("warning", "error"):
            continue
        code = (msg.get("code") or {}).get("code")
        if not code:
            if msg["level"] == "error":
                errors += 1
            continue
        prim = next((s for s in msg["spans"] if s["is_primary"]), None)
        if prim:
            key = (code, prim["file_name"], prim["line_start"], prim["column_start"])
        else:  # manifest-level lints (clippy::cargo) have no span
            key = (code, "Cargo.toml", 0, 0)
        raw += 1
        keys[key].add(kind)
    return keys, raw, errors, seen


per_target = {t: clippy_findings(f"{tmp}/clippy-{t}.json") for t in targets}
prod_kinds = {}  # finding -> kind, from the `--lib --bins` runs (no test targets)
for t in targets:
    for k, kinds in clippy_findings(f"{tmp}/prod-{t}.json")[0].items():
        prod_kinds.setdefault(k, set()).update(kinds)
union = set()
for v in per_target.values():
    union |= set(v[0])


def kind_of(key):
    """lib or bin when the `--lib --bins` run reports it; otherwise it lives in test code."""
    kinds = prod_kinds.get(key)
    if not kinds:
        return "test"
    return "lib" if "lib" in kinds else "bin" if "bin" in kinds else "other"


by_kind = {k: collections.Counter() for k in ("lib", "bin", "test", "other")}
for key in union:
    by_kind[kind_of(key)][key[0]] += 1
KINDS = ["lib", "bin", "test"] + (["other"] if by_kind["other"] else [])

print("## Clippy by lint")
print()
print("Findings deduplicated by (lint, file, line, column) of the primary span. The target")
print("columns count per triple (`--all-targets`); `All targets` deduplicates across triples.")
print("`lib`, `bin` and `test` split `All targets` by cargo target: `lib` and `bin` are findings")
print("of `cargo clippy --lib --bins`, `test` is everything else of `--all-targets` (unit-test")
print("code and `tests/`), `other` has no code target (manifest lints). They sum to `All targets`.")
print()
print("| Lint | " + " | ".join(f"`{t}`" for t in targets) + " | All targets | "
      + " | ".join(KINDS) + " |")
print("|---|" + "---:|" * (len(targets) + 1 + len(KINDS)))
counts = {t: collections.Counter(k[0] for k in per_target[t][0]) for t in targets}
total_all = collections.Counter(k[0] for k in union)
for lint, n in sorted(total_all.items(), key=lambda kv: (-kv[1], kv[0])):
    print(f"| `{lint}` | " + " | ".join(str(counts[t][lint]) for t in targets) + f" | {n} | "
          + " | ".join(str(by_kind[k][lint]) for k in KINDS) + " |")
print("| **Total** | " + " | ".join(f"**{len(per_target[t][0])}**" for t in targets)
      + f" | **{len(union)}** | " + " | ".join(f"**{sum(by_kind[k].values())}**" for k in KINDS) + " |")
print()
print("Raw diagnostics before deduplication: "
      + ", ".join(f"`{t}` {per_target[t][1]}" for t in targets) + ".")
print()
for t in targets:
    if rc_of(f"prod-{t}") != 0:
        warn(f"clippy `--lib --bins` on `{t}` failed (exit {rc_of(f'prod-{t}')}); the lib/bin columns are incomplete.")
    rc, errs, seen = rc_of(f"clippy-{t}"), per_target[t][2], per_target[t][3]
    if rc != 0 and seen == 0:
        warn(f"clippy on `{t}` failed (exit {rc}) and produced no compiler messages; its counts are zero only because it did not run.")
    elif rc != 0:
        warn(f"clippy on `{t}` failed (exit {rc}, {errs} build errors); its counts are incomplete.")

funcs = {}
for _, msg in messages(f"{tmp}/fnlen.json"):
    mm = re.search(r"too many lines \((\d+)/1\)", msg["message"])
    prim = next((s for s in msg["spans"] if s["is_primary"]), None)
    if mm and prim:
        funcs[(prim["file_name"], prim["line_start"])] = int(mm.group(1))
print("### 20 longest functions")
print()
print("Lines per function (`clippy::too_many_lines`, threshold 1, lib and bin code only,")
print(f"host target). Functions measured: {len(funcs)}.")
print()
print("This table uses threshold 1 to rank every function; the `too_many_lines` row in the")
print("clippy table above uses clippy's default threshold of 100, so it counts only the")
print("functions longer than that.")
print()
print("| Lines | Function location |")
print("|---:|---|")
for (fn, ln), n in sorted(funcs.items(), key=lambda kv: (-kv[1], kv[0]))[:20]:
    print(f"| {n} | `{fn}:{ln}` |")
print()
if not funcs or rc_of("fnlen") != 0:
    warn(f"function-length run failed or measured no functions (exit {rc_of('fnlen')}).")


def blank(s):
    return re.sub(r"[^\n]", " ", s)


def strip_code(src):
    """Blank out comments, string and char literals, keeping newlines and offsets."""
    out, i, n = [], 0, len(src)
    while i < n:
        c = src[i]
        two = src[i:i + 2]
        if two == "//":
            j = src.find("\n", i)
            j = n if j < 0 else j
            out.append(" " * (j - i)); i = j
        elif two == "/*":
            depth, j = 1, i + 2
            while j < n and depth:
                if src[j:j + 2] == "/*": depth += 1; j += 2
                elif src[j:j + 2] == "*/": depth -= 1; j += 2
                else: j += 1
            out.append(blank(src[i:j])); i = j
        elif c == "r" and re.match(r'r#*"', src[i:i + 8]) and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
            hashes = len(re.match(r"r(#*)", src[i:]).group(1))
            end = '"' + "#" * hashes
            j = src.find(end, i + 2 + hashes)
            j = n if j < 0 else j + len(end)
            out.append(blank(src[i:j])); i = j
        elif c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            j = min(j + 1, n)
            out.append('"' + blank(src[i + 1:j - 1]) + '"'); i = j
        elif c == "'":
            m = re.match(r"'(\\.[^']*|[^\\'])'", src[i:i + 12])
            if m:
                out.append(" " * len(m.group(0))); i += len(m.group(0))
            else:
                out.append(c); i += 1
        else:
            out.append(c); i += 1
    return "".join(out)


TESTATTR = r"#\[cfg\(test\)\]\s*(?:#\[[^\]]*\]\s*)*"
OUTLINE_MOD = re.compile(r"(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*;")


def blank_test_items(code):
    """Blank every item annotated `#[cfg(test)]` (mod, fn, impl, const, use, ...), keeping
    newlines. Return (code, names of out-of-line `#[cfg(test)] mod x;`)."""
    names = []
    while True:
        m = re.search(TESTATTR, code)
        if not m:
            break
        om = OUTLINE_MOD.match(code, m.end())
        if om:
            names.append(om.group(1))
        depth, j, head_eq = 0, m.end(), False
        while j < len(code):
            c = code[j]
            if c in "([{":
                depth += 1
            elif c in ")]}":
                depth -= 1
                if depth == 0 and c == "}" and not head_eq:
                    j += 1
                    break
            elif c == ";" and depth == 0:
                j += 1
                break
            elif c == "=" and depth == 0 and code[j + 1:j + 2] not in ("=", ">") and code[j - 1] not in "=<>!":
                head_eq = True
            j += 1
        code = code[:m.start()] + blank(code[m.start():j]) + code[j:]
    return code, names


def rs_files(base):
    for dp, dn, fn in os.walk(os.path.join(root, base)):
        dn.sort()
        for f in sorted(fn):
            if f.endswith(".rs"):
                yield os.path.relpath(os.path.join(dp, f), root)


# The workspace members under crates/ have only src/ and tests/ (ADR-0006).
files = sorted(list(rs_files("src")) + list(rs_files("tests")) + list(rs_files("crates")))
raw, text = {}, {}
for rel in files:
    with open(os.path.join(root, rel)) as f:
        text[rel] = f.read()
    raw[rel] = strip_code(text[rel])

test_files = set()
for rel, code in raw.items():
    d, b = os.path.split(rel)
    base = d if b[:-3] in ("mod", "lib", "main") else os.path.join(d, b[:-3])
    for nme in blank_test_items(code)[1]:
        test_files.update({os.path.join(base, nme + ".rs"), os.path.join(base, nme, "mod.rs")})

prod = {}
for rel, code in raw.items():
    if (re.match(r"(crates/[^/]+/)?tests/", rel) or os.path.basename(rel) == "tests.rs" or rel in test_files
            or re.search(r"#!\[cfg\(test\)\]", code)):
        continue
    prod[rel] = blank_test_items(code)[0]

PANIC = [(".unwrap()", r"\.unwrap\(\)"), (".expect(", r"\.expect\("), ("panic!", r"\bpanic!"),
         ("unreachable!", r"\bunreachable!"), ("todo!", r"\btodo!"),
         ("unimplemented!", r"\bunimplemented!")]
print("## Panic sites")
print()
print("Outside `tests/`, `crates/*/tests/`, `*/tests.rs` and items annotated `#[cfg(test)]` (modules, fns, impls); comments and string literals")
print("ignored. Slice indexing is measured by clippy's `indexing_slicing` (see above).")
print()
print("| Construct | Count |")
print("|---|---:|")
per_file = collections.defaultdict(int)
for label, pat in PANIC:
    n = 0
    for rel, code in prod.items():
        k = len(re.findall(pat, code))
        n += k
        per_file[rel] += k
    print(f"| `{label}` | {n} |")
print(f"| **Total** | **{sum(per_file.values())}** |")
print()
print("| File | Panic sites |")
print("|---|---:|")
for rel, n in sorted(per_file.items(), key=lambda kv: (-kv[1], kv[0])):
    if n:
        print(f"| `{rel}` | {n} |")
print()

print("## Lint overrides")
print()
print("`#[allow(`, `#![allow(`, `#[expect(` and `#![expect(` occurrences (one per lint named),")
print("outside test code.")
print()
ov = collections.Counter()
for rel, code in prod.items():
    # strip_code blanked string contents, so read the attribute text from the original source
    src = text[rel]
    for m in re.finditer(r"#!?\[(allow|expect)\(([^\]]*)\)\]", code, re.S):
        body = src[m.start(2):m.end(2)]
        body = re.sub(r'reason\s*=\s*"[^"]*"', "", body)
        for lint in re.split(r"[,\s]+", body.strip()):
            if lint:
                ov[(m.group(1), lint)] += 1
kinds = collections.Counter()
for (kind, _), n in ov.items():
    kinds[kind] += n
print("| Attribute | Count |")
print("|---|---:|")
for kind in ("allow", "expect"):
    print(f"| `#[{kind}(...)]` | {kinds[kind]} |")
print()
if ov:
    print("| Attribute | Lint | Count |")
    print("|---|---|---:|")
    for (kind, lint), n in sorted(ov.items(), key=lambda kv: (-kv[1], kv[0])):
        print(f"| `{kind}` | `{lint}` | {n} |")
    print()

print("## Tests")
print()
with open(f"{tmp}/tests.txt") as f:
    ntests = sum(1 for line in f if line.rstrip().endswith(": test"))
with open(f"{tmp}/ignored.txt") as f:
    nignored = sum(1 for line in f if line.rstrip().endswith(": test"))
print(f"Listed by `cargo test -- --list` (host `{host}`), including ignored tests and doc tests: **{ntests}**.")
print(f"Of these, ignored (`cargo test -- --list --ignored`): **{nignored}**.")
print()
print("Tests behind `#[cfg(windows)]` cannot be listed from a cross target and are not in this count.")
print()
if rc_of("tests") != 0 or ntests == 0:
    warn(f"test listing failed or is empty (exit {rc_of('tests')}, {ntests} tests).")
if rc_of("ignored") != 0:
    warn(f"ignored-test listing failed (exit {rc_of('ignored')}).")

print("## Size")
print()
print("20 largest `.rs` files under `src/`, `tests/` and `crates/` (lines).")
print()
sizes = {rel: t.count("\n") for rel, t in text.items()}
print("| Lines | File |")
print("|---:|---|")
for rel, n in sorted(sizes.items(), key=lambda kv: (-kv[1], kv[0]))[:20]:
    print(f"| {n} | `{rel}` |")
print()
print(f"Total: {sum(sizes.values())} lines in {len(sizes)} files.")
print()

print("## Dependencies")
print()
print("Unique lines of `cargo tree -e normal --prefix none | sort -u`.")
print()
for t in targets:
    print(f"- `{t}`: {open(f'{tmp}/tree-{t}.txt').read().strip()}")
    if rc_of(f"tree-{t}") != 0:
        print(f"  - **WARNING:** `cargo tree` failed for `{t}` (exit {rc_of(f'tree-{t}')}).")
        failed.append(f"cargo tree {t}")
print(f"- `cargo deny check`: {open(f'{tmp}/deny.txt').read().strip()}")
if failed:
    print()
    print(f"**WARNING:** {len(failed)} measurement(s) failed, see above; numbers are incomplete.")
    sys.exit(1)
PY
