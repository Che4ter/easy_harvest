//! When CI runs, what it runs on each system and who fills its caches.

use std::fs;
use std::io;
use std::path::PathBuf;

fn workflow(name: &str) -> io::Result<String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    fs::read_to_string(root.join(".github/workflows").join(name))
}

/// The lines of a workflow without comments and blank lines.
fn code(src: &str) -> Vec<&str> {
    src.lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty() && !line.trim_start().starts_with('#'))
        .collect()
}

/// The lines of each job.
fn jobs(src: &str) -> Vec<Vec<&str>> {
    let mut found: Vec<Vec<&str>> = Vec::new();
    for line in code(src).into_iter().skip_while(|line| *line != "jobs:") {
        if line.starts_with("  ") && !line.starts_with("   ") {
            found.push(Vec::new());
        } else if let Some(job) = found.last_mut() {
            job.push(line.trim());
        }
    }
    found
}

const LINT: &str = "run: cargo clippy --workspace --all-targets --locked";
const CHECK: &str = "run: cargo check --workspace --locked";
const DOC: &str = "run: cargo doc --workspace --no-deps --locked";
const TEST: &str = "run: cargo test --workspace --locked --no-fail-fast";

/// What each system has to run. The jobs of one system share the work.
const NEEDED: [(&str, &[&str]); 3] = [
    (
        "ubuntu-latest",
        &[
            "run: cargo fmt --check",
            LINT,
            CHECK,
            "run: '\"$RUNNER_TEMP/cargo-hack\" hack check --workspace --each-feature --no-dev-deps --offline'",
            DOC,
            "run: scripts/check-disallowed.sh",
            "run: scripts/check-disallowed.sh crates/easy_harvest_core/clippy.toml",
            "run: scripts/check-core-deps.sh",
            "run: scripts/check-license-lists.sh",
            TEST,
            "run: scripts/check-budgets.sh",
            "run: scripts/test-clippy-feedback.sh",
            "run: scripts/test-check-disallowed.sh",
            "run: cargo shear --locked --deny-warnings",
            "run: cargo build --release --locked",
            "run: scripts/third-party-licenses.sh \"$RUNNER_TEMP/documents\"",
            "run: scripts/sbom.sh \"$RUNNER_TEMP/documents\"",
            "run: bash scripts/check-glibc.sh target/release/easy_harvest 2.35",
            "\"$RUNNER_TEMP/tools/bin/shellcheck\" scripts/*.sh .claude/hooks/clippy-feedback.sh",
            "\"$RUNNER_TEMP/tools/bin/zizmor\" --format=github .github/workflows",
            "run: '\"$RUNNER_TEMP/buenzli\" docs check --root .'",
            "run: '\"$RUNNER_TEMP/buenzli\" fetch-rules --check --root .'",
        ],
    ),
    ("windows-latest", &[LINT, CHECK, TEST]),
    ("macos-latest", &[LINT, CHECK]),
];

/// The steps of a job, each from its `- ` line on.
fn steps<'a>(job: &'a [&'a str]) -> impl Iterator<Item = &'a [&'a str]> {
    job.chunk_by(|_, next| !next.starts_with("- "))
}

/// What is wrong with `ci.yml`: it runs for a tag, which the release tests itself, a system lacks a
/// step or may skip it, or a run of another branch than main fills the caches. All branches share
/// 10 GB, and GitHub then throws out the caches of main, the only ones that every branch can read.
fn ci_faults(ci: &str) -> Vec<String> {
    let mut faults = Vec::new();
    let triggers: Vec<&str> = code(ci)
        .into_iter()
        .skip_while(|line| *line != "on:")
        .skip(1)
        .take_while(|line| line.starts_with(' '))
        .collect();
    let for_branches = triggers
        .windows(2)
        .any(|pair| pair == ["  push:", "    branches: ['**']"]);
    let for_tags = triggers.iter().any(|line| line.trim().starts_with("tags"));
    if !for_branches || for_tags || !triggers.contains(&"  pull_request:") {
        faults.push(format!("runs for: {triggers:?}"));
    }
    let jobs = jobs(ci);
    for (system, needed) in NEEDED {
        let runner = format!("runs-on: {system}");
        for command in needed {
            let is_run = jobs
                .iter()
                .any(|job| job.contains(&runner.as_str()) && job.contains(command));
            if !is_run {
                faults.push(format!("{system} lacks `{command}`"));
            }
        }
    }
    let mut has_cache = false;
    for step in jobs.iter().flat_map(|job| steps(job)) {
        let may_pass = |line: &&&str| {
            let key = line.trim_start_matches("- ");
            key.starts_with("if:") || key.starts_with("continue-on-error:")
        };
        if let Some(line) = step.iter().find(may_pass) {
            faults.push(format!("{} may be skipped or fail: {line}", step[0]));
        }
        let denies = step.contains(&"CARGO_BUILD_WARNINGS: deny");
        if !denies
            && [LINT, CHECK, DOC, TEST]
                .iter()
                .any(|run| step.contains(run))
        {
            faults.push(format!("{} lets warnings pass", step[0]));
        }
        if step.iter().any(|line| line.contains("actions/cache")) {
            faults.push(format!("{}: every branch fills this cache", step[0]));
        }
        if step
            .iter()
            .any(|line| line.contains("Swatinem/rust-cache@"))
        {
            has_cache = true;
            if !step.contains(&"save-if: ${{ github.ref == 'refs/heads/main' }}") {
                faults.push(format!("{} is not filled by main alone", step[0]));
            }
        }
    }
    if !has_cache {
        faults.push("no cache".to_owned());
    }
    faults
}

#[test]
fn ci_runs_every_check_and_only_main_fills_the_caches() -> io::Result<()> {
    let ci = workflow("ci.yml")?;
    assert_eq!(ci_faults(&ci), [""; 0]);
    let commands = NEEDED.iter().flat_map(|(_, needed)| *needed);
    let without = commands.map(|command| (format!("{command}\n"), "run: echo\n"));
    let others = [
        ("    branches: ['**']\n", ""),
        (
            "    branches: ['**']\n",
            "    branches: ['**']\n    tags: ['**']\n",
        ),
        ("  pull_request:\n", ""),
        ("runs-on: windows-latest", "runs-on: ubuntu-latest"),
        ("runs-on: macos-latest", "runs-on: ubuntu-latest"),
        (
            "    name: Linux (test)\n",
            "    name: Linux (test)\n    if: false\n",
        ),
        (
            "      - name: cargo test\n",
            "      - name: cargo test\n        continue-on-error: true\n",
        ),
        ("          CARGO_BUILD_WARNINGS: deny\n", ""),
        (
            "save-if: ${{ github.ref == 'refs/heads/main' }}",
            "save-if: true",
        ),
        ("Swatinem/rust-cache@", "actions/cache@"),
    ];
    let others = others.map(|(from, to)| (from.to_owned(), to));
    for (from, to) in without.chain(others) {
        let faulty = ci.replacen(&from, to, 1);
        assert_ne!(faulty, ci, "{from:?} was not found");
        assert_ne!(
            ci_faults(&faulty),
            [""; 0],
            "not noticed: {from:?} -> {to:?}"
        );
    }
    for (from, to) in [
        (
            "  pull_request:\n",
            "  pull_request:\n  workflow_dispatch:\n",
        ),
        (
            "          save-if:",
            "          key: tests\n          save-if:",
        ),
    ] {
        let other = ci.replacen(from, to, 1);
        assert_ne!(other, ci, "{from:?} was not found");
        assert_eq!(ci_faults(&other), [""; 0], "no fault: {to:?}");
    }
    Ok(())
}

/// A release publishes what it builds, and a cache can hold what another run has put there.
#[test]
fn the_release_reads_no_cache() -> io::Result<()> {
    let caches = |src: &str| {
        code(src)
            .iter()
            .any(|line| line.contains("uses:") && line.contains("cache"))
    };
    assert!(!caches(&workflow("release.yml")?));
    assert!(caches(&workflow("ci.yml")?), "the search finds a cache");
    Ok(())
}
