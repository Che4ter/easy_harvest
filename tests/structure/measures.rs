//! The measures: what is counted in the sources, and what to do instead of adding one more.

use std::collections::BTreeSet;

use syn::visit::Visit;
use syn::{Expr, FnArg, GenericArgument, PathArguments, Type};

use crate::facts::{Facts, names_in};
use crate::source::{Kind, Word};

/// The type of the root state.
const ROOT: &str = "EasyHarvest";
/// `cargo clippy` counts its lines as this file does; one function may fill a screen, not two.
const LONGEST_FUNCTION: usize = 80;
const LONGEST_FILE: usize = 800;
/// More than this and the arguments want a struct; `self` counts, as for clippy.
const MOST_ARGUMENTS: usize = 5;

/// Two can be two facts; of the structs with three nearly all hold states that cannot be.
const MOST_BOOLS: usize = 2;

/// `path:line`, or only `path`.
pub(crate) type Place = String;

pub(crate) struct Measure {
    /// As in `structure-budget.txt`.
    pub(crate) name: &'static str,
    pub(crate) counts: fn(&[Facts<'_>]) -> Vec<Place>,
    /// What to do instead.
    pub(crate) instead: &'static str,
}

/// These fail above and below their line.
pub(crate) const LIMITS: [Measure; 18] = [
    Measure {
        name: "root-fields",
        counts: root_fields,
        instead: "A field of one page belongs in the state of that page (RSUI-05).",
    },
    Measure {
        name: "second-names-of-the-root",
        counts: second_names_of_the_root,
        instead: "Write `EasyHarvest`: the other counts look for this name.",
    },
    Measure {
        name: "whole-app-in-views",
        counts: whole_app_in_views,
        instead: "A view takes the state of its page and the values it draws (RSUI-04).",
    },
    Measure {
        name: "ui-in-logic",
        counts: ui_in_logic,
        instead: "Formats and names that both need belong in core, not in `ui` (EHDESIGN-02).",
    },
    Measure {
        name: "open-modules",
        counts: open_modules,
        instead: "Name the few items the binary and `tests/` need. In a `pub mod` the compiler reports no unused item.",
    },
    Measure {
        name: "errors-as-text",
        counts: errors_as_text,
        instead: "Return an error enum; `app::report` makes the text at the `Task` (EHERR-01, RSUI-03).",
    },
    Measure {
        name: "bool-structs",
        counts: bool_structs,
        instead: "Three bools allow eight states: use an enum with the states that exist.",
    },
    Measure {
        name: "bool-functions",
        counts: bool_functions,
        instead: "Use an enum per meaning (EH-11). At 0 (then the tests too): `max-fn-params-bools = 1` in both clippy.toml, and this line goes.",
    },
    Measure {
        name: "many-arguments",
        counts: many_arguments,
        instead: "Put what belongs together into a struct. At 0 (then the tests too): `too-many-arguments-threshold = 5` in both clippy.toml, and this line goes.",
    },
    Measure {
        name: "long-functions",
        counts: long_functions,
        instead: "Give each part a function of its own. At 0 (then the tests too): `too-many-lines-threshold = 80` in both clippy.toml, and this line goes.",
    },
    Measure {
        name: "long-files",
        counts: long_files,
        instead: "Split the file, or its tests, by topic (EHDESIGN-15).",
    },
    Measure {
        name: "dates-as-text",
        counts: dates_as_text,
        instead: "Use `core::time` and read the text once, where it comes in (EH-16). What a user is typing is named `*_input`.",
    },
    Measure {
        name: "system-branches",
        counts: system_branches,
        instead: "The platform crate offers the same function on every system (EHDESIGN-07).",
    },
    Measure {
        name: "unused-public",
        counts: unused_public,
        instead: "No other package names it outside of tests: `pub(crate)`, or away with it; what a test of another package needs stands behind `test-util`.",
    },
    Measure {
        name: "empty-spaces",
        counts: empty_spaces,
        instead: "For nothing return `None`: an empty `Space` still gets the gap before and after it. In front of a text field put both into one child, or the field loses the focus when the part comes or goes.",
    },
    Measure {
        name: "sizes-in-pages",
        counts: sizes_in_pages,
        instead: "Take the words, controls, surfaces and gaps of `src/ui/kit` and `src/ui/theme.rs`. A size that only one place needs (a column width) stays in its page: raise the line and say why.",
    },
    Measure {
        name: "looks-in-pages",
        counts: looks_in_pages,
        instead: "Take the button, field, card or row that `src/ui/kit` has. A look that only one place needs stays in its page: raise the line and say why. One that a second place needs goes to the kit, where it does not count.",
    },
    Measure {
        name: "unchecked-writes",
        counts: unchecked_writes,
        instead: "Write a file of the data folder with `schema::write_file`, or call `schema::check` first: an app that is too old writes nothing there.",
    },
];

/// These are only printed: a helper cut out of a long function and a test for a fixed error raise
/// them, so a limit would stop good work.
pub(crate) const REPORTED: [Measure; 2] = [
    Measure {
        name: "root-functions",
        counts: root_functions,
        instead: "Falls as the pages get a state and an `update` of their own (RSUI-04).",
    },
    Measure {
        name: "state-set-by-tests",
        counts: state_set_by_tests,
        instead: "Bring the app there with messages, files and the stub server, as a user would.",
    },
];

fn at(facts: &Facts<'_>, line: usize) -> Place {
    format!("{}:{line}", facts.source.path)
}

/// Whether `path` is the module `module` or below it.
fn is_in(path: &str, module: &str) -> bool {
    path.strip_prefix(module)
        .is_some_and(|rest| rest == ".rs" || rest.starts_with('/'))
}

/// The sources of the root package.
fn of_app<'a, 'b>(all: &'b [Facts<'a>]) -> impl Iterator<Item = &'b Facts<'a>> {
    all.iter().filter(|f| f.source.package().is_empty())
}

/// The places in `facts` where a word and what follows it answer `is_place`.
fn words(facts: &Facts<'_>, is_place: impl Fn(&[Word]) -> bool) -> Vec<Place> {
    let words = &facts.source.words;
    let mut found = Vec::new();
    for start in 0..words.len() {
        if let Some(rest) = words.get(start..)
            && let Some(first) = rest.first()
            && is_place(rest)
        {
            found.push(at(facts, first.at.line));
        }
    }
    found
}

fn starts_with(words: &[Word], start: &[&str]) -> bool {
    words.len() >= start.len() && words.iter().zip(start).all(|(word, text)| word.is(text))
}

/// What stands in the brackets that `words` begin with.
fn inside(words: &[Word]) -> &[Word] {
    let mut depth = 0_usize;
    for (index, word) in words.iter().enumerate() {
        if word.kind == Kind::Sign {
            match word.text.as_str() {
                "(" | "[" | "{" => depth += 1,
                ")" | "]" | "}" => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if depth == 0 {
            return words.get(1..index).unwrap_or_default();
        }
    }
    &[]
}

fn root_fields(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in of_app(all) {
        for item in facts.structs.iter().filter(|s| s.ident == ROOT) {
            for name in item.fields.iter().filter_map(|f| f.ident.as_ref()) {
                found.push(at(facts, name.span().start().line));
            }
        }
    }
    found
}

fn root_functions(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in of_app(all).filter(|f| !is_in(&f.source.path, "src/ui")) {
        for function in &facts.functions {
            let takes_root = function.sig.inputs.iter().any(|input| match input {
                FnArg::Typed(input) => names_in(&input.ty).iter().any(|name| name == ROOT),
                FnArg::Receiver(_) => false,
            });
            if takes_root || function.owner.as_deref() == Some(ROOT) {
                found.push(at(facts, function.sig.ident.span().start().line));
            }
        }
    }
    found
}

/// `use … EasyHarvest as X`, and a `type` that names it.
fn second_names_of_the_root(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in of_app(all) {
        let (mut in_import, mut in_alias) = (false, false);
        let words = &facts.source.words;
        for (word, next) in words.iter().zip(words.iter().skip(1)) {
            in_import = (in_import || word.is("use")) && !word.is(";");
            in_alias = (in_alias || word.is("type")) && !word.is(";");
            if word.is(ROOT) && (in_alias || (in_import && next.is("as"))) {
                found.push(at(facts, word.at.line));
            }
        }
    }
    found
}

fn whole_app_in_views(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in of_app(all).filter(|f| is_in(&f.source.path, "src/ui")) {
        let mut in_import = false;
        for word in &facts.source.words {
            in_import = (in_import || word.is("use")) && !word.is(";");
            if word.is(ROOT) && !in_import {
                found.push(at(facts, word.at.line));
            }
        }
    }
    found
}

/// The view of the root puts the pages together, so it names them. `app.rs` counts: what it
/// imports, its modules reach through `super`.
fn ui_in_logic(all: &[Facts<'_>]) -> Vec<Place> {
    of_app(all)
        .filter(|f| is_in(&f.source.path, "src/app"))
        .filter(|f| !is_in(&f.source.path, "src/app/view"))
        .flat_map(|facts| {
            words(facts, |rest| match rest {
                [root, a, b, after @ ..] if root.is("crate") || root.is("super") => {
                    a.is(":") && b.is(":") && (starts_with(after, &["ui"]) || is_ui_in(after))
                }
                _ => false,
            })
        })
        .collect()
}

/// Whether `words` begin with a group of imports that has one from `ui`.
fn is_ui_in(words: &[Word]) -> bool {
    let group = inside(words);
    let after_comma = group.windows(2);
    words.first().is_some_and(|word| word.is("{"))
        && (starts_with(group, &["ui"])
            || after_comma
                .into_iter()
                .any(|pair| starts_with(pair, &[",", "ui"])))
}

/// The modules of the root package that are open to the outside, and what opens one as a whole.
fn open_modules(all: &[Facts<'_>]) -> Vec<Place> {
    let lib = of_app(all).filter(|f| f.source.path == "src/lib.rs");
    lib.flat_map(|facts| {
        words(facts, |rest| {
            let is_glob = |rest: &[Word]| {
                let end = rest.iter().position(|word| word.is(";"));
                let import = rest.get(..end.unwrap_or(0)).unwrap_or_default();
                import.iter().any(|word| word.is("*"))
            };
            starts_with(rest, &["pub", "mod"])
                || (starts_with(rest, &["pub", "use"]) && is_glob(rest))
        })
    })
    .collect()
}

fn errors_as_text(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in all {
        for (ty, line) in &facts.results {
            let mut errors = TextErrors(0);
            errors.visit_type(ty);
            found.extend((0..errors.0).map(|_| at(facts, *line)));
        }
    }
    found
}

/// Counts each `Result` whose error is a text or nothing.
struct TextErrors(usize);

impl Visit<'_> for TextErrors {
    fn visit_type_path(&mut self, i: &syn::TypePath) {
        if let Some(last) = i.path.segments.last()
            && last.ident == "Result"
            && let PathArguments::AngleBracketed(arguments) = &last.arguments
            && arguments.args.len() == 2
            && let Some(GenericArgument::Type(error)) = arguments.args.last()
            && is_text_or_nothing(error)
        {
            self.0 += 1;
        }
        syn::visit::visit_type_path(self, i);
    }
}

fn is_text_or_nothing(ty: &Type) -> bool {
    match ty {
        Type::Tuple(tuple) => tuple.elems.is_empty(),
        ty => is_text(ty),
    }
}

/// `String`, `&str`, and these in an `Option`, `Box` or `Cow`.
fn is_text(ty: &Type) -> bool {
    let is_wrapper =
        |name: &String| ["Option", "Box", "Cow", "std", "borrow", "string"].contains(&&**name);
    let names = names_in(ty);
    let mut rest = names
        .iter()
        // A lifetime.
        .filter(|name| *name != "static" && name.len() > 1)
        .filter(|name| !is_wrapper(name));
    matches!(ty, Type::Path(_) | Type::Reference(_))
        && rest
            .next()
            .is_some_and(|name| name == "String" || name == "str")
        && rest.next().is_none()
}

/// Assignments to a field of the root, or to something inside of it.
fn state_set_by_tests(all: &[Facts<'_>]) -> Vec<Place> {
    let fields: BTreeSet<String> = of_app(all)
        .flat_map(|f| &f.structs)
        .filter(|item| item.ident == ROOT)
        .flat_map(|item| &item.fields)
        .filter_map(|f| f.ident.as_ref().map(ToString::to_string))
        .collect();
    let mut found = Vec::new();
    for facts in of_app(all) {
        for (left, line) in &facts.set_in_tests {
            if field_of_variable(left).is_some_and(|field| fields.contains(&field)) {
                found.push(at(facts, *line));
            }
        }
    }
    found
}

/// `now` for `app.now` and for `app.now.x[0].y`.
fn field_of_variable(expr: &Expr) -> Option<String> {
    let inner = match expr {
        Expr::Field(field) => {
            if matches!(&*field.base, Expr::Path(_)) {
                return match &field.member {
                    syn::Member::Named(name) => Some(name.to_string()),
                    syn::Member::Unnamed(_) => None,
                };
            }
            &field.base
        }
        Expr::Index(index) => &index.expr,
        Expr::MethodCall(call) => &call.receiver,
        Expr::Paren(paren) => &paren.expr,
        Expr::Unary(unary) => &unary.expr,
        Expr::Try(tried) => &tried.expr,
        _ => return None,
    };
    field_of_variable(inner)
}

fn is_bool(ty: &Type) -> bool {
    matches!(ty, Type::Path(path) if path.path.is_ident("bool"))
}

fn is_read(item: &syn::ItemStruct) -> bool {
    item.attrs.iter().any(|attribute| {
        attribute.path().is_ident("derive")
            && attribute.meta.require_list().is_ok_and(|derives| {
                let mut names = derives.tokens.clone().into_iter();
                names.any(|name| name.to_string() == "Deserialize")
            })
    })
}

/// A record that is read from a file or from Harvest has the fields it has there.
fn bool_structs(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in all {
        for item in facts.structs.iter().filter(|item| !is_read(item)) {
            if item.fields.iter().filter(|f| is_bool(&f.ty)).count() > MOST_BOOLS {
                found.push(at(facts, item.ident.span().start().line));
            }
        }
    }
    found
}

fn functions(
    all: &[Facts<'_>],
    is_place: impl Fn(&crate::facts::Function<'_>) -> bool,
) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in all {
        for function in facts.functions.iter().filter(|f| is_place(f)) {
            found.push(at(facts, function.sig.ident.span().start().line));
        }
    }
    found
}

fn bool_functions(all: &[Facts<'_>]) -> Vec<Place> {
    functions(all, |function| {
        let is_flag = |input: &&FnArg| matches!(input, FnArg::Typed(input) if is_bool(&input.ty));
        function.sig.inputs.iter().filter(is_flag).count() > 1
    })
}

fn many_arguments(all: &[Facts<'_>]) -> Vec<Place> {
    functions(all, |function| function.sig.inputs.len() > MOST_ARGUMENTS)
}

fn long_functions(all: &[Facts<'_>]) -> Vec<Place> {
    functions(all, |function| function.lines > LONGEST_FUNCTION)
}

/// One for each 50 lines over the limit that a file has begun: a changed test in a long file may
/// need a line more, a new one belongs elsewhere.
fn long_files(all: &[Facts<'_>]) -> Vec<Place> {
    let over = |f: &Facts<'_>| {
        let lines = f.source.lines.saturating_sub(LONGEST_FILE);
        lines.div_ceil(50)
    };
    let places = all.iter().map(|f| vec![f.source.path.clone(); over(f)]);
    places.flatten().collect()
}

fn dates_as_text(all: &[Facts<'_>]) -> Vec<Place> {
    // Every `from` and `to` that is a text is a date so far.
    let is_date = |name: &str| {
        ["date", "from", "to"].contains(&name) || name.ends_with("_date") || name.ends_with("_at")
    };
    let mut found = Vec::new();
    for facts in all {
        let dates = facts.types.iter().filter(|t| is_date(&t.name));
        let texts = dates.filter(|t| is_text(t.ty));
        found.extend(texts.map(|t| at(facts, t.line)));
    }
    found
}

fn system_branches(all: &[Facts<'_>]) -> Vec<Place> {
    let is_system = |word: &Word| {
        ["target_os", "target_family", "unix", "windows"]
            .iter()
            .any(|system| word.is(system))
    };
    of_app(all)
        .flat_map(|facts| {
            words(facts, |rest| {
                let after = match rest {
                    [first, sign, after @ ..] if first.is("cfg") && sign.is("!") => after,
                    [first, after @ ..] if first.is("cfg") || first.is("cfg_attr") => after,
                    _ => return false,
                };
                after.first().is_some_and(|word| word.is("("))
                    && inside(after).iter().any(is_system)
            })
        })
        .collect()
}

/// The public items of the library crates that no other package names, nor a public
/// declaration of their own. Two items of one name hide each other; that counts too few.
fn unused_public(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    let packages: BTreeSet<&str> = all.iter().map(|f| f.source.package()).collect();
    for package in packages.into_iter().filter(|p| !p.is_empty()) {
        let (own, others): (Vec<_>, Vec<_>) =
            all.iter().partition(|f| f.source.package() == package);
        let mut used: BTreeSet<&str> = own
            .iter()
            .flat_map(|f| &f.named_in_public)
            .map(String::as_str)
            .collect();
        let words = others.iter().flat_map(|f| &f.source.words);
        used.extend(words.filter(|w| w.kind == Kind::Name).map(|w| &*w.text));
        for facts in own {
            for (name, line) in facts
                .public
                .iter()
                .filter(|(name, _)| !used.contains(&**name))
            {
                found.push(format!("{} ({name})", at(facts, *line)));
            }
        }
    }
    found
}

/// Where sizes and looks are at home.
fn is_kit(path: &str) -> bool {
    is_in(path, "src/ui/kit") || path == "src/ui/theme.rs"
}

/// A size given as a number, or a constant of a page that hides one.
fn sizes_in_pages(all: &[Facts<'_>]) -> Vec<Place> {
    const SIZES: [&str; 9] = [
        "size",
        "padding",
        "spacing",
        "width",
        "height",
        "max_width",
        "max_height",
        "line_height",
        "radius",
    ];
    let mut found = Vec::new();
    for facts in of_app(all).filter(|f| !is_kit(&f.source.path)) {
        found.extend(words(facts, |rest| match rest {
            [dot, name, after @ ..] if dot.is(".") && SIZES.iter().any(|size| name.is(size)) => {
                after.first().is_some_and(|word| word.is("(")) && {
                    let arguments = inside(after);
                    arguments.iter().any(|word| word.kind == Kind::Number)
                        // Shares of the free width are no sizes.
                        && !arguments.iter().any(|word| word.is("FillPortion"))
                }
            }
            _ => false,
        }));
        let path = &facts.source.path;
        if is_in(path, "src/ui") || is_in(path, "src/app/view") {
            for typed in facts.types.iter().filter(|t| t.is_constant) {
                let names = names_in(typed.ty);
                let is_size = |name: &String| {
                    ["f32", "u16", "Padding", "Pixels", "Length"].contains(&&**name)
                };
                if names.iter().any(is_size) {
                    found.push(at(facts, typed.line));
                }
            }
        }
    }
    found
}

fn looks_in_pages(all: &[Facts<'_>]) -> Vec<Place> {
    let mut found = Vec::new();
    for facts in of_app(all).filter(|f| !is_kit(&f.source.path)) {
        found.extend(words(facts, |rest| starts_with(rest, &[".", "style", "("])));
        let words = &facts.source.words;
        found.extend(self::words(facts, |rest| {
            starts_with(rest, &["Button", ":", ":", "new"])
                || starts_with(rest, &["TextInput", ":", ":", "new"])
        }));
        for (before, pair) in words.iter().zip(words.windows(2).skip(1)) {
            if let [name, open] = pair
                && (name.is("button") || name.is("text_input"))
                && open.is("(")
                && !before.is("fn")
                && !before.is(".")
            {
                found.push(at(facts, name.at.line));
            }
        }
    }
    found
}

/// A `container` around it is a painted shape, not nothing.
fn empty_spaces(all: &[Facts<'_>]) -> Vec<Place> {
    const EMPTY: [&str; 6] = ["Space", ":", ":", "new", "(", ")"];
    let is_empty = |rest: &[Word]| {
        let after = rest.get(EMPTY.len()..).unwrap_or_default();
        let has_size = starts_with(after, &[".", "width"]) || starts_with(after, &[".", "height"]);
        starts_with(rest, &EMPTY) && !has_size
    };
    let mut found = Vec::new();
    for facts in of_app(all).filter(|f| !is_kit(&f.source.path)) {
        let words = &facts.source.words;
        for (index, word) in words.iter().enumerate() {
            let (before, rest) = words.split_at(index);
            let is_shape =
                matches!(before, [.., name, open] if name.is("container") && open.is("("));
            if is_empty(rest) && !is_shape {
                found.push(at(facts, word.at.line));
            }
        }
    }
    found
}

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
const WRITES_OF: [(&str, &str); 8] = [
    ("DirBuilder", "new"),
    ("File", "create"),
    ("File", "create_new"),
    ("File", "options"),
    ("OpenOptions", "new"),
    ("fs", "write"),
    ("io", "create"),
    ("taken_back", "remove"),
];

/// The functions that write without a look at the number of the folder: the file below [`STORE`] or
/// that of the app, the name (empty for all in the file), and why.
const UNCHECKED: [(&str, &str, &str); 12] = [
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
fn unchecked_writes(all: &[Facts<'_>]) -> Vec<Place> {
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
