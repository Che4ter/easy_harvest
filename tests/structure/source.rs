//! The Rust sources of the workspace, read the way rustc finds them: from the root of each
//! package along its `mod` declarations. So a new crate, page or test file cannot be missed, and
//! what only a test build contains is known without looking at file names.

use std::path::{Path, PathBuf};
use std::{fs, io};

use proc_macro2::{Delimiter, LineColumn, TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{Attribute, ImplItem, Item, Lit, Meta, Token, TraitItem};

use crate::common::package_dirs;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Name,
    Number,
    /// A string literal; the text is its value.
    Text,
    Sign,
}

/// One token. Macro calls are looked into, comments are no tokens.
#[derive(Debug)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) kind: Kind,
    pub(crate) at: LineColumn,
}

impl Word {
    pub(crate) fn is(&self, text: &str) -> bool {
        self.kind != Kind::Text && self.text == text
    }
}

#[derive(Debug)]
pub(crate) struct Source {
    /// Below the workspace root, with `/`.
    pub(crate) path: String,
    pub(crate) file: syn::File,
    /// The tokens outside of tests.
    pub(crate) words: Vec<Word>,
    /// Whether all of it is only in a test build.
    pub(crate) is_test: bool,
    /// The lines of its longer part, the code or the tests, with blank lines and comments.
    pub(crate) lines: usize,
}

impl Source {
    pub(crate) fn of(path: &str, text: &str, is_test: bool) -> io::Result<Self> {
        let named = |e: &dyn std::fmt::Display| io::Error::other(format!("{path}: {e}"));
        let file = syn::parse_file(text).map_err(|e| named(&e))?;
        let mut tests = TestParts(Vec::new());
        tests.visit_file(&file);
        let all = text.lines().count();
        let parts = tests.0.iter().map(|(from, to)| to.line + 1 - from.line);
        let in_tests = if is_test { all } else { parts.sum() };
        let mut words = Vec::new();
        if !is_test {
            let tokens: TokenStream = text.parse().map_err(|e| named(&e))?;
            flatten(tokens, &mut words);
            words.retain(|word| {
                !tests
                    .0
                    .iter()
                    .any(|(from, to)| (*from..*to).contains(&word.at))
            });
        }
        Ok(Self {
            path: path.to_owned(),
            file,
            words,
            is_test,
            lines: in_tests.max(all.saturating_sub(in_tests)),
        })
    }

    /// The package the file belongs to; empty for the root package.
    pub(crate) fn package(&self) -> &str {
        match self.path.strip_prefix("crates/") {
            Some(rest) => rest.split('/').next().unwrap_or(rest),
            None => "",
        }
    }
}

fn flatten(tokens: TokenStream, words: &mut Vec<Word>) {
    for token in tokens {
        let at = token.span().start();
        let mut push = |text: String, kind, at| words.push(Word { text, kind, at });
        match token {
            TokenTree::Ident(name) => push(name.to_string(), Kind::Name, at),
            TokenTree::Punct(sign) => push(sign.as_char().to_string(), Kind::Sign, at),
            TokenTree::Literal(literal) => {
                let text = literal.to_string();
                match Lit::new(literal) {
                    Lit::Str(found) => push(found.value(), Kind::Text, at),
                    Lit::Int(_) | Lit::Float(_) => push(text, Kind::Number, at),
                    _ => push(text, Kind::Text, at),
                }
            }
            TokenTree::Group(group) => {
                let (open, close) = match group.delimiter() {
                    Delimiter::Parenthesis => ("(", ")"),
                    Delimiter::Brace => ("{", "}"),
                    Delimiter::Bracket => ("[", "]"),
                    Delimiter::None => ("", ""),
                };
                push(open.to_owned(), Kind::Sign, at);
                flatten(group.stream(), words);
                let at = group.span_close().start();
                words.push(Word {
                    text: close.to_owned(),
                    kind: Kind::Sign,
                    at,
                });
            }
        }
    }
}

/// Whether an item with these attributes exists only in a test build. The features `test-utils`
/// count: only dev-dependencies turn them on.
pub(crate) fn is_test_only(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| match &attribute.meta {
        Meta::List(list) if list.path.is_ident("cfg") => list
            .parse_args::<Meta>()
            .is_ok_and(|condition| needs_test(&condition)),
        // `#[test]` and `#[tokio::test]`.
        meta => meta
            .path()
            .segments
            .last()
            .is_some_and(|last| last.ident == "test"),
    })
}

fn needs_test(condition: &Meta) -> bool {
    match condition {
        Meta::Path(path) => path.is_ident("test"),
        Meta::NameValue(pair) => {
            let is_helper = |lit: &Lit| matches!(lit, Lit::Str(s) if s.value() == "test-utils");
            pair.path.is_ident("feature")
                && matches!(&pair.value, syn::Expr::Lit(value) if is_helper(&value.lit))
        }
        Meta::List(list) => {
            let parse = Punctuated::<Meta, Token![,]>::parse_terminated;
            let Ok(parts) = list.parse_args_with(parse) else {
                return false;
            };
            if list.path.is_ident("all") {
                parts.iter().any(needs_test)
            } else {
                list.path.is_ident("any") && !parts.is_empty() && parts.iter().all(needs_test)
            }
        }
    }
}

pub(crate) fn attributes_of(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

pub(crate) fn attributes_in_impl(item: &ImplItem) -> &[Attribute] {
    match item {
        ImplItem::Const(item) => &item.attrs,
        ImplItem::Fn(item) => &item.attrs,
        ImplItem::Type(item) => &item.attrs,
        _ => &[],
    }
}

/// From where to where each item for tests goes.
struct TestParts(Vec<(LineColumn, LineColumn)>);

impl TestParts {
    fn note(&mut self, attributes: &[Attribute], item: &impl Spanned) -> bool {
        let is_test = is_test_only(attributes);
        if is_test {
            self.0.push((item.span().start(), item.span().end()));
        }
        is_test
    }
}

impl<'a> Visit<'a> for TestParts {
    fn visit_item(&mut self, i: &'a Item) {
        if !self.note(attributes_of(i), i) {
            visit::visit_item(self, i);
        }
    }

    fn visit_impl_item(&mut self, i: &'a ImplItem) {
        if !self.note(attributes_in_impl(i), i) {
            visit::visit_impl_item(self, i);
        }
    }

    fn visit_trait_item(&mut self, i: &'a TraitItem) {
        if let TraitItem::Fn(function) = i
            && self.note(&function.attrs, i)
        {
            return;
        }
        visit::visit_trait_item(self, i);
    }
}

/// Every source of the workspace below `root`.
pub(crate) fn workspace(root: &Path) -> io::Result<Vec<Source>> {
    let mut reader = Reader {
        root,
        sources: Vec::new(),
    };
    let mut on_disk = Vec::new();
    for package in package_dirs(root) {
        let src = package.join("src");
        for name in ["lib.rs", "main.rs"] {
            let file = src.join(name);
            if file.is_file() {
                reader.read(&file, &src, false)?;
            }
        }
        reader.targets(&src.join("bin"), false)?;
        rust_files(&src, &mut on_disk)?;
        // What users do not get is read as tests are.
        for name in ["tests", "examples", "benches"] {
            let dir = package.join(name);
            reader.targets(&dir, true)?;
            rust_files(&dir, &mut on_disk)?;
        }
    }
    for file in on_disk {
        let path = reader.name(&file);
        // Shared by several test targets.
        if !path.contains("tests/common/") && !reader.sources.iter().any(|s| s.path == path) {
            return Err(io::Error::other(format!(
                "{path} is no target and no `mod` leads to it: add the `mod`, or delete the file; \
                 a `mod` inside of a macro is not seen here, so write it outside"
            )));
        }
    }
    Ok(reader.sources)
}

struct Reader<'a> {
    root: &'a Path,
    sources: Vec<Source>,
}

impl Reader<'_> {
    fn name(&self, file: &Path) -> String {
        let below = file.strip_prefix(self.root).unwrap_or(file);
        below.to_string_lossy().replace('\\', "/")
    }

    /// Reads each file and each folder with a `main.rs` in `dir`, as cargo finds its targets.
    fn targets(&mut self, dir: &Path, is_test: bool) -> io::Result<()> {
        for target in entries(dir)? {
            if target.extension().is_some_and(|ext| ext == "rs") {
                self.read(&target, dir, is_test)?;
            } else if target.join("main.rs").is_file() {
                self.read(&target.join("main.rs"), &target, is_test)?;
            }
        }
        Ok(())
    }

    /// Reads `file`, whose modules lie in `dir`, and them.
    fn read(&mut self, file: &Path, dir: &Path, is_test: bool) -> io::Result<()> {
        let path = self.name(file);
        let text = fs::read_to_string(file)
            .map_err(|e| io::Error::new(e.kind(), format!("{path}: {e}")))?;
        let source = Source::of(&path, &text, is_test)?;
        let mut modules = Vec::new();
        declared(&source.file.items, dir, is_test, &mut modules)?;
        self.sources.push(source);
        for (dir, name, is_test) in modules {
            let below = dir.join(&name);
            let flat = dir.join(format!("{name}.rs"));
            let file = if flat.is_file() {
                flat
            } else {
                below.join("mod.rs")
            };
            self.read(&file, &below, is_test)?;
        }
        Ok(())
    }
}

/// The modules in files of their own that `items` declare: the folder, the name, whether it is
/// only for tests.
fn declared(
    items: &[Item],
    dir: &Path,
    is_test: bool,
    found: &mut Vec<(PathBuf, String, bool)>,
) -> io::Result<()> {
    for item in items {
        let Item::Mod(module) = item else { continue };
        // The modules shared by test targets are no part of what is measured.
        if module.attrs.iter().any(|a| a.path().is_ident("path")) {
            if is_test {
                continue;
            }
            let name = &module.ident;
            return Err(io::Error::other(format!(
                "module {name} has a #[path]: put the file where rustc looks for it"
            )));
        }
        let name = module.ident.to_string();
        let is_test = is_test || is_test_only(&module.attrs);
        match &module.content {
            Some((_, items)) => declared(items, &dir.join(&name), is_test, found)?,
            None if name == "common" && dir.ends_with("tests") => {}
            None => found.push((dir.to_path_buf(), name, is_test)),
        }
    }
    Ok(())
}

fn entries(dir: &Path) -> io::Result<Vec<PathBuf>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut found = fs::read_dir(dir)?
        .map(|entry| entry.map(|e| e.path()))
        .collect::<io::Result<Vec<_>>>()?;
    found.sort();
    Ok(found)
}

fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for path in entries(dir)? {
        if path.is_dir() {
            rust_files(&path, found)?;
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            found.push(path);
        }
    }
    Ok(())
}
