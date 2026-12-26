//! Each measure seen counting what it is for, and not counting what only looks like it.

use std::collections::BTreeMap;
use std::{fs, io};

use super::facts::Facts;
use super::measures::{LIMITS, REPORTED};
use super::source::{self, Source};
use super::{Budget, lowered, parse_budget, problems};

/// The sources of an invented workspace.
fn invented(files: &[(&str, &str)]) -> Vec<Source> {
    let read = |(path, text): &(&str, &str)| Source::of(path, text, path.contains("tests"));
    files.iter().map(read).collect::<io::Result<_>>().unwrap()
}

/// What `measure` counts in `files`.
fn places(measure: &str, files: &[(&str, &str)]) -> Vec<String> {
    let sources = invented(files);
    let facts: Vec<Facts<'_>> = sources.iter().map(Facts::of).collect();
    let mut all = LIMITS.iter().chain(&REPORTED);
    let measure = all.find(|m| m.name == measure).unwrap();
    (measure.counts)(&facts)
}

fn count(measure: &str, path: &str, text: &str) -> usize {
    places(measure, &[(path, text)]).len()
}

#[test]
fn a_field_of_the_root_counts_not_one_of_a_page() {
    let root = "pub struct EasyHarvest { page: Page, pub now: Time }";
    assert_eq!(count("root-fields", "src/app.rs", root), 2);
    let page = "struct TeamPage { a: u8, b: u8 } #[cfg(test)] struct EasyHarvest { a: u8 }";
    assert_eq!(count("root-fields", "src/app.rs", page), 0);
}

#[test]
fn a_function_counts_when_it_can_reach_the_whole_app() {
    let free = "fn a(app: &mut EasyHarvest) {} fn b(x: Option<&EasyHarvest>) {}";
    assert_eq!(count("root-functions", "src/app/x.rs", free), 2);
    let methods = "impl EasyHarvest { fn a(&self) {} fn b() {} #[cfg(test)] fn c(&self) {} }";
    assert_eq!(count("root-functions", "src/app/x.rs", methods), 2);
    let own = "impl TeamPage { fn a(&mut self) {} } fn b(page: &TeamPage) -> EasyHarvest {}";
    assert_eq!(count("root-functions", "src/app/x.rs", own), 0);
}

#[test]
fn a_view_counts_when_it_names_the_app() {
    let view = "use crate::app::EasyHarvest;\n// EasyHarvest\nfn a(app: &EasyHarvest) {}";
    assert_eq!(count("whole-app-in-views", "src/ui/new_page.rs", view), 1);
    assert_eq!(count("whole-app-in-views", "src/app/x.rs", view), 0);
    let page = "/// Of the EasyHarvest state.\nfn a(page: &TeamPage) -> &str { \"EasyHarvest\" }";
    assert_eq!(count("whole-app-in-views", "src/ui/new_page.rs", page), 0);
}

#[test]
fn a_second_name_of_the_app_counts() {
    let second = "use super::{EasyHarvest as App, Message}; pub(crate) type Root = EasyHarvest;
        type Step<'a> = Box<dyn Fn(&'a mut EasyHarvest)>;";
    assert_eq!(count("second-names-of-the-root", "src/app/x.rs", second), 3);
    let own = "pub use app::EasyHarvest; use iced::Task as Job; type Page = TeamPage;
        impl EasyHarvest {} fn a() { <EasyHarvest as Default>::default() }
        #[cfg(test)] type Case = fn(&mut EasyHarvest);";
    assert_eq!(count("second-names-of-the-root", "src/app/x.rs", own), 0);
}

#[test]
fn logic_that_uses_the_views_counts() {
    let uses = "use crate::ui::signed; fn a() { crate::ui::signed(1.0) }";
    assert_eq!(count("ui-in-logic", "src/app/x.rs", uses), 2);
    assert_eq!(count("ui-in-logic", "src/app.rs", uses), 2);
    assert_eq!(count("ui-in-logic", "src/app/view.rs", uses), 0);
    let grouped = "use crate::{ui::signed, app::Page}; use super::{Page, ui};";
    assert_eq!(count("ui-in-logic", "src/app/x.rs", grouped), 2);
    let other = "use crate::app::ui_text; use crate::{app::Page, ui_text}; mod tests { }";
    assert_eq!(count("ui-in-logic", "src/app/x.rs", other), 0);
}

#[test]
fn a_module_open_to_the_outside_counts() {
    let open = "pub mod app;\npub mod ui { }\npub use app::*;";
    assert_eq!(count("open-modules", "src/lib.rs", open), 3);
    assert_eq!(count("open-modules", "crates/a/src/lib.rs", open), 0);
    let named = "mod app; pub(crate) mod ui; pub use app::{Start, run}; use app::*;
        #[cfg(test)] pub mod help {}";
    assert_eq!(count("open-modules", "src/lib.rs", named), 0);
}

#[test]
fn an_error_that_is_a_text_counts() {
    let text = "fn a() -> Result<u8, String> {} fn b() -> Result<Vec<u8>, &'static str> {}
        async fn c() -> Option<Result<u8, ()>> {} type R = Result<u8, Box<str>>;";
    assert_eq!(count("errors-as-text", "crates/a/src/lib.rs", text), 4);
    let typed = "fn a() -> Result<String, ReadError> {} fn b() -> io::Result<String> {}
        fn c() -> Result<(), StoreError> {} enum Message { Loaded(Result<u8, String>) }
        #[cfg(test)] fn d() -> Result<(), String> {}";
    assert_eq!(count("errors-as-text", "crates/a/src/lib.rs", typed), 0);
}

#[test]
fn a_test_that_sets_the_root_counts() {
    let root = (
        "src/app.rs",
        "struct EasyHarvest { now: u8, team: Team } fn a(app: &mut EasyHarvest) { app.now = 1; }",
    );
    let test =
        "fn a() { app.now = 1; app.team.form[0].name = x; other.team.member(1).unwrap().id += 1; }";
    let found = places("state-set-by-tests", &[root, ("src/app/tests.rs", test)]);
    assert_eq!(found.len(), 3);
    let harmless = "fn a() { form.name = 1; let now = app.now; assert!(app.now == 1); now = 2; }";
    let found = places(
        "state-set-by-tests",
        &[root, ("src/app/tests.rs", harmless)],
    );
    assert_eq!(found, Vec::<String>::new());
    let inline = "#[cfg(test)] mod tests { fn a() { app.now = 1; } }";
    let found = places("state-set-by-tests", &[root, ("src/app/x.rs", inline)]);
    assert_eq!(found.len(), 1);
}

#[test]
fn three_bools_of_a_struct_and_two_of_a_function_count() {
    let three = "struct A { a: bool, pub b: bool, c: bool }";
    assert_eq!(count("bool-structs", "src/x.rs", three), 1);
    let two = "struct A { a: bool, b: bool } fn f(a: bool, b: bool) {}";
    assert_eq!(count("bool-structs", "src/x.rs", two), 0);
    assert_eq!(count("bool-functions", "src/x.rs", two), 1);
    let one = "struct A { a: bool, b: Kind } impl A { fn f(&self, a: bool, b: &Kind) -> bool {} }";
    assert_eq!(count("bool-structs", "src/x.rs", one), 0);
    let read = "#[derive(Debug, serde::Deserialize)] struct A { a: bool, b: bool, c: bool }";
    assert_eq!(count("bool-structs", "src/x.rs", read), 0);
    assert_eq!(count("bool-functions", "src/x.rs", one), 0);
}

#[test]
fn six_arguments_count() {
    let six = "impl A { fn f(&self, a: u8, b: u8, c: u8, d: u8, e: u8) {} }";
    assert_eq!(count("many-arguments", "crates/a/src/lib.rs", six), 1);
    let five = "fn f(a: (u8, u8), b: u8, c: u8, d: u8, e: u8) {}";
    assert_eq!(count("many-arguments", "crates/a/src/lib.rs", five), 0);
}

#[test]
fn a_function_of_81_lines_counts_without_its_comments() {
    let long = format!("fn f() {{\n{}}}", "    a();\n".repeat(81));
    assert_eq!(count("long-functions", "src/x.rs", &long), 1);
    let commented = format!("fn f() {{\n{}}}", "    // Why.\n\n    a();\n".repeat(80));
    assert_eq!(count("long-functions", "src/x.rs", &commented), 0);
}

#[test]
fn each_50_lines_over_800_count_in_the_code_or_in_the_tests() {
    let lines = |n| "// a line\n".repeat(n);
    let file = |code, tests| {
        let tests = lines(tests);
        format!("{}#[cfg(test)]\nmod tests {{\n{tests}}}\n", lines(code))
    };
    for (code, tests, over) in [(800, 797, 0), (801, 797, 1), (800, 847, 1), (850, 848, 2)] {
        let found = count("long-files", "src/x.rs", &file(code, tests));
        assert_eq!(found, over, "{code} {tests}");
    }
    let found = places("long-files", &[("tests/it.rs", &lines(851))]);
    assert_eq!(found, ["tests/it.rs", "tests/it.rs"]);
}

#[test]
fn a_date_kept_as_text_counts() {
    let text = "struct A { spent_date: String, created_at: Option<String> }
        fn f(from: &str, to: Option<&str>) {}";
    assert_eq!(count("dates-as-text", "src/x.rs", text), 4);
    let typed = "struct A { spent_date: Date, date_input: String, update: String }
        fn f(from: Date, text: &str) {}";
    assert_eq!(count("dates-as-text", "src/x.rs", typed), 0);
}

#[test]
fn a_branch_for_one_system_counts() {
    let branch = "#[cfg(not(target_os = \"macos\"))] fn f() { if cfg!(windows) {} }
        #[cfg_attr(unix, expect(dead_code))] fn g() {}";
    assert_eq!(count("system-branches", "src/app/x.rs", branch), 3);
    assert_eq!(count("system-branches", "crates/a/src/lib.rs", branch), 0);
    let other = "#![cfg_attr(not(debug_assertions), windows_subsystem = \"windows\")]
        #[cfg(test)] fn f() { if cfg!(windows) {} } fn g() { windows(); }";
    assert_eq!(count("system-branches", "src/app/x.rs", other), 0);
}

#[test]
fn a_public_item_nobody_else_names_counts() {
    let store = "pub fn load() -> Loaded {} pub enum Loaded { A } pub fn only_here() { load() }
        pub(crate) fn inside() {} #[cfg(any(test, feature = \"test-util\"))] pub fn fake() {}";
    let app = ("src/app.rs", "fn a() { store::load(); }\n// only_here");
    let test = ("tests/it.rs", "fn t() { store::only_here(); }");
    let found = places(
        "unused-public",
        &[("crates/a/src/lib.rs", store), app, test],
    );
    assert_eq!(found, ["crates/a/src/lib.rs:1 (only_here)"]);
}

#[test]
fn a_size_chosen_in_a_page_counts() {
    let sizes = "const LEFT: f32 = 7.0;
        fn v() { column![text(a).size(13), row![b].padding([4.0, LEFT])].spacing(if x { 4 } else { 6 }) }";
    assert_eq!(count("sizes-in-pages", "src/ui/new_page.rs", sizes), 4);
    assert_eq!(count("sizes-in-pages", "src/ui/kit/steps.rs", sizes), 0);
    let steps = "const MOST: usize = 8;
        fn v() { column![text(a).size(BODY)].spacing(ITEM).width(Length::FillPortion(3)).height(Length::Fill) }";
    assert_eq!(count("sizes-in-pages", "src/ui/new_page.rs", steps), 0);
}

#[test]
fn a_look_made_in_a_page_counts() {
    let looks = "fn v() { container(row![button(text(a)), text_input(h, v)]).style(|_| own()) }";
    assert_eq!(count("looks-in-pages", "src/ui/new_page.rs", looks), 3);
    let built = "fn v() { row![Button::new(text(a)), TextInput::new(h, v)] }";
    assert_eq!(count("looks-in-pages", "src/ui/new_page.rs", built), 2);
    let kit = "fn v() { card(control(a, Look::Primary, Height::Regular)) } fn button(a: u8) {}";
    assert_eq!(count("looks-in-pages", "src/ui/new_page.rs", kit), 0);
}

#[test]
fn an_empty_space_counts() {
    let empty = "fn v() { column![Space::new(), a]; Space::new().into() }";
    assert_eq!(count("empty-spaces", "src/ui/new_page.rs", empty), 2);
    let gap = "fn v() -> Option<Element> { row![a, Space::new().width(Length::Fill), b];
        container(Space::new()).style(line); None }";
    assert_eq!(count("empty-spaces", "src/ui/new_page.rs", gap), 0);
}

#[test]
fn only_what_every_build_for_users_lacks_is_a_test() {
    let text =
        "#[cfg(all(test, unix))] fn a(date: &str) {} #[cfg(any(test, windows))] fn b(date: &str) {}
        #[cfg(not(test))] fn c(date: &str) {} #[tokio::test] async fn d(date: &str) {}";
    assert_eq!(count("dates-as-text", "src/x.rs", text), 2);
}

/// Its callers would not be counted.
#[test]
fn a_new_write_that_the_store_offers_counts_until_it_is_in_the_list() {
    let io = "crates/easy_harvest_store/src/io.rs";
    let count = |text: &str| count("unchecked-writes", io, text);
    for new in [
        "pub(crate) fn bake(a: &Path) { fs::write(a, data) }",
        "pub fn bake(a: &Path) { atomic_write(a, data) }",
        "fn stir(a: &Path) { fs::remove_file(a) } #[inline] pub const fn bake(a: &Path) { stir(a) }",
    ] {
        assert_eq!(count(new), 1, "{new}");
    }
    for known in [
        "fn bake(a: &Path) { fs::write(a, data) }",
        "pub(crate) fn atomic_write(a: &Path) { fs::write(a, data) }",
        "pub(crate) fn create(a: &Path) { fs::write(a, data) }",
        "pub(crate) fn bake(a: &Path) { fs::read(a) }",
        "pub(crate) fn bake(a: &Path) { schema::check(a)?; fs::write(a, data) }",
    ] {
        assert_eq!(count(known), 0, "{known}");
    }
}

/// Every limit has its line, all of them `now`.
fn budget(now: usize) -> Budget {
    let lines = LIMITS.iter().map(|m| (m.name.to_owned(), (now, 0)));
    lines.collect()
}

#[test]
fn a_count_above_or_below_its_line_fails() {
    let sources = invented(&[("src/app.rs", "struct EasyHarvest { page: Page }")]);
    let facts: Vec<Facts<'_>> = sources.iter().map(Facts::of).collect();
    let mut budget = budget(0);
    let found = problems(&facts, &budget);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("root-fields: 1, the budget is 0"),
        "{found:?}"
    );
    assert!(found[0].contains("src/app.rs:1"), "{found:?}");
    budget.insert("root-fields".to_owned(), (1, 0));
    assert_eq!(problems(&facts, &budget), Vec::<String>::new());
    budget.insert("root-fields".to_owned(), (2, 0));
    let found = problems(&facts, &budget);
    assert!(found[0].contains("lower_the_budget"), "{found:?}");
}

#[test]
fn what_is_only_reported_fails_nothing() {
    let sources = invented(&[("src/app/x.rs", "fn a(app: &EasyHarvest) {}")]);
    let facts: Vec<Facts<'_>> = sources.iter().map(Facts::of).collect();
    assert_eq!(problems(&facts, &budget(0)), Vec::<String>::new());
}

#[test]
fn a_measure_without_a_line_and_a_line_without_a_measure_fail() {
    let mut budget = budget(0);
    budget.remove("root-fields");
    budget.insert("roots".to_owned(), (0, 0));
    let found = problems(&[], &budget);
    assert_eq!(found.len(), 2, "{found:?}");
}

#[test]
fn a_field_of_an_older_version_counts_outside_of_the_import() {
    let settings = "pub struct Settings { pub account: String, pub old_share: f64 }
        impl Settings { fn new() -> Self { Self { account: String::new(), old_share: 1.0 } } }";
    let member = "pub struct TeamMember { pub old_share: f64 }";
    let other = "struct Folder { old_dir: PathBuf } fn a(x: &Folder) { x.old_dir.exists(); }";
    let reads = "fn a(s: &Settings, m: &TeamMember) { s.old_share; m.old_share; s.account; }";
    let state = "crates/easy_harvest_core/src/state";
    let [settings_file, member_file, import] =
        ["settings.rs", "team.rs", "employment/import.rs"].map(|file| format!("{state}/{file}"));
    let count = |path: &str| {
        let files = [
            (&*settings_file, settings),
            (&*member_file, member),
            ("src/app/folder.rs", other),
            (path, reads),
        ];
        places("old-fields", &files).len()
    };
    assert_eq!(count(&import), 0);
    assert_eq!(count("src/app/person.rs"), 2);

    // Whoever makes a person of the import from them reads them too.
    let calls = "use easy_harvest_core::state::employment::OldPerson;
        fn a(s: &Settings, m: &TeamMember) { OldPerson::user(s); OldPerson::member(m, 41.0); }";
    let count = |path: &str| places("old-fields", &[(path, calls)]).len();
    assert_eq!(count(&import), 0);
    assert_eq!(count("src/app/pensum/import.rs"), 0);
    assert_eq!(count("src/app/person.rs"), 2);
}

#[test]
fn a_write_in_the_store_counts_without_a_look_at_the_number() {
    let count = |path: &str, text: &str| count("unchecked-writes", path, text);
    let store = "crates/easy_harvest_store/src/cake.rs";
    for body in [
        "io::atomic_write(path, data)",
        "std::fs::write(path, data)",
        "std::fs::rename(a, b)",
        "fs::remove_file(path)",
        "File::create(path)",
        "File::create_new(path)",
        "File::options().append(true).open(path)",
        "std::fs::OpenOptions::new().write(true).open(path)",
        "std::fs::DirBuilder::new().create(path)",
        "std::fs::hard_link(a, b)",
        "std::os::unix::fs::symlink(a, b)",
        "io::atomic_write_if(path, data, hook)",
        "io::create(path, data)",
        "io::create_if(path, data, hook)",
        "taken_back::remove(path, ours)",
        "files.for_each(|file| { keep_copy(file); })",
    ] {
        let text = format!("fn bake() {{ {body}; }}");
        assert_eq!(count(store, &text), 1, "{body}");
        assert_eq!(count("src/app/cake.rs", &text), 1, "the app, {body}");
        let of_update = "crates/easy_harvest_update/src/cake.rs";
        assert_eq!(count(of_update, &text), 0, "outside the folder");
        let checked = format!("fn bake() {{ schema::check(dir)?; {body}; }}");
        assert_eq!(count(store, &checked), 0, "{body}");
        for other in ["check(dir)?", "cake::check(dir)?", "self.check(dir)?"] {
            let text = format!("fn bake() {{ {other}; {body}; }}");
            assert_eq!(count(store, &text), 1, "{other} is not that of the number");
        }
    }
    // The name alone says too little where it is used.
    for import in ["std::fs::write", "std::fs::{File, write}", "std::fs::*"] {
        let text = format!("use {import}; fn bake() {{ write(path, data); }}");
        assert_eq!(count(store, &text), 1, "{import}");
    }
    assert_eq!(
        count(store, "use std::fs::{self, File}; use fmt::Write;"),
        0
    );
    let one_way = "fn a() { schema::write_file(dir, path, data) } fn b() { fs::read(path) }";
    assert_eq!(count(store, one_way), 0);
    // A look in one function says nothing about the next one.
    let two = "fn a() { schema::check(dir) } impl X { fn b(f: fn(u8)) { rename(a, b) } }";
    assert_eq!(count(store, two), 1);
    let in_a_test = "#[cfg(test)] mod tests { fn a() { fs::write(path, data) } }";
    assert_eq!(count(store, in_a_test), 0);
    let named = "crates/easy_harvest_store/src/migrate.rs";
    let text = "fn undo() { remove_file(a) } fn redo() { remove_file(a) }";
    assert_eq!(count(named, text), 1);
}

#[test]
fn a_bad_budget_is_refused() {
    for text in ["a 1", "a 1 0 0", "a x 0", "a 1 2", "a 1 0\na 1 0"] {
        parse_budget(text).unwrap_err();
    }
    let read = parse_budget("# why\n\na 3 1\nb 2 0  # the cake has 2\n").unwrap();
    let lines = [("a".to_owned(), (3, 1)), ("b".to_owned(), (2, 0))];
    assert_eq!(read, Budget::from(lines));
}

#[test]
fn the_budget_is_lowered_and_never_raised() {
    let text = "# a 9 9\na-800 800 5\nb 7 2  # why\nc 1 0\nd 3 3\n";
    let counts = BTreeMap::from([("a-800", 6), ("b", 5), ("c", 4), ("d", 2)]);
    let lower = "# a 9 9\na-800 6 5\nb 5 2  # why\nc 1 0\nd 2 2\n";
    assert_eq!(lowered(text, &counts), lower);
    assert_eq!(lowered(lower, &counts), lower);
}

#[test]
fn a_new_crate_and_a_new_module_are_found_and_a_lost_file_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let write = |path: &str, text: &str| {
        let file = dir.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    };
    write("src/lib.rs", "mod page; #[cfg(test)] mod helper;");
    write("src/page.rs", "mod part;");
    write("src/page/part.rs", "");
    write("src/helper.rs", "mod deep;");
    write("src/helper/deep.rs", "");
    write("src/bin/tool.rs", "");
    write("src/bin/big/main.rs", "mod part;");
    write("src/bin/big/part.rs", "");
    write("examples/show.rs", "");
    write("crates/new/src/lib.rs", "");
    write("tests/it.rs", "");
    let read = source::workspace(dir.path()).unwrap();
    let found: Vec<_> = read.iter().map(|s| (&*s.path, s.is_test)).collect();
    assert_eq!(
        found,
        [
            ("src/lib.rs", false),
            ("src/page.rs", false),
            ("src/page/part.rs", false),
            ("src/helper.rs", true),
            ("src/helper/deep.rs", true),
            ("src/bin/big/main.rs", false),
            ("src/bin/big/part.rs", false),
            ("src/bin/tool.rs", false),
            ("tests/it.rs", true),
            ("examples/show.rs", true),
            ("crates/new/src/lib.rs", false),
        ]
    );
    write("src/lost.rs", "");
    let error = source::workspace(dir.path()).unwrap_err();
    assert!(error.to_string().contains("src/lost.rs"), "{error}");
}
