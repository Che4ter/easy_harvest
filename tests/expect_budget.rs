//! Ratchet on `#[expect(...)]` exemptions.
//!
//! Every `#[expect(lint, reason = "...")]` in `src/`, `tests/`, `benches/` and `build.rs` is counted per
//! lint and compared with `expect-budget.txt` (`<lint path> <max count>`, sorted). A lint over
//! its budget fails the test; so does a lint under it, so that what was gained stays. A line may
//! rise only with its reason behind it, which `scripts/check-budgets.sh` checks.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// Replaces comments with a space and the content of string literals with nothing, so that
/// attribute-looking text in either is never counted.
fn strip_comments_and_strings(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 1;
            i += 2;
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
        } else if let Some(after_open) = raw_string_open(&chars, i) {
            // r"..." / r#"..."# / br#"..."#: hashes counted from the opening.
            let hashes = after_open.1;
            i = after_open.0;
            while i < chars.len() {
                if chars[i] == '"' && chars[i + 1..].iter().take(hashes).all(|&h| h == '#') {
                    i += 1 + hashes;
                    break;
                }
                i += 1;
            }
            out.push_str("\"\"");
        } else if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push_str("\"\"");
        } else if c == '\'' && is_char_literal(&chars, i) {
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            out.push_str("''");
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// If a raw string starts at `i`, returns (index after the opening quote, hash count).
fn raw_string_open(chars: &[char], i: usize) -> Option<(usize, usize)> {
    let prev_is_ident = i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_');
    if prev_is_ident {
        return None;
    }
    let mut j = i;
    if chars.get(j) == Some(&'b') {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    j += 1;
    let mut hashes = 0;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    (chars.get(j) == Some(&'"')).then_some((j + 1, hashes))
}

/// `'x'` and `'\n'` are char literals; `'a` in `&'a str` is a lifetime.
fn is_char_literal(chars: &[char], i: usize) -> bool {
    matches!(
        (chars.get(i + 1), chars.get(i + 2)),
        (Some('\\'), _) | (Some(_), Some('\''))
    )
}

/// Index of the delimiter closing the one opened at `open` (`(` or `[`), in `s`.
fn matching_close(s: &[char], open: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (offset, &c) in s[open..].iter().enumerate() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + offset);
                }
            }
            _ => {}
        }
    }
    None
}

/// Counts `expect(...)` lint paths inside attributes, once per occurrence.
fn count_expects(src: &str) -> BTreeMap<String, usize> {
    let stripped: Vec<char> = strip_comments_and_strings(src).chars().collect();
    let mut counts = BTreeMap::new();
    let mut i = 0;
    while i < stripped.len() {
        if stripped[i] != '#' {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        if stripped.get(j) == Some(&'!') {
            j += 1;
        }
        while stripped.get(j).is_some_and(|c| c.is_whitespace()) {
            j += 1;
        }
        if stripped.get(j) != Some(&'[') {
            i += 1;
            continue;
        }
        let Some(close) = matching_close(&stripped, j) else {
            break;
        };
        count_in_attribute(&stripped[j + 1..close], &mut counts);
        i = close + 1;
    }
    counts
}

/// Finds every `expect(` call inside one attribute body and counts its lint paths.
fn count_in_attribute(body: &[char], counts: &mut BTreeMap<String, usize>) {
    let mut k = 0;
    while k < body.len() {
        let starts_word = k == 0 || !(body[k - 1].is_alphanumeric() || body[k - 1] == '_');
        let is_expect = body[k..].starts_with(&['e', 'x', 'p', 'e', 'c', 't']);
        if starts_word && is_expect {
            let mut p = k + "expect".len();
            while body.get(p).is_some_and(|c| c.is_whitespace()) {
                p += 1;
            }
            if body.get(p) == Some(&'(')
                && let Some(end) = matching_close(body, p)
            {
                count_lint_paths(&body[p + 1..end], counts);
                k = end + 1;
                continue;
            }
        }
        k += 1;
    }
}

/// Splits `lint_a, lint_b, reason = ""` at depth 0 and counts the bare paths.
fn count_lint_paths(args: &[char], counts: &mut BTreeMap<String, usize>) {
    let mut items: Vec<String> = vec![String::new()];
    let mut depth = 0_usize;
    for &c in args {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if c == ',' && depth == 0 {
            items.push(String::new());
        } else if let Some(last) = items.last_mut() {
            last.push(c);
        }
    }
    for item in items {
        let path: String = item.chars().filter(|c| !c.is_whitespace()).collect();
        if path.is_empty() || path.contains('=') {
            continue;
        }
        *counts.entry(path).or_insert(0) += 1;
    }
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display()))
        .map(|e| e.expect("dir entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// The files whose `#[expect]` attributes count against the budget: every `.rs` under `src/`,
/// `tests/` and `benches/`, and `build.rs` if the package has one; the same for each `crates/*/`.
fn budget_sources(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let packages = common::package_dirs(root);
    for package in packages {
        for sub in ["src", "tests", "benches"] {
            if package.join(sub).is_dir() {
                rust_files(&package.join(sub), &mut files);
            }
        }
        let build_script = package.join("build.rs");
        if build_script.is_file() {
            files.push(build_script);
        }
    }
    files
}

/// Parses `<lint path> <max count>` lines; duplicates and unsorted lines panic, so the file
/// stays reviewable and a repeated lint cannot silently override an earlier one.
fn parse_budget(text: &str) -> BTreeMap<String, usize> {
    let mut budget = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for line in text
        .lines()
        .map(|l| l.split('#').next().unwrap_or(l))
        .filter(|l| !l.trim().is_empty())
    {
        let (lint, max) = line
            .split_once(' ')
            .unwrap_or_else(|| panic!("bad budget line: {line:?}"));
        let max: usize = max
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("bad budget count in line: {line:?}"));
        assert!(
            !budget.contains_key(lint),
            "duplicate budget line for {lint:?}: keep one line per lint"
        );
        if let Some(prev) = previous {
            assert!(
                prev < lint,
                "expect-budget.txt is not sorted: {lint:?} comes after {prev:?}"
            );
        }
        previous = Some(lint);
        budget.insert(lint.to_owned(), max);
    }
    budget
}

#[test]
fn counts_one_lint() {
    let got = count_expects(r#"#[expect(clippy::a, reason = "x")] fn f() {}"#);
    assert_eq!(got, BTreeMap::from([("clippy::a".to_owned(), 1)]));
}

#[test]
fn counts_each_lint_in_one_attribute() {
    let got = count_expects(r#"#[expect(clippy::a, clippy::b, reason = "x")] fn f() {}"#);
    assert_eq!(
        got,
        BTreeMap::from([("clippy::a".to_owned(), 1), ("clippy::b".to_owned(), 1)])
    );
}

#[test]
fn counts_multi_line_attribute() {
    let src = "#[expect(\n    clippy::a,\n    reason = \"x\"\n)]\nfn f() {}";
    assert_eq!(
        count_expects(src),
        BTreeMap::from([("clippy::a".to_owned(), 1)])
    );
}

#[test]
fn counts_inner_attribute() {
    let got = count_expects(r#"#![expect(clippy::a, reason = "x")]"#);
    assert_eq!(got, BTreeMap::from([("clippy::a".to_owned(), 1)]));
}

#[test]
fn counts_cfg_attr() {
    let got = count_expects(r#"#[cfg_attr(test, expect(clippy::a, reason = "x"))] fn f() {}"#);
    assert_eq!(got, BTreeMap::from([("clippy::a".to_owned(), 1)]));
}

#[test]
fn counts_repeats_per_occurrence() {
    let src = r#"#[expect(clippy::a, reason = "x")] fn f() {}
#[expect(clippy::a, reason = "y")] fn g() {}"#;
    assert_eq!(
        count_expects(src),
        BTreeMap::from([("clippy::a".to_owned(), 2)])
    );
}

#[test]
fn splits_lint_paths_at_depth_zero_only() {
    let got = count_expects(r#"#[expect(clippy::a, reason = concat!("a", "b"))] fn f() {}"#);
    assert_eq!(got, BTreeMap::from([("clippy::a".to_owned(), 1)]));
}

#[test]
fn budget_parse_accepts_sorted_unique_lines() {
    let got = parse_budget("# c\nclippy::a 1\nclippy::b 2\n");
    assert_eq!(
        got,
        BTreeMap::from([("clippy::a".to_owned(), 1), ("clippy::b".to_owned(), 2)])
    );
}

#[test]
#[should_panic(expected = "duplicate budget line")]
fn budget_parse_rejects_duplicates() {
    let _ = parse_budget("clippy::a 1\nclippy::a 2\n");
}

#[test]
#[should_panic(expected = "not sorted")]
fn budget_parse_rejects_unsorted() {
    let _ = parse_budget("clippy::b 1\nclippy::a 2\n");
}

#[test]
fn ignores_comments() {
    let src = "// #[expect(clippy::a)]\n/* #[expect(clippy::b)] */\nfn f() {}";
    assert!(count_expects(src).is_empty());
}

#[test]
fn ignores_string_literals() {
    let src = r##"const A: &str = "#[expect(clippy::a)]";
const B: &str = r#"#[expect(clippy::b)]"#;"##;
    assert!(count_expects(src).is_empty());
}

#[test]
fn ignores_expect_method_calls() {
    assert!(count_expects("fn f() { x.expect(\"msg\"); }").is_empty());
}

#[test]
fn survives_lifetimes_and_char_literals() {
    let src =
        "fn f<'a>(s: &'a str) { let _ = '\"'; }\n#[expect(clippy::a, reason = \"x\")]\nfn g() {}";
    assert_eq!(
        count_expects(src),
        BTreeMap::from([("clippy::a".to_owned(), 1)])
    );
}

#[test]
fn sources_include_build_script_when_present() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::create_dir_all(dir.path().join("tests")).unwrap();
    fs::write(dir.path().join("src/lib.rs"), "").unwrap();
    fs::write(dir.path().join("build.rs"), "fn main() {}").unwrap();
    let files = budget_sources(dir.path());
    assert!(files.contains(&dir.path().join("build.rs")), "{files:?}");
    assert!(files.contains(&dir.path().join("src/lib.rs")), "{files:?}");
}

#[test]
fn sources_without_build_script() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("src")).unwrap();
    fs::create_dir_all(dir.path().join("tests")).unwrap();
    fs::write(dir.path().join("src/lib.rs"), "").unwrap();
    assert_eq!(
        budget_sources(dir.path()),
        vec![dir.path().join("src/lib.rs")]
    );
}

#[test]
fn sources_walk_crates() {
    let dir = tempfile::tempdir().unwrap();
    for sub in [
        "src",
        "tests",
        "crates/a/src",
        "crates/a/tests",
        "crates/a/benches",
    ] {
        fs::create_dir_all(dir.path().join(sub)).unwrap();
    }
    for file in [
        "src/lib.rs",
        "crates/a/src/lib.rs",
        "crates/a/tests/it.rs",
        "crates/a/benches/b.rs",
        "crates/a/build.rs",
    ] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    assert_eq!(
        budget_sources(dir.path()),
        vec![
            dir.path().join("src/lib.rs"),
            dir.path().join("crates/a/src/lib.rs"),
            dir.path().join("crates/a/tests/it.rs"),
            dir.path().join("crates/a/benches/b.rs"),
            dir.path().join("crates/a/build.rs"),
        ]
    );
}

#[test]
fn expect_budget_holds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let files = budget_sources(root);

    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut where_found: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for file in &files {
        let src = fs::read_to_string(file).expect("read source file");
        let rel = file
            .strip_prefix(root)
            .expect("under manifest dir")
            .display()
            .to_string();
        for (lint, n) in count_expects(&src) {
            *totals.entry(lint.clone()).or_insert(0) += n;
            where_found
                .entry(lint)
                .or_default()
                .push(format!("{rel} x{n}"));
        }
    }

    let budget_text =
        fs::read_to_string(root.join("expect-budget.txt")).expect("read expect-budget.txt");
    let budget = parse_budget(&budget_text);

    let mut problems: Vec<String> = Vec::new();
    let all: BTreeSet<&String> = totals.keys().chain(budget.keys()).collect();
    for lint in all {
        let have = totals.get(lint).copied().unwrap_or(0);
        let max = budget.get(lint).copied().unwrap_or(0);
        let files = where_found
            .get(lint)
            .map_or_else(String::new, |f| f.join(", "));
        if have > max {
            problems.push(format!(
                "{lint}: {have} #[expect] sites, budget {max}. Fix the code instead of adding an exemption (files: {files}). If it must be so, raise the line and write why behind it: `{lint} {have}  # <why>`."
            ));
        } else if have < max {
            problems.push(format!(
                "{lint}: {have} #[expect] sites, budget {max}. Lower the budget in expect-budget.txt to {have} (ratchet)."
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "expect budget violated:\n{}",
        problems.join("\n")
    );
}
