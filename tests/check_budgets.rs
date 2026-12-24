//! `scripts/check-budgets.sh`: a budget line rises only with its reason behind it.
//!
//! Unix only, as for the release scripts.
#![cfg(unix)]

use std::path::Path;
use std::process::Command;
use std::{fs, io};

const BUDGET: &str = "structure-budget.txt";

fn git(dir: &Path, args: &[&str]) -> io::Result<()> {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=Chell", "-c", "commit.gpgsign=false"])
        .args(["-c", "user.email=chell@example.com"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .status()?;
    assert!(status.success(), "{args:?}");
    Ok(())
}

/// A repository whose `main` has `budget`, and the branch `cake` on top of it.
fn repository(budget: &str) -> io::Result<tempfile::TempDir> {
    let dir = tempfile::tempdir()?;
    let at = dir.path();
    git(at, &["init", "--quiet", "--initial-branch=main"])?;
    git(at, &["commit", "--quiet", "--allow-empty", "-m", "start"])?;
    fs::write(at.join(BUDGET), budget)?;
    git(at, &["add", "."])?;
    git(at, &["commit", "--quiet", "-m", "budget"])?;
    git(at, &["switch", "--quiet", "-c", "cake"])?;
    git(at, &["commit", "--quiet", "--allow-empty", "-m", "cake"])?;
    Ok(dir)
}

/// The exit code of the script in `dir`, and what it says.
fn check(dir: &Path) -> io::Result<(Option<i32>, String)> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/check-budgets.sh");
    let out = Command::new("bash")
        .arg(script)
        .arg("main")
        .current_dir(dir)
        .output()?;
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    Ok((out.status.code(), said))
}

#[test]
fn a_line_rises_only_with_a_new_reason() {
    let dir = repository("# head\ncake 3 1\nturrets 5 0  # Wheatley\n").unwrap();
    for (now, fails) in [
        ("cake 3 1\nturrets 5 0  # Wheatley\n", ""),
        ("cake 2 1\nturrets 4 0\n", ""),
        (
            "cake 4 1\nturrets 5 0\n",
            "\"cake 4 1\" is above \"cake 3 1\"",
        ),
        ("cake 4 1  #\nturrets 5 0\n", "cake 4 1"),
        ("cake 4 1  # one for GLaDOS\nturrets 5 0\n", ""),
        ("cake 3 2\nturrets 5 0\n", "cake 3 2"),
        ("cake 3 1\nturrets 6 0  # Wheatley\n", "turrets 6 0"),
        ("cake 3 1\nturrets 6 0  # Wheatley again\n", ""),
        ("cake 3 1\nportals 1 0\n", "portals 1 0"),
        ("cake 3 1\nportals 1 0  # new\n", ""),
    ] {
        fs::write(dir.path().join(BUDGET), now).unwrap();
        let (code, said) = check(dir.path()).unwrap();
        assert_eq!(code, Some(i32::from(!fails.is_empty())), "{now}: {said}");
        assert!(said.contains(fails), "{now}: {said}");
    }
}

/// The reason of the first rise does not cover the next one, nor does what was gained go unseen.
#[test]
fn each_rise_on_a_branch_needs_its_own_reason() {
    let dir = repository("cake 3 1\n").unwrap();
    let at = dir.path();
    for (now, code) in [
        ("cake 5 1  # one for GLaDOS\n", 0),
        ("cake 6 1  # one for GLaDOS\n", 1),
        ("cake 6 1  # one for GLaDOS, one for Chell\n", 0),
        ("cake 2 1\n", 0),
        ("cake 3 1\n", 1),
    ] {
        fs::write(at.join(BUDGET), now).unwrap();
        let (found, said) = check(at).unwrap();
        assert_eq!(found, Some(code), "{now}: {said}");
        if code == 0 {
            git(at, &["commit", "--quiet", "-am", "budget"]).unwrap();
        }
    }
}

/// Then `main` has nothing to compare with, but the commit that added the file has.
#[test]
fn a_file_that_is_new_on_the_branch_is_compared_too() {
    let dir = repository("cake 3 1\n").unwrap();
    let at = dir.path();
    git(at, &["branch", "--quiet", "--force", "main", "main~1"]).unwrap();
    assert_eq!(check(at).unwrap().0, Some(0));
    fs::write(at.join(BUDGET), "cake 4 1\n").unwrap();
    git(at, &["commit", "--quiet", "-am", "more"]).unwrap();
    assert_eq!(check(at).unwrap().0, Some(1));
    fs::write(at.join(BUDGET), "cake 4 1  # one for GLaDOS\n").unwrap();
    git(at, &["commit", "--quiet", "-am", "why"]).unwrap();
    assert_eq!(check(at).unwrap().0, Some(0));
}

/// On `main` nothing is ahead of `main`, so the commit before counts.
#[test]
fn on_main_the_commit_before_counts() {
    let dir = repository("cake 3 1\n").unwrap();
    let at = dir.path();
    git(at, &["switch", "--quiet", "main"]).unwrap();
    assert_eq!(check(at).unwrap().0, Some(0), "the file is new");
    fs::write(at.join(BUDGET), "cake 4 1\n").unwrap();
    git(at, &["commit", "--quiet", "-am", "more"]).unwrap();
    assert_eq!(check(at).unwrap().0, Some(1));
}

#[test]
fn without_main_it_does_not_pass() {
    let dir = repository("cake 3 1\n").unwrap();
    git(dir.path(), &["branch", "--quiet", "-D", "main"]).unwrap();
    assert_eq!(check(dir.path()).unwrap().0, Some(2));
}
