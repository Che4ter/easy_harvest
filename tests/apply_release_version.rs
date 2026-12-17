//! `scripts/apply-release-version.sh` makes the pushed tag the single source of the
//! release version in a release checkout.
//!
//! Unix only: on a Windows runner `bash` on the PATH can be the WSL launcher rather than
//! Git Bash. The release workflow runs the script under Git Bash on Windows and then
//! checks the built version against the tag, so a Windows failure stops that release.
#![cfg(unix)]

use std::fs;
use std::path::Path;
use std::process::Command;

const CARGO_TOML: &str = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nversion = \"1.12.0\"\nedition = \"2024\"\n\n[workspace.dependencies]\nserde = { version = \"1\" }\n";
const CARGO_LOCK: &str = "[[package]]\nname = \"easy_harvest\"\nversion = \"1.12.0\"\n\n[[package]]\nname = \"easy_harvest_core\"\nversion = \"1.12.0\"\n\n[[package]]\nname = \"rayon\"\nversion = \"1.12.0\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\n";

/// Run the script on a fresh fixture root; returns (exit code, Cargo.toml, Cargo.lock).
fn apply(tag: &str) -> (Option<i32>, String, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("Cargo.toml"), CARGO_TOML).expect("write toml");
    fs::write(dir.path().join("Cargo.lock"), CARGO_LOCK).expect("write lock");
    let code = Command::new("bash")
        .args(["scripts/apply-release-version.sh", tag])
        .arg(dir.path())
        .output()
        .expect("bash starts")
        .status
        .code();
    let read = |name: &str| fs::read_to_string(Path::new(dir.path()).join(name)).expect("read");
    (code, read("Cargo.toml"), read("Cargo.lock"))
}

#[test]
fn a_stable_tag_sets_the_workspace_and_member_versions_only() {
    let (code, toml, lock) = apply("v1.13.0");
    assert_eq!(code, Some(0));
    assert_eq!(toml, CARGO_TOML.replace("\"1.12.0\"", "\"1.13.0\""));
    assert_eq!(
        lock,
        CARGO_LOCK
            .replace(
                "easy_harvest\"\nversion = \"1.12.0\"",
                "easy_harvest\"\nversion = \"1.13.0\""
            )
            .replace(
                "easy_harvest_core\"\nversion = \"1.12.0\"",
                "easy_harvest_core\"\nversion = \"1.13.0\""
            )
    );
}

#[test]
fn a_beta_tag_sets_the_beta_version() {
    let (code, toml, lock) = apply("v1.13.0-beta.2");
    assert_eq!(code, Some(0));
    assert!(toml.contains("[workspace.package]\nversion = \"1.13.0-beta.2\"\n"));
    assert!(lock.contains("name = \"easy_harvest_core\"\nversion = \"1.13.0-beta.2\"\n"));
    assert!(lock.contains("name = \"rayon\"\nversion = \"1.12.0\"\n"));
}

#[test]
fn any_other_tag_is_rejected_and_changes_nothing() {
    for tag in [
        "v1.13",
        "v1.13.0.1",
        "1.13.0",
        "v1.13.0-beta.0",
        "v1.13.0-rc1",
        "v1.13.0-bta.1",
        "v1.06.0",
        "v1.13.0-beta.1-x",
        "v1.13.0\n",
        "",
    ] {
        let (code, toml, lock) = apply(tag);
        assert_eq!(code, Some(2), "tag {tag:?}");
        assert_eq!(
            (toml.as_str(), lock.as_str()),
            (CARGO_TOML, CARGO_LOCK),
            "tag {tag:?}"
        );
    }
}
