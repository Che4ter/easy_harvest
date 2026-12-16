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
echo "- Targets: $(printf '`%s` ' "${TARGETS[@]}")"
echo

for t in "${TARGETS[@]}"; do
    echo "clippy $t ..." >&2
    cargo clippy --all-targets --target "$t" --message-format=json \
        -- "${CLIPPY_LINTS[@]}" "${EXTRA_LINTS[@]}" >"$TMP/clippy-$t.json" 2>/dev/null || true
done

# Longest functions: too_many_lines with threshold 1 via a throwaway config dir, non-test
# code only, separate target dir so the main runs keep their cache.
mkdir "$TMP/conf"
echo 'too-many-lines-threshold = 1' >"$TMP/conf/clippy.toml"
echo "clippy too_many_lines ..." >&2
CLIPPY_CONF_DIR="$TMP/conf" cargo clippy --lib --bins --target-dir "$ROOT/target/quality-fnlen" \
    --message-format=json -- -W clippy::too_many_lines >"$TMP/fnlen.json" 2>/dev/null || true

# Tests (host only: a foreign-target test binary cannot be listed).
echo "test list ..." >&2
cargo test -- --list >"$TMP/tests.txt" 2>/dev/null || true

for t in "${TARGETS[@]}"; do
    cargo tree -e normal --prefix none --target "$t" 2>/dev/null | sort -u | wc -l >"$TMP/tree-$t.txt"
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


def messages(path):
    with open(path) as f:
        for line in f:
            try:
                m = json.loads(line)
            except ValueError:
                continue
            if m.get("reason") == "compiler-message":
                yield m["message"]


def clippy_findings(path):
    """Return (set of (code, file, line, col), raw count, build errors)."""
    keys, raw, errors = set(), 0, 0
    for msg in messages(path):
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
        keys.add(key)
    return keys, raw, errors


per_target = {t: clippy_findings(f"{tmp}/clippy-{t}.json") for t in targets}
union = set().union(*(v[0] for v in per_target.values()))

print("## Clippy by lint")
print()
print("Findings deduplicated by (lint, file, line, column) of the primary span; the")
print("last column deduplicates across targets as well.")
print()
print("| Lint | " + " | ".join(f"`{t}`" for t in targets) + " | All targets |")
print("|---|" + "---:|" * (len(targets) + 1))
counts = {t: collections.Counter(k[0] for k in per_target[t][0]) for t in targets}
total_all = collections.Counter(k[0] for k in union)
for lint, n in sorted(total_all.items(), key=lambda kv: (-kv[1], kv[0])):
    print(f"| `{lint}` | " + " | ".join(str(counts[t][lint]) for t in targets) + f" | {n} |")
print("| **Total** | " + " | ".join(f"**{len(per_target[t][0])}**" for t in targets)
      + f" | **{len(union)}** |")
print()
print("Raw diagnostics before deduplication: "
      + ", ".join(f"`{t}` {per_target[t][1]}" for t in targets) + ".")
for t in targets:
    if per_target[t][2]:
        print(f"\n**Build errors on `{t}`: {per_target[t][2]} - clippy did not finish.**")
print()

funcs = {}
for msg in messages(f"{tmp}/fnlen.json"):
    mm = re.search(r"too many lines \((\d+)/1\)", msg["message"])
    prim = next((s for s in msg["spans"] if s["is_primary"]), None)
    if mm and prim:
        funcs[(prim["file_name"], prim["line_start"])] = int(mm.group(1))
print("### 20 longest functions")
print()
print("Lines per function (`clippy::too_many_lines`, threshold 1, lib and bin code only,")
print(f"host target). Functions measured: {len(funcs)}.")
print()
print("| Lines | Function location |")
print("|---:|---|")
for (fn, ln), n in sorted(funcs.items(), key=lambda kv: (-kv[1], kv[0]))[:20]:
    print(f"| {n} | `{fn}:{ln}` |")
print()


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


TESTMOD = r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+(\w+)\s*"


def blank_test_modules(code):
    """Blank inline `#[cfg(test)] mod x { ... }`; return (code, out-of-line test mod names)."""
    names = [m.group(1) for m in re.finditer(TESTMOD + ";", code)]
    while True:
        m = re.search(TESTMOD + r"\{", code)
        if not m:
            break
        depth, j = 1, m.end()
        while j < len(code) and depth:
            depth += {"{": 1, "}": -1}.get(code[j], 0)
            j += 1
        code = code[:m.start()] + blank(code[m.start():j]) + code[j:]
    return code, names


def rs_files(base):
    for dp, dn, fn in os.walk(os.path.join(root, base)):
        dn.sort()
        for f in sorted(fn):
            if f.endswith(".rs"):
                yield os.path.relpath(os.path.join(dp, f), root)


files = sorted(list(rs_files("src")) + list(rs_files("tests")))
raw, text = {}, {}
for rel in files:
    with open(os.path.join(root, rel)) as f:
        text[rel] = f.read()
    raw[rel] = strip_code(text[rel])

test_files = set()
for rel, code in raw.items():
    d, b = os.path.split(rel)
    base = d if b[:-3] in ("mod", "lib", "main") else os.path.join(d, b[:-3])
    for nme in blank_test_modules(code)[1]:
        test_files.update({os.path.join(base, nme + ".rs"), os.path.join(base, nme, "mod.rs")})

prod = {}
for rel, code in raw.items():
    if (rel.startswith("tests/") or os.path.basename(rel) == "tests.rs" or rel in test_files
            or re.search(r"#!\[cfg\(test\)\]", code)):
        continue
    prod[rel] = blank_test_modules(code)[0]

PANIC = [(".unwrap()", r"\.unwrap\(\)"), (".expect(", r"\.expect\("), ("panic!", r"\bpanic!"),
         ("unreachable!", r"\bunreachable!"), ("todo!", r"\btodo!"),
         ("unimplemented!", r"\bunimplemented!")]
print("## Panic sites")
print()
print("Outside `tests/`, `*/tests.rs` and `#[cfg(test)]` modules; comments and string literals")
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
print(f"`cargo test -- --list` (host `{host}`): **{ntests}** tests.")
print()

print("## Size")
print()
print("20 largest `.rs` files under `src/` and `tests/` (lines).")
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
print(f"- `cargo deny check`: {open(f'{tmp}/deny.txt').read().strip()}")
PY
