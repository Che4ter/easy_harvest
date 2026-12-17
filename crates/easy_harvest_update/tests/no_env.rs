#![cfg(test)]
//! The update crate reads no `env!`: the app passes its own version and repository URL.
//! `version.workspace = true` makes the crate's `CARGO_PKG_VERSION` equal the app's, so the
//! app's version tests alone would not catch an `env!` creeping back in.

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// The code lines of `source` that read a compile-time environment variable. Comment lines
/// (this crate's docs name `env!`) are skipped.
fn env_reads(source: &str) -> Vec<&str> {
    source
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .filter(|l| l.contains("env!(") || l.contains("option_env!("))
        .collect()
}

#[test]
fn the_crate_source_reads_no_env_macro() {
    let mut files = Vec::new();
    rust_files(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut files,
    );
    assert!(!files.is_empty());
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        let hits = env_reads(&source);
        assert!(hits.is_empty(), "{} reads env!: {hits:?}", file.display());
    }
}

#[test]
fn the_scan_finds_a_planted_read_and_skips_comments() {
    assert_eq!(
        env_reads(r#"const V: &str = env!("CARGO_PKG_VERSION");"#).len(),
        1
    );
    assert_eq!(env_reads(r#"let v = option_env!("X");"#).len(), 1);
    assert!(env_reads("//! reads no `env!(`\n// option_env!(").is_empty());
}
