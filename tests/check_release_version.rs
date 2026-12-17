//! `scripts/check-release-version.sh` stops the release workflow when the pushed tag
//! differs from the version the binary reports.

use std::process::Command;

/// Run the script; returns the exit code.
fn check(args: &[&str]) -> Option<i32> {
    Command::new("bash")
        .arg("scripts/check-release-version.sh")
        .args(args)
        .status()
        .expect("bash starts")
        .code()
}

#[test]
fn matching_stable_and_beta_versions_pass() {
    assert_eq!(check(&["v1.13.0", "1.13.0"]), Some(0));
    assert_eq!(check(&["v1.13.0-beta.2", "1.13.0-beta.2"]), Some(0));
}

#[test]
fn a_tag_that_differs_from_the_version_fails() {
    for (tag, version) in [
        ("v1.13.0-beta.1", "1.12.0"),
        ("v1.13.0", "1.13.0-beta.2"),
        ("v1.13.0-beta.1", "1.13.0"),
        ("v1.13.0-beta.1", "1.13.0-beta.2"),
        ("1.13.0", "1.13.0"),
        ("vv1.13.0", "1.13.0"),
    ] {
        assert_eq!(check(&[tag, version]), Some(1), "{tag} vs {version}");
    }
}

#[test]
fn missing_or_empty_arguments_are_a_usage_error() {
    assert_eq!(check(&[]), Some(2));
    assert_eq!(check(&["v1.13.0"]), Some(2));
    assert_eq!(check(&["v1.13.0", ""]), Some(2));
}
