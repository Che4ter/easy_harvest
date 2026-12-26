//! Checks over `.github/workflows/*.yml` without a YAML parser: a line scan of `run:` values
//! (block scalars included), of `dtolnay/rust-toolchain` steps and of the top-level
//! `permissions:` block.
//!
//! Known limits of the `run:` scan. None of these shapes occurs in a workflow today, and a
//! command in one of them is not seen at all, so a missing `--locked` there would pass:
//! - a quoted single-line value (`run: "cargo build"`): the quotes hide the leading `cargo`;
//! - a toolchain selector (`cargo +1.100.1 build`): the second word is not the subcommand;
//! - an environment prefix (`RUSTFLAGS=… cargo build`): the first word is not `cargo`.
//!
//! The `cargo bundle` check is per command: in the job's ordered command list, the command
//! directly before each `cargo bundle` must be a locked `cargo build`, and a locked build earlier
//! in the job but not directly before does not satisfy it. The list joins the commands of all
//! the job's steps and ignores their `if:` conditions, so a build in the previous step counts
//! even when that step runs on another OS than the bundle.

use std::fs;
use std::io;
use std::path::PathBuf;

/// Cargo subcommands that must run with `--locked` (EHDEP-09).
const LOCKED_SUBCOMMANDS: [&str; 6] = ["build", "check", "test", "clippy", "bundle", "install"];

/// Cargo subcommands that must run with `--workspace`, so that every workspace member is
/// linted and tested (ADR-0006).
const WORKSPACE_SUBCOMMANDS: [&str; 3] = ["check", "test", "clippy"];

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

/// Commands (split at `&&`, `||`, `;` and `|`) that start one of `subcommands` and lack `flag`
/// without being exempt.
fn cargo_commands_without(src: &str, subcommands: &[&str], flag: &str) -> Vec<String> {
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
                && words.next().is_some_and(|sub| subcommands.contains(&sub))
                && !cmd.split_whitespace().any(|w| w == flag)
                && !LOCKED_EXEMPT.iter().any(|exempt| cmd.starts_with(exempt))
        })
        .collect()
}

/// Commands that start a locked-required cargo subcommand and lack `--locked`.
fn unlocked_cargo_commands(src: &str) -> Vec<String> {
    cargo_commands_without(src, &LOCKED_SUBCOMMANDS, "--locked")
}

/// `cargo test` and `cargo clippy` commands that lack `--workspace`.
fn unscoped_cargo_commands(src: &str) -> Vec<String> {
    cargo_commands_without(src, &WORKSPACE_SUBCOMMANDS, "--workspace")
}

/// Commands (split as in [`unlocked_cargo_commands`]) of one job or file, in order.
fn commands_in_order(src: &str) -> Vec<String> {
    run_commands(src)
        .iter()
        .flat_map(|line| {
            line.split(['&', '|', ';'])
                .map(str::trim)
                .filter(|cmd| !cmd.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The text of each job (`name`, lines below its two-space `name:` key under `jobs:`).
fn jobs(src: &str) -> Vec<(String, String)> {
    let mut found: Vec<(String, String)> = Vec::new();
    let mut in_jobs = false;
    for line in src.lines() {
        if indent(line) == 0 && !line.trim().is_empty() && !line.trim_start().starts_with('#') {
            in_jobs = line.trim_end() == "jobs:";
            continue;
        }
        if !in_jobs {
            continue;
        }
        let trimmed = line.trim();
        if indent(line) == 2 && trimmed.ends_with(':') && !trimmed.starts_with('#') {
            found.push((trimmed.trim_end_matches(':').to_owned(), String::new()));
        } else if let Some((_, body)) = found.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    found
}

/// Jobs with a `cargo bundle` (exempt from `--locked`) that does not directly follow a
/// `cargo build … --locked` in the job's command list: the exemption relies on that build.
fn bundles_without_locked_build(src: &str) -> Vec<String> {
    jobs(src)
        .into_iter()
        .filter(|(_, body)| {
            let commands = commands_in_order(body);
            commands
                .iter()
                .enumerate()
                .filter(|(_, c)| c.starts_with("cargo bundle"))
                .any(|(bundle, _)| {
                    bundle == 0 || {
                        let words: Vec<&str> = commands[bundle - 1].split_whitespace().collect();
                        !(words.starts_with(&["cargo", "build"]) && words.contains(&"--locked"))
                    }
                })
        })
        .map(|(name, _)| name)
        .collect()
}

/// Whether the workflow has a top-level `permissions:` block that contains `contents: read`.
/// A `permissions:` key deeper down (per job) does not count.
fn grants_top_level_read(src: &str) -> bool {
    let mut in_block = false;
    for line in src.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if indent(line) == 0 {
            in_block = trimmed.split('#').next().unwrap_or_default().trim() == "permissions:";
        } else if in_block
            && trimmed.split('#').next().unwrap_or_default().trim() == "contents: read"
        {
            return true;
        }
    }
    false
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
fn every_cargo_test_and_clippy_covers_the_workspace() -> io::Result<()> {
    for (name, src) in workflows()? {
        let unscoped = unscoped_cargo_commands(&src);
        assert!(
            unscoped.is_empty(),
            "{name}: cargo test/clippy commands without --workspace: {unscoped:?}"
        );
    }
    Ok(())
}

#[test]
fn bundle_is_preceded_by_a_locked_build() -> io::Result<()> {
    for (name, src) in workflows()? {
        let bad = bundles_without_locked_build(&src);
        assert!(
            bad.is_empty(),
            "{name}: jobs run `cargo bundle` without a directly preceding `cargo build --locked`: {bad:?}"
        );
    }
    Ok(())
}

#[test]
fn every_workflow_grants_read_only_contents_at_the_top() -> io::Result<()> {
    for (name, src) in workflows()? {
        assert!(
            grants_top_level_read(&src),
            "{name}: no top-level `permissions:` block with `contents: read`"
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
fn workspace_flag_is_required_on_test_and_clippy_only() {
    let src = "    run: |\n      cargo clippy --locked\n      cargo test --workspace --locked\n      cargo build --locked\n";
    assert_eq!(unscoped_cargo_commands(src), ["cargo clippy --locked"]);
}

#[test]
fn toolchain_scan_reads_each_step() {
    let src = "  - uses: dtolnay/rust-toolchain@abc # stable\n    with:\n      toolchain: 1.2.3 # pin\n  - uses: dtolnay/rust-toolchain@abc\n";
    assert_eq!(toolchains(src), [Some("1.2.3".to_owned()), None]);
}

#[test]
fn bundle_needs_an_earlier_locked_build_in_its_job() {
    let ok = "jobs:\n  mac:\n    steps:\n      - run: |\n          cargo build --release --locked\n          cargo bundle --release\n";
    assert!(bundles_without_locked_build(ok).is_empty());
    let deleted = "jobs:\n  mac:\n    steps:\n      - run: cargo bundle --release\n";
    assert_eq!(bundles_without_locked_build(deleted), ["mac"]);
    let unlocked = "jobs:\n  mac:\n    steps:\n      - run: |\n          cargo build --release\n          cargo bundle\n";
    assert_eq!(bundles_without_locked_build(unlocked), ["mac"]);
    let other_job = "jobs:\n  a:\n    steps:\n      - run: cargo build --locked\n  b:\n    steps:\n      - run: cargo bundle\n";
    assert_eq!(bundles_without_locked_build(other_job), ["b"]);
    let after = "jobs:\n  mac:\n    steps:\n      - run: |\n          cargo bundle\n          cargo build --locked\n";
    assert_eq!(bundles_without_locked_build(after), ["mac"]);
    let between = "jobs:\n  mac:\n    steps:\n      - run: |\n          cargo build --release --locked\n          echo hi\n          cargo bundle --release\n";
    assert_eq!(bundles_without_locked_build(between), ["mac"]);
}

#[test]
fn release_without_its_macos_build_is_flagged() -> io::Result<()> {
    let (_, release) = workflows()?
        .into_iter()
        .find(|(name, _)| name == "release.yml")
        .expect("release.yml exists");
    assert!(bundles_without_locked_build(&release).is_empty());
    let mutated = release.replacen(
        "          cargo build --release --locked\n          cargo bundle",
        "          cargo bundle",
        1,
    );
    assert_ne!(mutated, release, "the macOS build step was not found");
    assert!(
        !bundles_without_locked_build(&mutated).is_empty(),
        "another job's locked build must not satisfy the bundle check"
    );
    Ok(())
}

#[test]
fn top_level_permissions_must_grant_contents_read() {
    assert!(grants_top_level_read(
        "on: push\n\npermissions:\n  contents: read\n\njobs:\n  a:\n    steps: []\n"
    ));
    assert!(grants_top_level_read(
        "permissions: # why\n  # note\n  contents: read # only\n"
    ));
    // Only per-job permissions: not top level.
    assert!(!grants_top_level_read(
        "jobs:\n  a:\n    permissions:\n      contents: read\n"
    ));
    // No block at all.
    assert!(!grants_top_level_read(
        "on: push\njobs:\n  a:\n    steps: []\n"
    ));
    // Top-level block without contents read.
    assert!(!grants_top_level_read(
        "permissions:\n  contents: write\njobs:\n  a:\n    steps: []\n"
    ));
    assert!(!grants_top_level_read(
        "permissions: {}\njobs:\n  a:\n    steps: []\n"
    ));
    // `contents: read` of a later top-level key's block must not leak in.
    assert!(!grants_top_level_read(
        "permissions:\n  id-token: write\nenv:\n  contents: read\n"
    ));
}

/// Jobs that hold `contents: write` and also run cargo: a dependency's build script would run
/// with the token that can publish.
fn jobs_that_compile_with_write_access(src: &str) -> Vec<String> {
    jobs(src)
        .into_iter()
        .filter(|(_, body)| {
            body.lines().any(|line| {
                line.split('#')
                    .next()
                    .is_some_and(|code| code.trim() == "contents: write")
            }) && commands_in_order(body)
                .iter()
                .any(|cmd| cmd.starts_with("cargo "))
        })
        .map(|(name, _)| name)
        .collect()
}

#[test]
fn no_job_compiles_with_write_access() -> io::Result<()> {
    for (name, src) in workflows()? {
        assert_eq!(
            jobs_that_compile_with_write_access(&src),
            Vec::<String>::new(),
            "{name}"
        );
    }
    let bad = "jobs:\n  a:\n    permissions:\n      contents: write # upload\n    steps:\n      - run: cargo build --locked\n  b:\n    permissions:\n      contents: write\n    steps:\n      - run: gh release list\n";
    assert_eq!(jobs_that_compile_with_write_access(bad), ["a"]);
    Ok(())
}

fn workflow(wanted: &str) -> io::Result<String> {
    let (_, src) = workflows()?
        .into_iter()
        .find(|(name, _)| name == wanted)
        .unwrap_or_else(|| panic!("{wanted} exists"));
    Ok(src)
}

/// The files the two scripts of the job `documents` write.
fn documents() -> io::Result<Vec<String>> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let licenses = fs::read_to_string(root.join("scripts/third-party-licenses.sh"))?;
    let sbom = fs::read_to_string(root.join("scripts/sbom.sh"))?;
    let mut written: Vec<String> = licenses
        .lines()
        .filter_map(|line| line.split_once("\"$out/")?.1.strip_suffix('"'))
        .map(str::to_owned)
        .collect();
    assert_eq!(written.len(), 2, "{written:?}");
    written.extend(sbom.lines().filter_map(|line| {
        let mut words = line.split_whitespace();
        (words.next() == Some("sbom") && words.next()?.contains('-'))
            .then(|| words.next().map(|name| format!("{name}.cdx.json")))?
    }));
    assert_eq!(written.len(), 5, "{written:?}");
    Ok(written)
}

/// The steps of a job, each without its comments and with the text of `- ` lines trimmed.
fn steps(body: &str) -> Vec<Vec<&str>> {
    let mut found: Vec<Vec<&str>> = Vec::new();
    for line in body.lines() {
        let code = line.trim();
        if code.is_empty() || code.starts_with('#') {
            continue;
        }
        if indent(line) == 6
            && let Some(first) = code.strip_prefix("- ")
        {
            found.push(vec![first]);
        } else if let Some(step) = found.last_mut() {
            step.push(code);
        }
    }
    found
}

/// Whether the job `deny` of the release is the workflow `deny.yml`.
fn looks_for_vulnerabilities(release: &str) -> bool {
    jobs(release).iter().any(|(name, body)| {
        name == "deny"
            && body
                .lines()
                .any(|line| line.trim() == "uses: $/.github/workflows/deny.yml")
    })
}

/// Whether the step `upload` fills a draft and only the last step makes it public.
fn is_public_at_the_end(steps: &[Vec<&str>], upload: usize) -> bool {
    // GitHub refuses a draft that is to be "Latest", so only the last step says that.
    let is_draft = steps[upload].contains(&"draft: true")
        && !steps[upload]
            .iter()
            .any(|line| line.starts_with("make_latest:"));
    is_draft
        && steps.last().is_some_and(|step| {
            step.contains(&"run: gh release edit \"$TAG\" --draft=false --latest=\"$LATEST\"")
                && !step.iter().any(|line| line.starts_with("if:"))
        })
}

/// What is wrong with the way `release.yml` hands the files to the release: the programs come from
/// the build jobs only, by name and checksum, the documents from a folder of their own, and a
/// missing file or a failed job stops the release. Nobody sees the release before all of it is there.
fn publish_faults(release: &str, documents: &[String]) -> Vec<String> {
    let mut faults = Vec::new();
    let assets: Vec<&str> = release
        .lines()
        .filter_map(|line| line.trim().strip_prefix("asset: "))
        .collect();
    if assets.len() != 3 {
        faults.push(format!("not three programs: {assets:?}"));
    }
    let body = jobs(release)
        .into_iter()
        .find(|(name, _)| name == "publish")
        .map_or_default(|(_, body)| body);
    if !body
        .lines()
        .any(|line| line.trim() == "needs: [build, documents, deny]")
    {
        faults.push("publish does not wait for build, documents and deny".to_owned());
    }
    if !looks_for_vulnerabilities(release) {
        faults.push("known vulnerabilities do not stop the release".to_owned());
    }
    let steps = steps(&body);

    let mut downloads: Vec<Vec<&str>> = steps
        .iter()
        .filter(|step| step[0].starts_with("uses: actions/download-artifact@"))
        .map(|step| step[1..].to_vec())
        .collect();
    let mut expected: Vec<Vec<String>> = assets
        .iter()
        .map(|asset| (*asset, "dist"))
        .chain([("documents", "documents")])
        .map(|(name, path)| {
            vec![
                "with:".to_owned(),
                format!("name: {name}"),
                format!("path: {path}"),
            ]
        })
        .collect();
    downloads.sort();
    expected.sort();
    if downloads != expected {
        faults.push(format!("downloads: {downloads:?}"));
    }

    let check = steps
        .iter()
        .position(|step| step.contains(&"sha256sum --check --strict - <<EOF"));
    let publish = steps
        .iter()
        .position(|step| step.iter().any(|line| line.contains("action-gh-release@")));
    let (Some(check), Some(publish)) = (check, publish) else {
        faults.push("no checksum step or no publish step".to_owned());
        return faults;
    };
    if body.contains("continue-on-error") {
        faults.push("a failed step does not stop the release".to_owned());
    }
    if check > publish {
        faults.push("the checksums are checked after the release".to_owned());
    }
    for asset in &assets {
        if !steps[check].iter().any(|line| {
            line.split_once("  ")
                .is_some_and(|(hash, file)| hash.starts_with("${") && file == *asset)
        }) {
            faults.push(format!("{asset} has no checksum"));
        }
    }

    let mut published: Vec<&str> = steps[publish]
        .iter()
        .skip_while(|line| **line != "files: |")
        .skip(1)
        .take_while(|line| line.contains('/'))
        .copied()
        .collect();
    let mut named: Vec<String> = assets
        .iter()
        .map(|asset| format!("dist/{asset}"))
        .chain(documents.iter().map(|file| format!("documents/{file}")))
        .collect();
    published.sort_unstable();
    named.sort();
    if published != named {
        faults.push(format!("published: {published:?}, made: {named:?}"));
    }
    if !steps[publish].contains(&"fail_on_unmatched_files: true") {
        faults.push("a missing file does not fail the release".to_owned());
    }
    if !is_public_at_the_end(&steps, publish) {
        faults.push("the release is public before its files are there".to_owned());
    }
    faults
}

#[test]
fn the_release_publishes_exactly_what_its_jobs_made() -> io::Result<()> {
    let release = workflow("release.yml")?;
    let documents = documents()?;
    assert_eq!(publish_faults(&release, &documents), Vec::<String>::new());
    for (from, to) in [
        (
            "needs: [build, documents, deny]",
            "needs: [build, documents]",
        ),
        ("needs: [build, documents, deny]", "needs: [build, deny]"),
        ("uses: $/.github/workflows/deny.yml", "runs-on: x"),
        ("          draft: true\n", ""),
        (
            "          draft: true\n",
            "          draft: true\n          make_latest: true\n",
        ),
        (" --latest=\"$LATEST\"", ""),
        (
            "fail_on_unmatched_files: true",
            "fail_on_unmatched_files: false",
        ),
        ("            dist/easy_harvest-macos-aarch64.zip\n", ""),
        ("            documents/THIRD-PARTY-LICENSES.txt\n", ""),
        (
            "            documents/THIRD-PARTY-LICENSES.txt\n",
            "            documents/*\n",
        ),
        (
            "            dist/easy_harvest-linux-x86_64\n",
            "            documents/easy_harvest-linux-x86_64\n",
        ),
        ("          path: documents\n\n", "          path: dist\n\n"),
        (
            "          name: easy_harvest-linux-x86_64\n          path: dist\n",
            "          path: dist\n          merge-multiple: true\n",
        ),
        ("          ${LINUX:?}  easy_harvest-linux-x86_64\n", ""),
        (
            "      - name: The programs are the ones the build jobs made\n",
            "      - name: The programs are the ones the build jobs made\n        continue-on-error: true\n",
        ),
    ] {
        let faulty = release.replacen(from, to, 1);
        assert_ne!(faulty, release, "{from:?} was not found");
        assert_ne!(
            publish_faults(&faulty, &documents),
            Vec::<String>::new(),
            "not noticed: {from:?} -> {to:?}"
        );
    }
    Ok(())
}

/// Whether the macOS bundle is signed and checked before it is packed, and the packed one checked.
fn bundle_is_signed(release: &str) -> bool {
    let commands: Vec<String> = commands_in_order(release)
        .into_iter()
        .skip_while(|cmd| !cmd.starts_with("cargo bundle"))
        .collect();
    let mut rest = commands.iter();
    [
        "codesign --force --deep --sign - ",
        "codesign --verify --deep --strict ",
        "zip -r ",
        "unzip -q ",
        "codesign --verify --deep --strict ",
    ]
    .iter()
    .all(|start| rest.any(|cmd| cmd.starts_with(start)))
}

#[test]
fn the_macos_bundle_is_signed_before_it_is_packed() -> io::Result<()> {
    let release = workflow("release.yml")?;
    assert!(bundle_is_signed(&release));
    let sign = "          codesign --force --deep --sign - \"Easy Harvest.app\"\n";
    let verify = "          codesign --verify --deep --strict --verbose=2 \"Easy Harvest.app\"\n";
    let zip = "          zip -r \"$GITHUB_WORKSPACE/$ASSET\" \"Easy Harvest.app\"\n";
    for (from, to) in [
        (sign.to_owned(), String::new()),
        (verify.to_owned(), String::new()),
        (
            format!("{sign}{verify}{zip}"),
            format!("{zip}{sign}{verify}"),
        ),
    ] {
        let faulty = release.replacen(&from, &to, 1);
        assert_ne!(faulty, release, "{from:?} was not found");
        assert!(!bundle_is_signed(&faulty), "not noticed: {from:?}");
    }
    Ok(())
}

/// The version of each tool a workflow installs with `cargo install`.
fn installed_tools(src: &str) -> std::collections::BTreeMap<String, String> {
    commands_in_order(src)
        .iter()
        .filter_map(|cmd| {
            let words: Vec<&str> = cmd.split_whitespace().collect();
            let tool = words.strip_prefix(&["cargo", "install"])?.first()?;
            let version = words.iter().skip_while(|w| **w != "--version").nth(1)?;
            Some(((*tool).to_owned(), (*version).to_owned()))
        })
        .collect()
}

/// Tools in both workflows whose versions differ, and a document tool that is not in both: what a
/// pull request tried is then not what the release runs.
fn tools_that_differ(ci: &str, release: &str) -> Vec<String> {
    let (ci, release) = (installed_tools(ci), installed_tools(release));
    let mut differ: Vec<String> = ["cargo-about", "cargo-cyclonedx"]
        .into_iter()
        .filter(|tool| !ci.contains_key(*tool) || !release.contains_key(*tool))
        .map(str::to_owned)
        .collect();
    differ.extend(
        release
            .iter()
            .filter(|(tool, version)| ci.get(*tool).is_some_and(|other| other != *version))
            .map(|(tool, _)| tool.clone()),
    );
    differ
}

#[test]
fn ci_and_release_use_the_same_tool_versions() -> io::Result<()> {
    let (ci, release) = (workflow("ci.yml")?, workflow("release.yml")?);
    assert_eq!(tools_that_differ(&ci, &release), Vec::<String>::new());
    let faulty = release.replacen("cargo-about --version ", "cargo-about --version 9", 1);
    assert_eq!(tools_that_differ(&ci, &faulty), ["cargo-about"]);
    let faulty = release.replacen("cargo install cargo-cyclonedx", "echo", 1);
    assert_eq!(tools_that_differ(&ci, &faulty), ["cargo-cyclonedx"]);
    Ok(())
}

/// Whether `cargo deny` runs on a schedule, on the default branch, for both lockfiles, and as a
/// job of the release, with a program whose checksum was checked.
fn deny_runs_weekly(deny: &str) -> bool {
    let code: Vec<&str> = deny
        .lines()
        .filter(|line| !line.trim().starts_with('#'))
        .map(str::trim_end)
        .collect();
    let schedule = code
        .iter()
        .position(|line| *line == "  schedule:")
        .and_then(|at| code.get(at + 1))
        .is_some_and(|next| {
            next.trim()
                .strip_prefix("- cron: '")
                .and_then(|cron| cron.strip_suffix('\''))
                .is_some_and(|cron| {
                    let fields: Vec<&str> = cron.split(' ').collect();
                    fields.len() == 5 && fields[2..4] == ["*", "*"]
                })
        });
    let runs = code
        .iter()
        .filter(|line| {
            line.trim()
                .strip_prefix("run: '\"$RUNNER_TEMP/cargo-deny\" ")
                .is_some_and(|arguments| arguments.ends_with(" check'"))
        })
        .count();
    schedule
        && code.contains(&"  workflow_call:")
        && runs == 2
        && code
            .iter()
            .any(|line| line.contains("--manifest-path scripts/clippy-probe/Cargo.toml"))
        && code.iter().any(|line| {
            line.contains("${CARGO_DENY_SHA256}") && line.ends_with("| sha256sum --check -")
        })
}

#[test]
fn known_vulnerabilities_are_looked_up_every_week() -> io::Result<()> {
    let deny = workflow("deny.yml")?;
    assert!(deny_runs_weekly(&deny));
    for (from, to) in [
        ("  schedule:\n    - cron: '23 5 * * 1'\n", ""),
        ("    - cron: '23 5 * * 1'", "    # - cron: '23 5 * * 1'"),
        ("23 5 * * 1", "23 5 1 1 *"),
        ("  workflow_call:\n", ""),
        ("--manifest-path scripts/clippy-probe/Cargo.toml", ""),
        ("--all-features check", "--version"),
        ("| sha256sum --check -", ""),
    ] {
        let faulty = deny.replacen(from, to, 1);
        assert_ne!(faulty, deny, "{from:?} was not found");
        assert!(!deny_runs_weekly(&faulty), "not noticed: {from:?}");
    }
    Ok(())
}

/// The images of the jobs that run in a container; each is named by its digest.
fn images(src: &str) -> Vec<&str> {
    let lines = src.lines().map(str::trim);
    lines
        .filter_map(|line| line.strip_prefix("container: "))
        .filter(|image| !image.starts_with("${{"))
        .collect()
}

/// What a pull request has built for Linux is what the release builds.
#[test]
fn ci_builds_the_linux_program_in_the_image_of_the_release() -> io::Result<()> {
    let (ci, release) = (workflow("ci.yml")?, workflow("release.yml")?);
    let [image] = images(&release)[..] else {
        panic!("one image: {:?}", images(&release));
    };
    assert!(image.contains("@sha256:"), "{image}");
    assert_eq!(images(&ci), [image]);
    let build = jobs(&release).into_iter().find(|(name, _)| name == "build");
    let (_, build) = build.expect("release.yml has a job `build`");
    assert!(build.contains("container: ${{ matrix.container }}"));
    for src in [&build, &ci] {
        for step in ["install-linux-build-tools.sh", "check-glibc.sh"] {
            assert!(src.contains(&format!("bash scripts/{step}")), "{step}");
        }
    }
    Ok(())
}
