//! Ratchet on file size.
//!
//! A non-test source file stays under 800 lines (RSDESIGN-15). Test code does not count: a
//! `#[cfg(test)]` item (normally `mod tests { ... }`) is skipped, and files named `tests.rs`
//! are skipped entirely. Files already over the limit are listed in `file-size-budget.txt`
//! (`<path> <max lines>`, sorted). A file over its budget fails the test; so does a budget
//! above the file's current size, so the budget only ever goes down.
//!
//! The counter is deliberately simple: it blanks comments, string literals and char literals,
//! then follows braces. It does not parse Rust. Limits:
//!
//! - The attribute is recognised only as a whole line `#[cfg(test)]` (surrounding whitespace
//!   ignored). `#[cfg(test)] mod tests {` on one line and `#[cfg(all(test, ..))]` are counted
//!   as non-test code, which over-counts and so fails loudly.
//! - The annotated item must end in a `;` or a balanced `{ ... }` block. A `#[cfg(test)]` on
//!   anything else (struct field, enum variant, match arm, fn argument) skips the following
//!   code up to the next `;` or balanced block. That UNDER-counts and the ratchet then passes
//!   when it should not; no such case exists in the tree, so do not add one.
//! - A `#[cfg(test)]` inside a function body skips to the end of the item it annotates like
//!   any other.
//!
//! Lines are counted as `wc -l` does, blanks included.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const LIMIT: usize = 800;

/// Replaces the content of comments, strings and char literals with spaces, keeping newlines,
/// so brace counting never sees braces in them and line numbers stay unchanged.
fn blank_comments_and_strings(src: &str) -> Vec<char> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = chars.clone();
    let blank = |out: &mut Vec<char>, from: usize, to: usize| {
        for c in &mut out[from..to.min(chars.len())] {
            if *c != '\n' {
                *c = ' ';
            }
        }
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            let start = i;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            blank(&mut out, start, i);
        } else if c == '/' && next == Some('*') {
            let start = i;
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
            blank(&mut out, start, i);
        } else if let Some((body, hashes)) = raw_string_open(&chars, i) {
            let start = i;
            i = body;
            while i < chars.len() {
                if chars[i] == '"' && chars[i + 1..].iter().take(hashes).all(|&h| h == '#') {
                    i += 1 + hashes;
                    break;
                }
                i += 1;
            }
            blank(&mut out, start, i);
        } else if c == '"' {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            blank(&mut out, start, i);
        } else if c == '\'' && is_char_literal(&chars, i) {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            i += 1;
            blank(&mut out, start, i);
        } else {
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

/// Lines of `src` outside `#[cfg(test)]` items. The attribute line, any further attributes,
/// and the item up to its `;` or closing `}` are all skipped.
fn count_non_test_lines(src: &str) -> usize {
    let blanked: String = blank_comments_and_strings(src).into_iter().collect();
    let mut counted = 0;
    let mut skipping = false;
    let mut depth = 0_usize;
    let mut seen_open = false;
    for blanked_line in blanked.lines() {
        if !skipping && blanked_line.trim() == "#[cfg(test)]" {
            skipping = true;
            depth = 0;
            seen_open = false;
            continue;
        }
        if !skipping {
            counted += 1;
            continue;
        }
        for c in blanked_line.chars() {
            match c {
                '{' => {
                    depth += 1;
                    seen_open = true;
                }
                '}' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        let ends_with_semicolon = !seen_open && blanked_line.trim_end().ends_with(';');
        if (seen_open && depth == 0) || ends_with_semicolon {
            skipping = false;
        }
    }
    counted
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
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && path.file_name().is_some_and(|name| name != "tests.rs")
        {
            out.push(path);
        }
    }
}

/// Non-test sources: every `.rs` under `src/` and under each `crates/*/src/`, except
/// `tests.rs`. A crate's `tests/` and `benches/` are test code, like the root's, and are not
/// walked.
fn budget_sources(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut source_dirs = vec![root.join("src")];
    if let Ok(crates) = fs::read_dir(root.join("crates")) {
        let mut members: Vec<PathBuf> = crates.filter_map(|e| e.ok().map(|e| e.path())).collect();
        members.sort();
        source_dirs.extend(members.into_iter().map(|m| m.join("src")));
    }
    for dir in source_dirs {
        if dir.is_dir() {
            rust_files(&dir, &mut files);
        }
    }
    files
}

/// Parses `<path> <max lines>` lines; duplicates and unsorted lines panic, so the file stays
/// reviewable and a repeated path cannot silently override an earlier one.
fn parse_budget(text: &str) -> BTreeMap<String, usize> {
    let mut budget = BTreeMap::new();
    let mut previous: Option<&str> = None;
    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let (path, max) = line
            .split_once(' ')
            .unwrap_or_else(|| panic!("bad budget line: {line:?}"));
        let max: usize = max
            .trim()
            .parse()
            .unwrap_or_else(|_| panic!("bad budget count in line: {line:?}"));
        assert!(
            max > LIMIT,
            "budget line for {path:?} is {max}, at most {LIMIT}: remove the line"
        );
        assert!(
            !budget.contains_key(path),
            "duplicate budget line for {path:?}: keep one line per file"
        );
        if let Some(prev) = previous {
            assert!(
                prev < path,
                "file-size-budget.txt is not sorted: {path:?} comes after {prev:?}"
            );
        }
        previous = Some(path);
        budget.insert(path.to_owned(), max);
    }
    budget
}

/// Compares measured sizes (`path -> non-test lines`) with the budget.
fn violations(sizes: &BTreeMap<String, usize>, budget: &BTreeMap<String, usize>) -> Vec<String> {
    let mut problems = Vec::new();
    let all: BTreeSet<&String> = sizes.keys().chain(budget.keys()).collect();
    for path in all {
        let have = sizes.get(path).copied();
        let max = budget.get(path).copied();
        match (have, max) {
            (Some(have), None) if have > LIMIT => problems.push(format!(
                "{path}: {have} lines, limit {LIMIT} and no budget line. Split the file by topic instead of adding a budget."
            )),
            (Some(have), Some(max)) if have > max => problems.push(format!(
                "{path}: {have} lines, budget {max}. Split the file by topic instead of raising the budget."
            )),
            (Some(have), Some(max)) if have < max => problems.push(format!(
                "{path}: {have} lines, budget {max}. Lower the budget in file-size-budget.txt to {have} (ratchet), or delete the line if it is at most {LIMIT}."
            )),
            (None, Some(max)) => problems.push(format!(
                "{path}: budget {max} but the file does not exist. Delete the budget line."
            )),
            _ => {}
        }
    }
    problems
}

#[test]
fn counts_plain_lines() {
    assert_eq!(count_non_test_lines("fn a() {}\n\nfn b() {}\n"), 3);
}

#[test]
fn skips_cfg_test_module() {
    let src = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() {}\n}\nfn b() {}\n";
    assert_eq!(count_non_test_lines(src), 2);
}

#[test]
fn skips_nested_braces_inside_test_module() {
    let src = "fn a() {}\n#[cfg(test)]\nmod tests {\n    fn t() {\n        if true {\n            x();\n        }\n    }\n}\nfn b() {}\n";
    assert_eq!(count_non_test_lines(src), 2);
}

#[test]
fn braces_in_strings_and_comments_do_not_end_the_test_module() {
    let src = "#[cfg(test)]\nmod tests {\n    // }\n    /* } */\n    const S: &str = \"}\";\n    const R: &str = r#\"}\"#;\n    const C: char = '}';\n    fn t() {}\n}\nfn after() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn raw_strings_with_quotes_and_braces_are_blanked() {
    let src = "#[cfg(test)]\nmod tests {\n    const R: &str = r#\"a\"b}\"#;\n    fn t() {}\n}\nfn after() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn escaped_quote_does_not_end_a_string() {
    let src = "#[cfg(test)]\nmod tests {\n    const S: &str = \"\\\"}\";\n}\nfn after() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn lifetimes_do_not_open_char_literals() {
    let src = "#[cfg(test)]\nmod tests {\n    fn f<'a>(x: &'a str) -> &'a str {\n        x\n    }\n}\nfn after() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn char_literals_with_braces_and_quotes_are_blanked() {
    let src = "#[cfg(test)]\nmod tests {\n    const A: char = 'a';\n    const B: char = '}';\n    const C: char = '\\'';\n    const D: char = '{';\n}\nfn after() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn escaped_char_literals_followed_by_a_brace_literal_are_blanked() {
    // Without the escape skip, `'\''` ends at its escaped quote; the quote that really
    // closes it then pairs with the comma and the next quote, which exposes the `}` of `'}'` to the brace count.
    let src = "#[cfg(test)]\nmod tests {\n    const E: [char; 3] = ['\\}', '\\'','}'];\n    fn t() {}\n}\nfn after() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn block_comments_nest() {
    let src = "#[cfg(test)]\nmod tests {\n    /* /* } */ } */\n    fn t() {}\n}\nfn after() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn crlf_line_endings_count_like_lf() {
    let src = "fn a() {}\r\n#[cfg(test)]\r\nmod tests {\r\n    // }\r\n    fn t() {}\r\n}\r\nfn b() {}\r\n";
    assert_eq!(count_non_test_lines(src), 2);
}

#[test]
fn counts_code_after_the_test_module() {
    let src = "#[cfg(test)]\nmod tests {\n}\nfn a() {}\nfn b() {}\n";
    assert_eq!(count_non_test_lines(src), 2);
}

#[test]
fn skips_cfg_test_item_ending_in_semicolon() {
    let src = "#[cfg(test)]\nmod tests;\nfn a() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn skips_attributes_between_cfg_test_and_the_module() {
    let src = "#[cfg(test)]\n#[expect(clippy::x, reason = \"y\")]\nmod tests {\n    fn t() {}\n}\nfn a() {}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn skips_several_test_items() {
    let src = "#[cfg(test)]\nuse x::y;\nfn a() {}\n#[cfg(test)]\nmod tests {\n}\n";
    assert_eq!(count_non_test_lines(src), 1);
}

#[test]
fn other_cfg_attributes_still_count() {
    let src = "#[cfg(not(test))]\nfn a() {}\n#[cfg(windows)]\nfn b() {}\n";
    assert_eq!(count_non_test_lines(src), 4);
}

#[test]
fn sources_skip_files_named_tests_rs() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir_all(dir.path().join("src/app")).unwrap();
    fs::write(dir.path().join("src/app/mod.rs"), "").unwrap();
    fs::write(dir.path().join("src/app/tests.rs"), "").unwrap();
    assert_eq!(
        budget_sources(dir.path()),
        vec![dir.path().join("src/app/mod.rs")]
    );
}

#[test]
fn sources_walk_crates_but_not_their_tests_and_benches() {
    let dir = tempfile::tempdir().unwrap();
    for sub in [
        "src",
        "crates/a/src/deep",
        "crates/a/tests",
        "crates/a/benches",
    ] {
        fs::create_dir_all(dir.path().join(sub)).unwrap();
    }
    for file in [
        "src/lib.rs",
        "crates/a/src/lib.rs",
        "crates/a/src/deep/x.rs",
        "crates/a/src/tests.rs",
        "crates/a/tests/it.rs",
        "crates/a/benches/b.rs",
    ] {
        fs::write(dir.path().join(file), "").unwrap();
    }
    assert_eq!(
        budget_sources(dir.path()),
        vec![
            dir.path().join("src/lib.rs"),
            dir.path().join("crates/a/src/deep/x.rs"),
            dir.path().join("crates/a/src/lib.rs"),
        ]
    );
}

#[test]
fn budget_parse_accepts_sorted_unique_lines() {
    let got = parse_budget("# c\nsrc/a.rs 900\nsrc/b.rs 1000\n");
    assert_eq!(
        got,
        BTreeMap::from([("src/a.rs".to_owned(), 900), ("src/b.rs".to_owned(), 1000)])
    );
}

#[test]
#[should_panic(expected = "duplicate budget line")]
fn budget_parse_rejects_duplicates() {
    let _ = parse_budget("src/a.rs 900\nsrc/a.rs 1000\n");
}

#[test]
#[should_panic(expected = "not sorted")]
fn budget_parse_rejects_unsorted() {
    let _ = parse_budget("src/b.rs 900\nsrc/a.rs 1000\n");
}

#[test]
#[should_panic(expected = "bad budget line")]
fn budget_parse_rejects_line_without_count() {
    let _ = parse_budget("src/a.rs\n");
}

#[test]
#[should_panic(expected = "bad budget count")]
fn budget_parse_rejects_non_numeric_count() {
    let _ = parse_budget("src/a.rs many\n");
}

#[test]
#[should_panic(expected = "remove the line")]
fn budget_parse_rejects_line_at_or_under_the_limit() {
    let _ = parse_budget("src/a.rs 800\n");
}

#[test]
fn file_over_limit_without_budget_line_fails() {
    let sizes = BTreeMap::from([("src/big.rs".to_owned(), LIMIT + 1)]);
    let problems = violations(&sizes, &BTreeMap::new());
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("no budget line"), "{problems:?}");
}

#[test]
fn file_at_the_limit_needs_no_budget_line() {
    let sizes = BTreeMap::from([("src/ok.rs".to_owned(), LIMIT)]);
    assert!(violations(&sizes, &BTreeMap::new()).is_empty());
}

#[test]
fn file_over_its_budget_fails() {
    let sizes = BTreeMap::from([("src/big.rs".to_owned(), 951)]);
    let budget = BTreeMap::from([("src/big.rs".to_owned(), 950)]);
    let problems = violations(&sizes, &budget);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("budget 950"), "{problems:?}");
}

#[test]
fn budget_above_current_size_fails() {
    let sizes = BTreeMap::from([("src/big.rs".to_owned(), 900)]);
    let budget = BTreeMap::from([("src/big.rs".to_owned(), 950)]);
    let problems = violations(&sizes, &budget);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("ratchet"), "{problems:?}");
}

#[test]
fn budget_equal_to_size_passes() {
    let sizes = BTreeMap::from([("src/big.rs".to_owned(), 900)]);
    let budget = BTreeMap::from([("src/big.rs".to_owned(), 900)]);
    assert!(violations(&sizes, &budget).is_empty());
}

#[test]
fn budget_line_for_missing_file_fails() {
    let budget = BTreeMap::from([("src/gone.rs".to_owned(), 900)]);
    assert_eq!(violations(&BTreeMap::new(), &budget).len(), 1);
}

#[test]
fn file_size_budget_holds() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut sizes = BTreeMap::new();
    for file in budget_sources(root) {
        let src = fs::read_to_string(&file).expect("read source file");
        let rel = file
            .strip_prefix(root)
            .expect("under manifest dir")
            .to_string_lossy()
            .replace('\\', "/");
        sizes.insert(rel, count_non_test_lines(&src));
    }
    let budget_text =
        fs::read_to_string(root.join("file-size-budget.txt")).expect("read file-size-budget.txt");
    let problems = violations(&sizes, &parse_budget(&budget_text));
    assert!(
        problems.is_empty(),
        "file size budget violated:\n{}",
        problems.join("\n")
    );
}
