#![cfg(test)]
//! Changes on several computers in random order: the file and every computer hold what all of them
//! did. Written with the overtime adjustments, whose reasons say which record is which.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustmentStore;
use easy_harvest_core::time::Date;
use easy_harvest_store::Tracked;

type Store = Tracked<OvertimeAdjustmentStore>;
/// The hours of each record by its reason.
type Records = BTreeMap<String, f64>;

#[derive(Debug, Clone, Copy)]
enum Step {
    Add {
        year: i32,
    },
    /// The record at this place, counted round.
    Remove(usize),
    Edit(usize),
    Save,
    TakeOver,
}

struct Computer {
    store: Store,
    /// What the file held when this computer last read or wrote it, and the records it had changed
    /// when another one deleted them: a deletion here is meant for those too.
    seen: Records,
}

impl Computer {
    /// Year and id of the record at `place`, counted round.
    fn record(&self, place: usize) -> Option<(i32, u64)> {
        let all: Vec<_> = self
            .store
            .years
            .iter()
            .flat_map(|(year, list)| list.iter().map(|a| (*year, a.id)))
            .collect();
        all.get(place.checked_rem(all.len())?).copied()
    }

    fn has_unique_ids(&self) -> bool {
        let ids: Vec<u64> = self.store.years.values().flatten().map(|a| a.id).collect();
        let unique: BTreeSet<_> = ids.iter().collect();
        unique.len() == ids.len() && ids.iter().all(|id| *id < self.store.next_id)
    }
}

/// Some computers with one data folder.
struct Office {
    dir: tempfile::TempDir,
    computers: Vec<Computer>,
    /// What the file has to hold, once it was written.
    file: Option<Records>,
    steps: u32,
}

impl Office {
    fn new(computers: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let computer = |_| Computer {
            store: load(dir.path()),
            seen: Records::new(),
        };
        let computers = (0..computers).map(computer).collect();
        Self {
            dir,
            computers,
            file: None,
            steps: 0,
        }
    }

    /// Does `step` on the computer `who`. Says what is wrong after it.
    fn go(&mut self, who: usize, step: Step) -> Result<(), String> {
        self.steps += 1;
        let number = self.steps;
        let computer = &mut self.computers[who];
        match step {
            Step::Add { year } => {
                let day = Date::new(year, 3, 1).unwrap();
                computer.store.add(day, 1.0, format!("cake {number}"));
            }
            Step::Remove(place) => {
                if let Some((year, id)) = computer.record(place) {
                    computer.store.remove(year, id);
                }
            }
            Step::Edit(place) => {
                if let Some((year, id)) = computer.record(place) {
                    let list = computer.store.adjustments_for_mut(year);
                    let record = list.iter_mut().find(|a| a.id == id).unwrap();
                    record.hours = f64::from(number) + 1.0;
                }
            }
            Step::Save | Step::TakeOver => self.sync(who, matches!(step, Step::Save))?,
        }
        if self.computers[who].has_unique_ids() {
            Ok(())
        } else {
            Err("an id is there twice or not used up".to_owned())
        }
    }

    fn sync(&mut self, who: usize, is_save: bool) -> Result<(), String> {
        let computer = &mut self.computers[who];
        let mine = records(&computer.store);
        if !is_save && self.file.is_none() {
            return Ok(());
        }
        let mut expected = self.file.clone().unwrap_or_default();
        expected.retain(|name, _| mine.contains_key(name) || !computer.seen.contains_key(name));
        for (name, hours) in &mine {
            if computer.seen.get(name) != Some(hours) {
                expected.insert(name.clone(), *hours);
            }
        }
        if is_save {
            computer.store.save(self.dir.path()).unwrap();
            self.file = Some(expected.clone());
            let file = records(&load(self.dir.path()));
            if file != expected {
                return Err(format!("the file holds {file:?}, not {expected:?}"));
            }
        } else {
            computer.store.take_over(self.dir.path()).unwrap();
        }
        let known = std::mem::replace(&mut computer.seen, self.file.clone().unwrap_or_default());
        if !is_save {
            for (name, hours) in known {
                if mine.contains_key(&name) && mine.get(&name) != Some(&hours) {
                    computer.seen.entry(name).or_insert(hours);
                }
            }
        }
        let held = records(&computer.store);
        if held == expected {
            Ok(())
        } else {
            Err(format!("computer {who} holds {held:?}, not {expected:?}"))
        }
    }
}

fn load(dir: &Path) -> Store {
    Store::load(dir).0
}

fn records(store: &Store) -> Records {
    let all = store.years.values().flatten();
    all.map(|a| (a.reason.clone(), a.hours)).collect()
}

/// Random numbers that are the same in every run.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 >> 33).unwrap() % sides
    }

    fn change(&mut self) -> Step {
        match self.roll(4) {
            0 | 1 => Step::Add {
                year: [2025, 2026][self.roll(2)],
            },
            2 => Step::Remove(self.roll(100)),
            _ => Step::Edit(self.roll(100)),
        }
    }
}

const SEQUENCES: u64 = 300;

/// `SEQUENCES` stories of 40 turns on `computers` computers; `turn` makes the steps of one.
fn no_story_loses_anything(computers: usize, turn: impl Fn(&mut Dice) -> Vec<Step>) {
    for seed in 1..=SEQUENCES {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let mut office = Office::new(computers);
        let mut story = Vec::new();
        for _ in 0..40 {
            let who = dice.roll(computers);
            for step in turn(&mut dice) {
                story.push((who, step));
                let result = office.go(who, step);
                assert_eq!(result, Ok(()), "seed {seed}, after {story:?}");
            }
        }
    }
}

#[test]
fn two_computers_lose_nothing_even_with_changes_that_wait() {
    no_story_loses_anything(2, |dice| match dice.roll(6) {
        0 => vec![Step::TakeOver],
        1 | 2 => vec![Step::Save],
        _ => vec![dice.change()],
    });
}

#[test]
fn three_computers_that_save_each_change_lose_nothing() {
    no_story_loses_anything(3, |dice| match dice.roll(4) {
        0 => vec![Step::TakeOver],
        _ => vec![dice.change(), Step::Save],
    });
}

#[test]
fn three_computers_lose_nothing_even_with_changes_that_wait() {
    no_story_loses_anything(3, |dice| match dice.roll(6) {
        0 => vec![Step::TakeOver],
        1 | 2 => vec![Step::Save],
        _ => vec![dice.change()],
    });
}

/// A record that is edited here while another computer deletes it stays, and it is still the same
/// one: a third computer that deleted it too, but had not saved that, reaches it.
#[test]
fn an_edited_record_that_was_deleted_elsewhere_stays_the_same_record() {
    let mut office = Office::new(3);
    let (deletes, waits, edits) = (0, 1, 2);
    for (who, step) in [
        (edits, Step::Add { year: 2026 }),
        (edits, Step::Save),
        (deletes, Step::TakeOver),
        (waits, Step::TakeOver),
        (deletes, Step::Remove(0)),
        (deletes, Step::Save),
        (waits, Step::Remove(0)),
        (edits, Step::Edit(0)),
        (edits, Step::TakeOver),
        (edits, Step::TakeOver),
        (edits, Step::Save),
    ] {
        assert_eq!(office.go(who, step), Ok(()));
    }
    let edited = Records::from([("cake 1".to_owned(), 9.0)]);
    assert_eq!(records(&load(office.dir.path())), edited);
    assert_eq!(office.go(waits, Step::TakeOver), Ok(()));
    assert_eq!(office.go(waits, Step::Save), Ok(()));
    assert_eq!(records(&load(office.dir.path())), Records::new());
}
