//! Layer check (RSDESIGN-02) until the crate split makes cargo enforce it.
//!
//! Every `.rs` file under `src/` belongs to the group of its module path; the most specific
//! row of `ROWS` wins. Every `crate::`, `super::` and `self::` path in code (`use` lines,
//! grouped `use crate::{...}` and inline paths) must name a group the file's group may use.
//! `super::` and `self::` are resolved against the enclosing module, counting inline `mod`
//! blocks. Bare relative paths (`pub use error::StoreError;`) name a child module and are not
//! checked. A re-export counts as the group of the item it names (`REEXPORTS`). A file or a
//! path that matches no row fails. Comments, strings and char literals are skipped.
//!
//! The table is the crate-split design's (`docs/superpowers/specs/2026-12-17-crate-split-design.md`,
//! ADR-0006). `ALLOWANCES` lists the transitional edges; each names the task that removes it,
//! and an allowance no file uses any more fails the test, so it is deleted when its task lands.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Core,
    Harvest,
    Store,
    Platform,
    Update,
    Root,
}

/// Module path → group. The longest matching row wins; a row matches the module and
/// everything below it. The crate root (`lib.rs`, `main.rs`) is root.
const ROWS: &[(&str, Group)] = &[
    ("time", Group::Core),
    ("secret", Group::Core),
    ("holidays", Group::Core),
    // `harvest/mod.rs`, until the module is gone.
    ("harvest", Group::Core),
    ("harvest::models", Group::Core),
    ("stats", Group::Core),
    ("unsubmitted", Group::Core),
    ("app::budget_split", Group::Core),
    ("state", Group::Core),
    ("harvest::client", Group::Harvest),
    ("store", Group::Store),
    ("autostart", Group::Platform),
    ("tray", Group::Platform),
    ("update_installer", Group::Update),
    ("app", Group::Root),
    ("ui", Group::Root),
    ("logging", Group::Root),
];

/// Module paths whose files may not name `iced` (the platform crate has no iced dependency).
const NO_ICED: &[&str] = &["tray"];

/// Re-exports across groups: a path starting with the first names the item at the second.
/// None today; `store::StoreError` re-exports within its own group.
const REEXPORTS: &[(&str, &str)] = &[];

/// Whether a file of group `from` may name group `to`. A group may always name itself.
fn may_name(from: Group, to: Group) -> bool {
    from == to
        || match from {
            Group::Core | Group::Update => false,
            Group::Harvest | Group::Platform => to == Group::Core,
            Group::Store => to == Group::Core || to == Group::Store,
            Group::Root => true,
        }
}

/// A transitional edge: a file at or below one of the modules `from` may name a path at or
/// below `to` (the path as written, before re-exports are resolved) until task `until`
/// removes it.
#[derive(Debug)]
struct Allowance {
    from: &'static [&'static str],
    to: &'static str,
    until: &'static str,
}

/// The core stores that still do their own I/O; each leaves when its I/O half moves to
/// `src/store/`.
const STORES_WITH_IO: &[&str] = &[
    "state::cache",
    "state::favorites",
    "state::overtime_adjustments",
    "state::project_budgets",
    "state::project_tracking_layout",
    "state::team",
    "state::templates",
];

const ALLOWANCES: &[Allowance] = &[
    Allowance {
        from: STORES_WITH_IO,
        to: "store::io",
        until: "Task 36",
    },
    Allowance {
        from: STORES_WITH_IO,
        to: "store::StoreError",
        until: "Task 36",
    },
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Ident(String),
    PathSep,
    Open,
    Close,
    Other(char),
}

fn is_ident_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Index after a comment, string or char literal starting at `i`, if one starts there.
fn skip_non_code(chars: &[char], i: usize) -> Option<usize> {
    let c = chars[i];
    let next = chars.get(i + 1).copied();
    if c == '/' && next == Some('/') {
        let len = chars[i..].iter().position(|&c| c == '\n');
        return Some(len.map_or(chars.len(), |len| i + len));
    }
    if c == '/' && next == Some('*') {
        let mut depth = 1;
        let mut j = i + 2;
        while j < chars.len() && depth > 0 {
            if chars[j] == '/' && chars.get(j + 1) == Some(&'*') {
                depth += 1;
                j += 2;
            } else if chars[j] == '*' && chars.get(j + 1) == Some(&'/') {
                depth -= 1;
                j += 2;
            } else {
                j += 1;
            }
        }
        return Some(j);
    }
    if let Some((mut j, hashes)) = raw_string_open(chars, i) {
        while j < chars.len() {
            if chars[j] == '"' && chars[j + 1..].iter().take(hashes).all(|&h| h == '#') {
                return Some(j + 1 + hashes);
            }
            j += 1;
        }
        return Some(j);
    }
    let char_literal = c == '\''
        && matches!(
            (chars.get(i + 1), chars.get(i + 2)),
            (Some('\\'), _) | (Some(_), Some('\''))
        );
    if c == '"' || char_literal {
        let mut j = i + 1;
        while j < chars.len() && chars[j] != c {
            j += if chars[j] == '\\' { 2 } else { 1 };
        }
        return Some(j + 1);
    }
    None
}

/// If a raw string starts at `i`, returns (index after the opening quote, hash count).
fn raw_string_open(chars: &[char], i: usize) -> Option<(usize, usize)> {
    if i > 0 && is_ident_char(chars[i - 1]) {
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

/// Identifiers, `::`, braces and single punctuation; comments and literals dropped.
fn tokens(src: &str) -> Vec<Tok> {
    let chars: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if let Some(end) = skip_non_code(&chars, i) {
            i = end;
            continue;
        }
        let c = chars[i];
        if is_ident_char(c) {
            let start = i;
            while i < chars.len() && is_ident_char(chars[i]) {
                i += 1;
            }
            out.push(Tok::Ident(chars[start..i].iter().collect()));
            continue;
        }
        if c == ':' && chars.get(i + 1) == Some(&':') {
            out.push(Tok::PathSep);
            i += 2;
            continue;
        }
        match c {
            '{' => out.push(Tok::Open),
            '}' => out.push(Tok::Close),
            c if c.is_whitespace() => {}
            c => out.push(Tok::Other(c)),
        }
        i += 1;
    }
    out
}

/// Parses a path tree at `i` (segments, `{...}` groups, `*`), returning every leaf path as
/// written and the index after the tree.
fn parse_tree(toks: &[Tok], mut i: usize) -> (Vec<Vec<String>>, usize) {
    let mut prefix = Vec::new();
    loop {
        match toks.get(i) {
            Some(Tok::Ident(s)) => {
                prefix.push(s.clone());
                i += 1;
                if toks.get(i) == Some(&Tok::PathSep) {
                    i += 1;
                } else {
                    return (vec![prefix], i);
                }
            }
            Some(Tok::Open) => {
                i += 1;
                let mut leaves = Vec::new();
                while let Some(tok) = toks.get(i) {
                    match tok {
                        Tok::Close => {
                            i += 1;
                            break;
                        }
                        Tok::Other(',') => i += 1,
                        Tok::Ident(s) if s == "as" => i += 2,
                        _ => {
                            let (subs, next) = parse_tree(toks, i);
                            i = next.max(i + 1);
                            leaves
                                .extend(subs.into_iter().map(|sub| [prefix.clone(), sub].concat()));
                        }
                    }
                }
                return (leaves, i);
            }
            Some(Tok::Other('*')) => return (vec![prefix], i + 1),
            _ => return (vec![prefix], i),
        }
    }
}

/// The module path a `crate`/`super`/`self` path names, or `None` if it climbs above the
/// crate root.
fn resolve(current: &[String], raw: &[String]) -> Option<Vec<String>> {
    let mut out = match raw.first().map(String::as_str) {
        Some("crate") => Vec::new(),
        Some("self") => current.to_vec(),
        Some("super") => current.split_last()?.1.to_vec(),
        _ => return None,
    };
    let mut rest = raw.iter().skip(1).peekable();
    while rest.peek().is_some_and(|s| *s == "super") {
        out.pop()?;
        rest.next();
    }
    out.extend(rest.filter(|s| *s != "self").cloned());
    Some(out)
}

fn starts_with(path: &[String], prefix: &str) -> bool {
    let prefix: Vec<&str> = prefix.split("::").collect();
    path.len() >= prefix.len() && path.iter().zip(&prefix).all(|(a, b)| a == b)
}

/// The group a module path belongs to; `None` if no row matches.
fn group_of(path: &[String]) -> Option<Group> {
    group_with(path, REEXPORTS)
}

/// The group a module path belongs to, resolving `reexports` first.
fn group_with(path: &[String], reexports: &[(&str, &str)]) -> Option<Group> {
    if path.is_empty() {
        return Some(Group::Root);
    }
    let mut path = path.to_vec();
    for (from, to) in reexports {
        if starts_with(&path, from) {
            let tail = path.split_off(from.split("::").count());
            path = to.split("::").map(String::from).chain(tail).collect();
        }
    }
    ROWS.iter()
        .filter(|(row, _)| starts_with(&path, row))
        .max_by_key(|(row, _)| row.split("::").count())
        .map(|&(_, group)| group)
}

/// Module path of a file below `src/`, from its path relative to the package root.
fn module_of(rel: &str) -> Vec<String> {
    let inner = rel
        .strip_prefix("src/")
        .unwrap_or(rel)
        .trim_end_matches(".rs");
    if inner == "lib" || inner == "main" {
        return Vec::new();
    }
    let mut parts: Vec<String> = inner.split('/').map(String::from).collect();
    if parts.last().is_some_and(|p| p == "mod") {
        parts.pop();
    }
    parts
}

/// Every path in `src` naming a group `rel` may not use, as messages. Allowances used are
/// added to `used` (indices into `ALLOWANCES`).
fn check(rel: &str, src: &str, used: &mut BTreeSet<usize>) -> Vec<String> {
    let file_module = module_of(rel);
    let Some(from) = group_of(&file_module) else {
        return vec![format!(
            "{rel}: module {} matches no row",
            file_module.join("::")
        )];
    };
    let toks = tokens(src);
    let mut problems = Vec::new();
    let mut depth = 0_usize;
    let mut inline: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Open => depth += 1,
            Tok::Close => {
                depth = depth.saturating_sub(1);
                if inline.last().is_some_and(|&(_, d)| d == depth) {
                    inline.pop();
                }
            }
            Tok::Ident(kw) if kw == "mod" => {
                if let (Some(Tok::Ident(name)), Some(Tok::Open)) =
                    (toks.get(i + 1), toks.get(i + 2))
                {
                    inline.push((name.clone(), depth));
                    i += 2;
                    continue;
                }
            }
            Tok::Ident(head)
                if head == "iced"
                    && NO_ICED.iter().any(|m| starts_with(&file_module, m))
                    && toks.get(i + 1) == Some(&Tok::PathSep)
                    && !matches!(
                        i.checked_sub(1).map(|p| &toks[p]),
                        Some(Tok::PathSep | Tok::Other('$'))
                    ) =>
            {
                problems.push(format!("{rel}: names iced, which {rel} may not"));
            }
            Tok::Ident(head)
                if matches!(head.as_str(), "crate" | "super" | "self")
                    && toks.get(i + 1) == Some(&Tok::PathSep)
                    && !matches!(
                        i.checked_sub(1).map(|p| &toks[p]),
                        Some(Tok::PathSep | Tok::Other('$'))
                    ) =>
            {
                let current: Vec<String> = file_module
                    .iter()
                    .cloned()
                    .chain(inline.iter().map(|(name, _)| name.clone()))
                    .collect();
                let (paths, next) = parse_tree(&toks, i);
                for raw in paths {
                    let written = raw.join("::");
                    let Some(path) = resolve(&current, &raw) else {
                        problems.push(format!("{rel}: {written} climbs above the crate root"));
                        continue;
                    };
                    let shown = path.join("::");
                    let Some(to) = group_of(&path) else {
                        problems.push(format!("{rel}: {written} ({shown}) matches no row"));
                        continue;
                    };
                    if may_name(from, to) {
                        continue;
                    }
                    let allowance = ALLOWANCES.iter().position(|a| {
                        a.from.iter().any(|m| starts_with(&file_module, m))
                            && starts_with(&path, a.to)
                    });
                    if let Some(index) = allowance {
                        used.insert(index);
                    } else {
                        problems.push(format!(
                            "{rel}: {from:?} file names {written} ({shown}, {to:?})"
                        ));
                    }
                }
                i = next;
                continue;
            }
            _ => {}
        }
        i += 1;
    }
    problems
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

#[test]
fn dependencies_point_one_way() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    rust_files(&root.join("src"), &mut files);
    let mut used = BTreeSet::new();
    let mut problems = Vec::new();
    for file in &files {
        let rel: Vec<String> = file
            .strip_prefix(root)
            .expect("file below the package root")
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let rel = rel.join("/");
        let src = fs::read_to_string(file).unwrap_or_else(|e| panic!("cannot read {rel}: {e}"));
        problems.extend(check(&rel, &src, &mut used));
    }
    for (index, allowance) in ALLOWANCES.iter().enumerate() {
        if !used.contains(&index) {
            problems.push(format!(
                "allowance {:?} -> {} (until {}) is no longer needed: remove it",
                allowance.from, allowance.to, allowance.until
            ));
        }
    }
    assert!(
        problems.is_empty(),
        "layer violations:\n{}",
        problems.join("\n")
    );
}

fn planted(rel: &str, src: &str) -> Vec<String> {
    check(rel, src, &mut BTreeSet::new())
}

#[test]
fn core_naming_platform_fails() {
    assert_eq!(
        planted("src/stats.rs", "fn f() { crate::autostart::is_enabled(); }").len(),
        1
    );
}

#[test]
fn harvest_naming_store_fails() {
    assert_eq!(
        planted("src/harvest/client.rs", "use crate::store::io::load_json;").len(),
        1
    );
}

#[test]
fn store_naming_harvest_fails() {
    let src = "use crate::harvest::client::HarvestClient;";
    assert_eq!(planted("src/store/io.rs", src).len(), 1);
}

#[test]
fn platform_naming_store_fails() {
    assert_eq!(
        planted("src/autostart.rs", "use crate::store::token::OsKeyring;").len(),
        1
    );
}

#[test]
fn update_naming_core_fails() {
    assert_eq!(
        planted("src/update_installer.rs", "use crate::time::Date;").len(),
        1
    );
}

#[test]
fn root_naming_an_unknown_module_fails() {
    assert_eq!(
        planted("src/app/mod.rs", "use crate::nowhere::Thing;").len(),
        1
    );
}

#[test]
fn a_file_outside_the_table_fails() {
    assert_eq!(planted("src/elsewhere.rs", "").len(), 1);
}

#[test]
fn super_in_an_inline_module_names_the_enclosing_file() {
    let src = "mod tests {\n    use super::*;\n}\n";
    assert!(planted("src/update_installer.rs", src).is_empty());
}

#[test]
fn super_super_climbs_one_module_per_super() {
    let ok = "mod a {\n    mod b {\n        use super::super::Foo;\n    }\n}\n";
    assert!(planted("src/harvest/models.rs", ok).is_empty());
    let bad = "mod tests {\n    use super::super::client::HarvestClient;\n}\n";
    assert_eq!(planted("src/harvest/models.rs", bad).len(), 1);
}

#[test]
fn an_inline_module_ends_at_its_closing_brace() {
    let src = "mod tests {\n    fn f() {}\n}\nuse self::x::Y;\n";
    assert!(planted("src/update_installer.rs", src).is_empty());
    let src = "mod tests {\n    fn f() {}\n}\nfn g() { super::autostart::enable(); }\n";
    assert_eq!(planted("src/stats.rs", src).len(), 1);
}

#[test]
fn grouped_use_checks_every_leaf() {
    let src = "use crate::{time::Date, autostart::{self, enable as on}, secret::ApiToken};";
    assert_eq!(planted("src/stats.rs", src).len(), 2);
}

#[test]
fn comments_and_strings_are_not_code() {
    let src = "// crate::autostart::enable\n/* crate::autostart */\nconst S: &str = \"crate::autostart::x\";\nconst C: char = '{';\n";
    assert!(planted("src/stats.rs", src).is_empty());
}

#[test]
fn a_reexport_counts_as_the_item_it_names() {
    let path: Vec<String> = ["state", "Thing"].map(String::from).to_vec();
    assert_eq!(group_with(&path, &[]), Some(Group::Core));
    let reexports = [("state::Thing", "store::error::Thing")];
    assert_eq!(group_with(&path, &reexports), Some(Group::Store));
}

#[test]
fn allowances_admit_only_their_edge() {
    let mut used = BTreeSet::new();
    let src = "use crate::store::io::load_json;";
    assert!(check("src/state/cache.rs", src, &mut used).is_empty());
    assert!(used.contains(&0));
    assert_eq!(planted("src/state/settings.rs", src).len(), 1);
    assert_eq!(planted("src/tray.rs", "use crate::app::Message;").len(), 1);
    assert_eq!(
        planted("src/autostart.rs", "use crate::app::Message;").len(),
        1
    );
    assert!(planted("src/state/cache.rs", src).is_empty());
    assert_eq!(
        planted("src/stats.rs", "use crate::store::io::load_json;").len(),
        1
    );
}

#[test]
fn tray_naming_iced_fails() {
    assert_eq!(planted("src/tray.rs", "use iced::Subscription;").len(), 1);
    assert_eq!(planted("src/tray.rs", "fn f() { iced::exit(); }").len(), 1);
    assert!(planted("src/tray.rs", "// iced::Subscription\nfn iced_x() {}").is_empty());
    assert!(planted("src/app/subscription.rs", "use iced::Subscription;").is_empty());
}
