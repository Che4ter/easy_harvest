//! Which functions write into the data folder without a look at its number.

use super::{Place, at, inside, starts_with};
use crate::facts::Facts;
use crate::source::Word;

/// The crate that writes the files of the data folder. The app writes them only through it.
const STORE: &str = "crates/easy_harvest_store/src/";

/// What changes a file or a folder, when it is called.
const WRITES: [&str; 20] = [
    "atomic_write",
    "atomic_write_if",
    "check_writable",
    "copy",
    "create_dir",
    "create_dir_all",
    "hard_link",
    "keep_as_copy",
    "keep_copy",
    "persist",
    "persist_noclobber",
    "remove_dir",
    "remove_dir_all",
    "remove_file",
    "rename",
    "rename_new",
    "set_permissions",
    "symlink",
    "symlink_file",
    "write_beside",
];

/// The same with the module in front, because the name alone says too little.
const WRITES_OF: [(&str, &str); 9] = [
    ("DirBuilder", "new"),
    ("File", "create"),
    ("File", "create_new"),
    ("File", "options"),
    ("OpenOptions", "new"),
    ("fs", "write"),
    ("io", "create"),
    ("io", "create_if"),
    ("taken_back", "remove"),
];

/// The functions that write without a look at the number of the folder: the file below [`STORE`] or
/// that of the app, the name (empty for all in the file), and why.
const UNCHECKED: [(&str, &str, &str); 13] = [
    ("io.rs", "", "what the others write with: they are counted"),
    ("taken_back.rs", "", "the same, for the rest of a save"),
    (
        "bootstrap.rs",
        "save",
        "a file of this computer, outside the folder",
    ),
    ("migrate.rs", "create_dir", "its callers are counted"),
    ("migrate.rs", "undo", "removes only what this copy has made"),
    (
        "rights.rs",
        "remove_bits",
        "`restrict_data_dir` checks; the others are outside the folder",
    ),
    (
        "schema.rs",
        "replace",
        "the user has said that this version may write",
    ),
    ("schema.rs", "replace_damaged", "the same"),
    ("schema.rs", "write", "it reads the number itself"),
    (
        "schema.rs",
        "write_file_if",
        "`write_file` gives it the look, which it asks right before the rename too",
    ),
    (
        "schema.rs",
        "write_new_file_if",
        "the same, for a file that was not there",
    ),
    (
        "src/instance.rs",
        "claim_in",
        "the lock file of this computer, outside the folder",
    ),
    (
        "src/logging.rs",
        "install",
        "the log, which is off while its folder is inside",
    ),
];

/// The functions of the store and of the app that write and do not call [`is_checked`]. A line of
/// [`UNCHECKED`] that names none counts too, so the list cannot get old. An import that hides the
/// module of `fs::write` counts as well.
///
/// What it does not see: a look that comes after the write, is in another branch or about another
/// folder; a write through a name given with `as`, a macro, a function handed over by its name, or
/// the crate of somebody else; and the other crates of this workspace, whose files are not in the
/// data folder.
pub(super) fn unchecked_writes(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    let mut unused: Vec<_> = UNCHECKED.iter().collect();
    for facts in all {
        let path = facts.source.path.as_str();
        let in_store = path.strip_prefix(STORE);
        let Some(file) = in_store.or_else(|| path.starts_with("src/").then_some(path)) else {
            continue;
        };
        found.extend(hidden_writes(&facts.source.words).map(|word| at(facts, word.at.line)));
        for (name, body) in bodies(&facts.source.words) {
            if !writes(body) || is_checked(body, file == "schema.rs") {
                continue;
            }
            let is_named = |(of, function, _): &(&str, &str, &str)| {
                *of == file && (function.is_empty() || name.is(function))
            };
            unused.retain(|line| !is_named(line));
            if !UNCHECKED.iter().any(is_named) {
                found.push(at(facts, name.at.line));
            }
        }
    }
    // The examples have one file, which is not the whole store.
    let is_whole = all
        .iter()
        .any(|f| f.source.path == format!("{STORE}lib.rs"));
    let unused = unused.iter().filter(|_| is_whole);
    found.extend(unused.map(|(file, function, _)| format!("{STORE}{file} ({function})")));
    found
}

/// The name and the body of each function in `words`; one inside another is part of it.
fn bodies(words: &[Word]) -> Vec<(&Word, &[Word])> {
    let mut found = Vec::new();
    let mut rest = words;
    while let [first, after @ ..] = rest {
        rest = after;
        let ([name, declared @ ..], true) = (after, first.is("fn")) else {
            continue;
        };
        // The type `fn(…)` has no name, and a function of a trait can be without a body.
        let start = declared
            .iter()
            .position(|word| word.is("{") || word.is(";"));
        let Some(body) = start.and_then(|start| declared.get(start..)) else {
            continue;
        };
        if !name.is("(") && body.first().is_some_and(|word| word.is("{")) {
            let body = inside(body);
            found.push((name, body));
            rest = declared
                .get(start.unwrap_or_default() + body.len()..)
                .unwrap_or_default();
        }
    }
    found
}

/// Whether `body` looks at the number, with the function of the module `schema`; `is_at_home` there,
/// where it is called without the module.
fn is_checked(body: &[Word], is_at_home: bool) -> bool {
    let is_look = |words: &[Word]| starts_with(words, &["schema", ":", ":", "check", "("]);
    body.windows(5).any(is_look) || is_at_home && is_called(body, "check")
}

/// The imports that make a bare `write(…)` one of `std::fs`.
fn hidden_writes(words: &[Word]) -> impl Iterator<Item = &Word> {
    let imports = words.split(|word| word.is(";") || word.is("}"));
    imports.filter_map(|words| {
        let start = words.iter().position(|word| word.is("use"))?;
        let import = words.get(start..)?;
        let is_of_fs = import
            .windows(2)
            .any(|pair| starts_with(pair, &["fs", ":"]));
        let mut names = import
            .iter()
            .filter(|word| word.is("write") || word.is("*"));
        names.next().filter(|_| is_of_fs)
    })
}

fn is_called(body: &[Word], name: &str) -> bool {
    body.windows(2).any(|pair| starts_with(pair, &[name, "("]))
}

fn writes(body: &[Word]) -> bool {
    WRITES.iter().any(|name| is_called(body, name))
        || WRITES_OF.iter().any(|(module, name)| {
            let call = [module, ":", ":", name, "("];
            body.windows(call.len())
                .any(|words| starts_with(words, &call))
        })
}
