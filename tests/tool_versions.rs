//! The tools of CI and of the local gate have the same versions.

use std::fs;
use std::io;
use std::path::PathBuf;

/// Tools that `scripts/quality-gate.sh` names in another version than CI. Dependabot raises only
/// `.github/requirements-ci.txt`. The gate runs the cargo-deny and the cargo-hack that are installed,
/// so for those it is the version in the hint how to install them.
fn gate_differs(requirements: &str, workflows: &str, gate: &str) -> Vec<String> {
    let pinned = requirements
        .lines()
        .filter_map(|line| line.trim_end_matches(" \\").split_once("=="));
    let version = |name: &str| {
        let mut lines = workflows.lines();
        let found = lines.find_map(|line| line.trim().strip_prefix(name));
        found.unwrap_or("missing")
    };
    pinned
        .chain([
            ("cargo-deny", version("CARGO_DENY_VERSION: ")),
            ("cargo-hack", version("CARGO_HACK_VERSION: ")),
        ])
        .filter(|(tool, version)| {
            let calls = [
                format!("{tool}@{version} "),
                format!("{tool}@{version})"),
                format!("{tool}=={version} "),
            ];
            !calls.iter().any(|call| gate.contains(call))
        })
        .map(|(tool, _)| tool.to_owned())
        .collect()
}

#[test]
fn the_local_gate_uses_the_tool_versions_of_ci() -> io::Result<()> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let requirements = fs::read_to_string(root.join(".github/requirements-ci.txt"))?;
    let gate = fs::read_to_string(root.join("scripts/quality-gate.sh"))?;
    let deny = fs::read_to_string(root.join(".github/workflows/deny.yml"))?;
    let workflows = deny + &fs::read_to_string(root.join(".github/workflows/ci.yml"))?;
    assert_eq!(gate_differs(&requirements, &workflows, &gate), [""; 0]);
    for (tool, call) in [
        ("shellcheck-py", "shellcheck-py==0"),
        ("zizmor", "zizmor@1"),
        ("cargo-deny", "cargo-deny@0"),
        ("cargo-hack", "cargo-hack@0"),
    ] {
        let other = gate.replacen(call, &format!("{call}9"), 1);
        assert_eq!(gate_differs(&requirements, &workflows, &other), [tool]);
    }
    Ok(())
}
