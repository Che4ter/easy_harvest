//! The measures: what is counted in the sources, and what to do instead of adding one more.

use std::collections::BTreeSet;

use syn::visit::Visit;
use syn::{Expr, FnArg, GenericArgument, PathArguments, Type};

use crate::facts::{Facts, names_in};
use crate::source::{Kind, Word};

mod writes;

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
pub(crate) const LIMITS: [Measure; 19] = [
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
        name: "old-fields",
        counts: old_fields,
        instead: "The facts are in `Employment`. What an older version has in this field is taken over once, in `state/employment/import.rs`.",
    },
    Measure {
        name: "unchecked-writes",
        counts: writes::unchecked_writes,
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

/// The fields `old_…` of the settings and of a member, which only older versions go on with. The files
/// that declare the two types set them for a new one, and the import reads and writes them. A method
/// in `settings.rs` or `team.rs` that hands one of them out is not seen.
fn old_fields(all: &[Facts<'_>]) -> Vec<Place> {
    const TYPES: [&str; 2] = ["Settings", "TeamMember"];
    const IMPORT: &str = "src/state/employment/import.rs";
    // The one place in the app that hands them over.
    const IMPORT_IN_APP: &str = "src/app/pensum/import.rs";
    let mut fields = BTreeSet::new();
    let mut declared_in = BTreeSet::new();
    for facts in all {
        let is_one = |item: &&&syn::ItemStruct| TYPES.iter().any(|name| item.ident == name);
        for item in facts.structs.iter().filter(is_one) {
            let names = item.fields.iter().filter_map(|f| f.ident.as_ref());
            let names = names.map(ToString::to_string);
            let old: Vec<_> = names.filter(|name| name.starts_with("old_")).collect();
            if !old.is_empty() {
                declared_in.insert(facts.source.path.as_str());
            }
            fields.extend(old);
        }
    }
    let is_field = |rest: &[Word]| {
        let first = rest.first();
        first.is_some_and(|word| word.kind == Kind::Name && fields.contains(&word.text))
    };
    let is_call = |rest: &[Word]| starts_with(rest, &["OldPerson", ":", ":"]);
    let outside = all
        .iter()
        .filter(|f| !f.source.path.ends_with(IMPORT))
        .filter(|f| !declared_in.contains(f.source.path.as_str()));
    outside
        .flat_map(|facts| {
            let mut found = words(facts, is_field);
            if facts.source.path != IMPORT_IN_APP {
                found.extend(words(facts, is_call));
            }
            found
        })
        .collect()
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
