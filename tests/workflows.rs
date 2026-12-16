//! Checks over `.github/workflows/*.yml` without a YAML parser: a line scan of `run:` values
//! (block scalars included) and of `dtolnay/rust-toolchain` steps.

use std::fs;
use std::io;
use std::path::PathBuf;

/// Cargo subcommands that must run with `--locked` (RSDEP-09).
const LOCKED_SUBCOMMANDS: [&str; 5] = ["build", "test", "clippy", "bundle", "install"];

/// `cargo bundle` 0.12.0 has no `--locked` flag (its argument list is in its `main.rs`), so
/// the command is exempt; the release step runs `cargo build --release --locked` first, which
/// fails on a stale lockfile before bundling starts.
const LOCKED_EXEMPT: [&str; 1] = ["cargo bundle"];

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Every command line a workflow runs: the value of each `run:` key, one entry per line of a
/// block scalar (`|`, `>`, with chomping or indentation indicators). Comments and blank lines
/// are skipped, and a line ending in a backslash is joined with the next one.
fn run_commands(src: &str) -> Vec<String> {
    let mut commands = Vec::new();
    let mut lines = src.lines().peekable();
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed
            .strip_prefix("run:")
            .or_else(|| trimmed.strip_prefix("- run:"))
        else {
            continue;
        };
        let key_indent = indent(line) + (trimmed.len() - trimmed.trim_start_matches("- ").len());
        let value = rest.trim();
        let is_block = value.starts_with('|') || value.starts_with('>');
        if !is_block {
            if !value.is_empty() && !value.starts_with('#') {
                commands.push(value.to_owned());
            }
            continue;
        }
        let mut pending = String::new();
        while let Some(next) = lines.peek() {
            if !next.trim().is_empty() && indent(next) <= key_indent {
                break;
            }
            let next = lines.next().unwrap_or_default().trim();
            if next.is_empty() || next.starts_with('#') {
                continue;
            }
            if let Some(joined) = next.strip_suffix('\\') {
                pending.push_str(joined);
                pending.push(' ');
            } else {
                pending.push_str(next);
                commands.push(std::mem::take(&mut pending));
            }
        }
        if !pending.is_empty() {
            commands.push(pending);
        }
    }
    commands
}

/// Commands (split at `&&`, `||`, `;` and `|`) that start a locked-required cargo subcommand
/// and lack `--locked` without being exempt.
fn unlocked_cargo_commands(src: &str) -> Vec<String> {
    run_commands(src)
        .iter()
        .flat_map(|line| {
            line.split(['&', '|', ';'])
                .map(str::trim)
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|cmd| {
            let mut words = cmd.split_whitespace();
            words.next() == Some("cargo")
                && words
                    .next()
                    .is_some_and(|sub| LOCKED_SUBCOMMANDS.contains(&sub))
                && !cmd.split_whitespace().any(|w| w == "--locked")
                && !LOCKED_EXEMPT.iter().any(|exempt| cmd.starts_with(exempt))
        })
        .collect()
}

/// The `toolchain:` value of each `dtolnay/rust-toolchain` step (`None` when a step sets none).
fn toolchains(src: &str) -> Vec<Option<String>> {
    let lines: Vec<&str> = src.lines().collect();
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !line.contains("uses: dtolnay/rust-toolchain@") {
            continue;
        }
        let step_indent = indent(line);
        let mut value = None;
        for next in &lines[i + 1..] {
            let trimmed = next.trim_start();
            if trimmed.is_empty() {
                continue;
            }
            if indent(next) < step_indent
                || (indent(next) == step_indent && trimmed.starts_with("- "))
            {
                break;
            }
            if let Some(v) = trimmed.strip_prefix("toolchain:") {
                value = Some(v.split('#').next().unwrap_or_default().trim().to_owned());
            }
        }
        found.push(value);
    }
    found
}

fn workflows() -> io::Result<Vec<(String, String)>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".github/workflows");
    let mut files = Vec::new();
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "yml") {
            let name = path
                .file_name()
                .map_or_default(|n| n.to_string_lossy().into_owned());
            files.push((name, fs::read_to_string(&path)?));
        }
    }
    files.sort();
    Ok(files)
}

#[test]
fn every_cargo_step_is_locked() -> io::Result<()> {
    let files = workflows()?;
    assert!(!files.is_empty(), "no workflow files found");
    for (name, src) in files {
        let unlocked = unlocked_cargo_commands(&src);
        assert!(
            unlocked.is_empty(),
            "{name}: cargo commands without --locked: {unlocked:?}"
        );
    }
    Ok(())
}

#[test]
fn toolchain_is_pinned() -> io::Result<()> {
    let files = workflows()?;
    let ci = files
        .iter()
        .find(|(name, _)| name == "ci.yml")
        .map_or_default(|(_, src)| src.as_str());
    let expected = toolchains(ci)
        .into_iter()
        .next()
        .flatten()
        .expect("ci.yml pins a toolchain");
    assert_ne!(expected, "stable", "ci.yml must pin a version");
    for (name, src) in files {
        for toolchain in toolchains(&src) {
            assert_eq!(
                toolchain.as_deref(),
                Some(expected.as_str()),
                "{name}: toolchain differs from ci.yml"
            );
        }
    }
    Ok(())
}

#[test]
fn run_block_second_line_is_found() {
    let src = "steps:\n  - name: x\n    run: |\n      echo hi\n      cargo test\n  - name: y\n    run: cargo fmt\n";
    assert_eq!(run_commands(src), ["echo hi", "cargo test", "cargo fmt"]);
    assert_eq!(unlocked_cargo_commands(src), ["cargo test"]);
}

#[test]
fn comment_lines_are_not_commands() {
    let src = "    run: |\n      # cargo test\n      echo ok\n";
    assert_eq!(run_commands(src), ["echo ok"]);
    assert!(unlocked_cargo_commands(src).is_empty());
}

#[test]
fn continuation_lines_are_joined_and_locked_is_seen() {
    let src = "    run: |\n      cargo clippy \\\n        --locked\n      cargo build --release && cargo test\n";
    assert_eq!(
        unlocked_cargo_commands(src),
        ["cargo build --release", "cargo test"]
    );
}

#[test]
fn toolchain_scan_reads_each_step() {
    let src = "  - uses: dtolnay/rust-toolchain@abc # stable\n    with:\n      toolchain: 1.2.3 # pin\n  - uses: dtolnay/rust-toolchain@abc\n";
    assert_eq!(toolchains(src), [Some("1.2.3".to_owned()), None]);
}
