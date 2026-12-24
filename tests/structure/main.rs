//! Ratchet on the structure of the code: how much the parts know of each other, where one type
//! stands for many things, and what every page chooses for itself.
//!
//! `structure-budget.txt` holds one line per measure (`<name> <now> <target>`). A count above its
//! line fails the test, and so does one below: the line is then lowered to it, so what was
//! gained stays. No line is ever raised, and a line that has reached its target is still held.
//!
//! The sources are parsed (`syn`), so comments and texts are no places, and tests are known by
//! their `cfg`, not by the name of a file. The numbers say that a thing is not getting worse;
//! that it is good, they do not say.
//!
//! Where the places are: `cargo test --test structure -- --ignored --nocapture every_place`.

#[path = "../common/mod.rs"]
mod common;
#[cfg(test)]
mod examples;
mod facts;
mod measures;
mod source;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::{fs, io};

use facts::Facts;
use measures::{LIMITS, Place, REPORTED};

const BUDGET: &str = "structure-budget.txt";
const PLACES: &str = "cargo test --test structure -- --ignored --nocapture every_place";
/// So many places are listed one by one, more only per file.
const LISTED: usize = 30;

/// The number now and after the rebuild.
type Budget = BTreeMap<String, (usize, usize)>;

fn parse_budget(text: &str) -> Result<Budget, String> {
    let mut budget = Budget::new();
    let lines = text
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'));
    for line in lines {
        let bad = |why: &str| format!("bad line {line:?}: {why}; it is `<name> <now> <target>`");
        let number = |text: &str| text.parse::<usize>().map_err(|e| bad(&e.to_string()));
        let mut parts = line.split_whitespace();
        let (Some(name), Some(now), Some(target), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(bad("not three parts"));
        };
        let now = number(now)?;
        let target = number(target)?;
        if target > now {
            return Err(format!("{name}: the target {target} is above {now}"));
        }
        if budget.insert(name.to_owned(), (now, target)).is_some() {
            return Err(format!("{name} has two lines"));
        }
    }
    Ok(budget)
}

/// What is wrong with the counts of `sources`.
fn problems(sources: &[Facts<'_>], budget: &Budget) -> Vec<String> {
    let mut problems = Vec::new();
    let known: BTreeSet<&str> = LIMITS.iter().map(|m| m.name).collect();
    for name in budget.keys().filter(|name| !known.contains(name.as_str())) {
        problems.push(format!("{name}: nothing is counted under this name"));
    }
    for measure in &LIMITS {
        let name = measure.name;
        let places = (measure.counts)(sources);
        let have = places.len();
        match budget.get(name) {
            None => problems.push(format!("{name}: {have}, and no line in {BUDGET}")),
            Some((now, target)) if have > *now => problems.push(format!(
                "{name}: {have}, the budget is {now} (target {target}). {}\n{}",
                measure.instead,
                listed(&places)
            )),
            Some((now, _)) if have < *now => problems.push(format!(
                "{name}: {have}, the budget is {now}. Lower the line in {BUDGET} to {have}."
            )),
            Some(_) => {}
        }
    }
    problems
}

/// The places, or how many each file has.
fn listed(places: &[Place]) -> String {
    if places.len() <= LISTED {
        return format!("    {}\n", places.join("\n    "));
    }
    let mut files: BTreeMap<&str, usize> = BTreeMap::new();
    for place in places {
        let file = place.split(':').next().unwrap_or(place);
        *files.entry(file).or_default() += 1;
    }
    let lines: Vec<_> = files
        .iter()
        .map(|(file, n)| format!("{file}: {n}"))
        .collect();
    format!(
        "    {}\n    These are all. The new ones: compare the output of `{PLACES}` here and on main.\n",
        lines.join("\n    ")
    )
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

#[test]
fn the_structure_keeps_its_budget() -> io::Result<()> {
    let sources = source::workspace(root())?;
    let facts: Vec<Facts<'_>> = sources.iter().map(Facts::of).collect();
    let text = fs::read_to_string(root().join(BUDGET))?;
    let budget = parse_budget(&text).map_err(io::Error::other)?;
    let problems = problems(&facts, &budget);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    Ok(())
}

#[test]
#[ignore = "prints every place that is counted; for whoever lowers a line"]
fn every_place() -> io::Result<()> {
    let sources = source::workspace(root())?;
    let facts: Vec<Facts<'_>> = sources.iter().map(Facts::of).collect();
    for measure in LIMITS.iter().chain(&REPORTED) {
        let places = (measure.counts)(&facts);
        println!("{} {}", measure.name, places.len());
        for place in places {
            println!("    {place}");
        }
    }
    Ok(())
}
