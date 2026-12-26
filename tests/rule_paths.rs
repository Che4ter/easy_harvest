//! The rules on errors and on security load for the files named under `paths:` at their top. A
//! crate that is missing there is written without them, and nothing says so.

mod common;

use std::fs;
use std::path::Path;

/// The own rules of the crates that read files, the network and the system.
const RULES: [&str; 2] = ["project-rust-errors.md", "project-rust-security.md"];

/// Has no I/O, so neither file is about it.
const WITHOUT_IO: &str = "easy_harvest_core";

/// The entries of the list `paths:` between the two `---` at the top of a rule file.
fn paths(rule: &str) -> Vec<&str> {
    rule.lines()
        .skip(1)
        .take_while(|line| line.trim() != "---")
        .skip_while(|line| line.trim() != "paths:")
        .skip(1)
        .map_while(|line| line.trim().strip_prefix("- "))
        .map(|path| path.trim_matches('"'))
        .collect()
}

#[test]
fn only_the_list_at_the_top_counts() {
    let rule = "---\npaths:\n  - \"crates/a/**\"\n  - \"src/b.rs\"\nother:\n  - \"c\"\n---\npaths:\n  - \"d\"\n";
    assert_eq!(paths(rule), ["crates/a/**", "src/b.rs"]);
}

#[test]
fn the_rules_on_errors_and_security_load_for_every_crate_with_io() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let rules = root.join(".claude/rules");
    assert!(
        rules.is_dir(),
        "{} is missing in this checkout, so nobody knows which crates its rules load for. The folder .claude belongs to the repository.",
        rules.display()
    );
    let packages = common::package_dirs(root);
    let crates: Vec<_> = packages
        .iter()
        .skip(1)
        .filter_map(|dir| dir.file_name()?.to_str())
        .filter(|&name| name != WITHOUT_IO)
        .collect();
    assert!(!crates.is_empty(), "no crate below crates/");
    for rule in RULES {
        let text = fs::read_to_string(rules.join(rule)).unwrap_or_else(|e| panic!("{rule}: {e}"));
        let listed = paths(&text);
        for name in &crates {
            let path = format!("crates/{name}/**");
            assert!(
                listed.contains(&path.as_str()),
                "\"{path}\" is missing under `paths:` in .claude/rules/{rule}"
            );
        }
    }
}
