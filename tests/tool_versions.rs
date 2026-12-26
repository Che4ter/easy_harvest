//! The tools of CI and of the local gate have the same versions.

use std::fs;
use std::io;
use std::path::PathBuf;

/// Tools that `scripts/quality-gate.sh` names in another version than CI. Dependabot raises only
/// `.github/requirements-ci.txt`. The gate runs the cargo-deny that is installed, so for that one it
/// is the version in the hint how to install it.
fn gate_differs(requirements: &str, deny: &str, gate: &str) -> Vec<String> {
    let pinned = requirements
        .lines()
        .filter_map(|line| line.trim_end_matches(" \\").split_once("=="));
    let of_deny = deny
        .lines()
        .find_map(|line| line.trim().strip_prefix("CARGO_DENY_VERSION: "));
    pinned
        .chain([("cargo-deny", of_deny.unwrap_or("missing"))])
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
    assert_eq!(gate_differs(&requirements, &deny, &gate), [""; 0]);
    for (tool, call) in [
        ("shellcheck-py", "shellcheck-py==0"),
        ("zizmor", "zizmor@1"),
        ("cargo-deny", "cargo-deny@0"),
    ] {
        let other = gate.replacen(call, &format!("{call}9"), 1);
        assert_eq!(gate_differs(&requirements, &deny, &other), [tool]);
    }
    Ok(())
}
