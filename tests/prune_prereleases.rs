//! `scripts/prune-prereleases.sh` decides which superseded pre-releases the release
//! workflow deletes once a stable release is published.
//!
//! Unix only: on a Windows runner `bash` on the PATH can be the WSL launcher rather than
//! Git Bash. The release workflow runs the prune job on Linux.
#![cfg(unix)]

use std::io::Write;
use std::process::{Command, Stdio};

/// Run the script with `tags` on stdin; returns (exit code, stdout).
fn prune(arg: &str, tags: &[&str]) -> (Option<i32>, String) {
    let mut child = Command::new("bash")
        .args(["scripts/prune-prereleases.sh", arg])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("bash starts");
    let mut input = tags.join("\n");
    input.push('\n');
    // The script exits on a bad argument without reading stdin, so the pipe may be closed.
    if let Err(e) = child
        .stdin
        .take()
        .expect("stdin piped")
        .write_all(input.as_bytes())
    {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe);
    }
    let out = child.wait_with_output().expect("script finishes");
    (
        out.status.code(),
        String::from_utf8(out.stdout).expect("utf-8 stdout"),
    )
}

#[test]
fn prune_lists_betas_up_to_the_stable_version_only() {
    let (code, out) = prune(
        "v1.13.0",
        &[
            "v1.12.0-beta.1",
            "v1.13.0-beta.1",
            "v1.13.0-beta.2",
            "v1.14.0-beta.1",
        ],
    );
    assert_eq!(code, Some(0));
    assert_eq!(out, "v1.12.0-beta.1\nv1.13.0-beta.1\nv1.13.0-beta.2\n");
}

#[test]
fn prune_compares_numerically_per_component() {
    let (code, out) = prune(
        "v1.13.0",
        &["v1.100.0-beta.1", "v1.9.0-beta.1", "v2.0.0-beta.1"],
    );
    assert_eq!(code, Some(0));
    assert_eq!(out, "v1.9.0-beta.1\n");
}

#[test]
fn prune_never_lists_stable_or_malformed_tags() {
    let (code, out) = prune(
        "v1.13.0",
        &[
            "v1.13.0",
            "v1.13.0-bta.1",
            "v1.13.0-beta.0",
            "v1.13.0-rc1",
            "latest",
        ],
    );
    assert_eq!(code, Some(0));
    assert_eq!(out, "");
}

#[test]
fn prune_rejects_a_non_stable_argument() {
    for arg in ["v1.13.0-beta.1", "foo"] {
        let (code, out) = prune(arg, &["v1.12.0-beta.1"]);
        assert_eq!(code, Some(2), "arg {arg}");
        assert_eq!(out, "", "arg {arg}");
    }
}
