//! `scripts/prepare-release.sh` writes the notes of a release and says whether it becomes "Latest".
//!
//! `gh` is a script here that answers from a file. Unix only, as for the other release scripts.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Answers `release list` and `release view` from `releases.json` as GitHub's program does, with
/// the filters of the call, and fails for the command `FAILS` names.
const GH: &str = r#"#!/usr/bin/env bash
set -euo pipefail
command=$2
[[ $command != "${FAILS:-}" ]] || { echo "HTTP 502" >&2; exit 1; }
keep='.'
while (($#)); do
    case $1 in
        view) keep="map(select(.tagName == \"$2\"))[0] // error(\"release not found\")" ;;
        --exclude-drafts) keep+=' | map(select(.isDraft | not))' ;;
        --exclude-pre-releases) keep+=' | map(select(.isPrerelease | not))' ;;
        --jq) filter=$2 ;;
    esac
    shift
done
jq -r "$keep | $filter" "$RELEASES"
"#;

const HINT: &str = "This is a test version. The normal version is at https://github.com/aperture/lab/releases/latest";

/// A repository with the releases of `json` on GitHub.
struct Repository {
    dir: tempfile::TempDir,
}

/// What the script did: its exit code, what it printed and the notes.
type Outcome = (Option<i32>, String, String);

impl Repository {
    fn new(json: &str) -> Self {
        let dir = tempfile::tempdir().expect("tempdir");
        let gh = dir.path().join("gh");
        fs::write(&gh, GH).expect("write gh");
        fs::set_permissions(&gh, fs::Permissions::from_mode(0o755)).expect("chmod");
        fs::write(dir.path().join("releases.json"), json).expect("write releases");
        let repository = Self { dir };
        repository.git(&["init", "--quiet"]);
        for (title, tag) in [
            ("feat: portals", "v1.13.0"),
            ("feat: cubes", "v1.14.0-beta.1"),
            ("fix: turrets", "now"),
        ] {
            repository.git(&["commit", "--quiet", "--allow-empty", "-m", title]);
            repository.git(&["tag", tag]);
        }
        repository
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn git(&self, args: &[&str]) {
        let status = Command::new("git")
            .current_dir(self.path())
            .args([
                "-c",
                "user.name=Chell",
                "-c",
                "user.email=chell@example.com",
            ])
            .args(["-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .status()
            .expect("git starts");
        assert!(status.success(), "{args:?}");
    }

    /// Runs the script for `tag`; the call of `gh` that `fails` names fails.
    fn prepare(&self, tag: &str, fails: &str) -> Outcome {
        let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scripts/prepare-release.sh");
        let path = std::env::var("PATH").expect("PATH");
        let out = Command::new("bash")
            .arg(script)
            .args([tag, "notes.md"])
            .current_dir(self.path())
            .env("PATH", format!("{}:{path}", self.path().display()))
            .env("GH_REPO", "aperture/lab")
            .env("RELEASES", self.path().join("releases.json"))
            .env("FAILS", fails)
            .output()
            .expect("bash starts");
        (
            out.status.code(),
            String::from_utf8(out.stdout).expect("utf-8"),
            fs::read_to_string(self.path().join("notes.md")).unwrap_or_default(),
        )
    }
}

fn release(tag: &str, state: &str, body: &str) -> String {
    format!(
        r#"{{"tagName":"{tag}","isDraft":{},"isPrerelease":{},"body":"{body}"}}"#,
        state == "draft",
        tag.contains('-')
    )
}

fn releases(list: &[(&str, &str, &str)]) -> Repository {
    let list: Vec<String> = list.iter().map(|(t, s, b)| release(t, s, b)).collect();
    Repository::new(&format!("[{}]", list.join(",")))
}

#[test]
fn only_the_highest_stable_version_becomes_latest() {
    let repository = releases(&[
        ("v1.15.0", "draft", ""),
        ("v1.14.0-beta.1", "public", ""),
        ("v1.13.0", "public", ""),
        ("v1.9.0", "public", ""),
    ]);
    for (tag, latest) in [
        ("v1.13.1", true),
        ("v1.14.0", true),
        // A second run of the same release.
        ("v1.13.0", true),
        ("v1.12.1", false),
        ("v1.14.0-beta.2", false),
    ] {
        let (code, out, _) = repository.prepare(tag, "");
        assert_eq!(code, Some(0), "{tag}");
        assert_eq!(out, format!("latest={latest}\n"), "{tag}");
    }
}

/// Without the list a fix for an older version would count as the newest one.
#[test]
fn a_list_that_cannot_be_read_ends_the_step() {
    let repository = releases(&[("v1.13.0", "public", "")]);
    let (code, out, _) = repository.prepare("v1.12.1", "list");
    assert_ne!(code, Some(0));
    assert_eq!(out, "");
}

#[test]
fn notes_are_the_commits_since_the_version_before() {
    let repository = releases(&[("v1.13.0", "public", "")]);
    let (_, _, notes) = repository.prepare("v1.14.0", "");
    assert_eq!(notes, "- fix: turrets\n- feat: cubes\n", "stable");
    let (_, _, notes) = repository.prepare("v1.14.0-beta.2", "");
    assert_eq!(notes, format!("{HINT}\n\n- fix: turrets\n"), "beta");
}

/// GitHub's editor ends lines with CR LF.
#[test]
fn notes_written_by_hand_stay_and_those_of_a_beta_lead_to_the_normal_version() {
    for state in ["draft", "public"] {
        let body = r"## New\r\n\r\nCake.";
        let repository = releases(&[("v1.14.0-beta.2", state, body), ("v1.14.0", state, body)]);
        let (_, _, notes) = repository.prepare("v1.14.0", "");
        assert_eq!(notes, "## New\n\nCake.\n", "{state}");
        let (_, _, notes) = repository.prepare("v1.14.0-beta.2", "");
        let expected = format!("{HINT}\n\n## New\n\nCake.\n");
        assert_eq!(notes, expected, "{state}");

        // A second run finds the notes of the first one.
        let body = format!("{HINT}\\r\\n\\r\\nCake.");
        let repository = releases(&[("v1.14.0-beta.2", state, &body)]);
        let (_, _, notes) = repository.prepare("v1.14.0-beta.2", "");
        assert_eq!(notes, format!("{HINT}\n\nCake.\n"), "{state}");
    }
}

/// The commits in their place would replace what somebody wrote.
#[test]
fn notes_that_cannot_be_read_end_the_step() {
    let repository = releases(&[("v1.14.0-beta.2", "draft", "Cake.")]);
    let (code, out, _) = repository.prepare("v1.14.0-beta.2", "view");
    assert_ne!(code, Some(0));
    assert_eq!(out, "");
}
