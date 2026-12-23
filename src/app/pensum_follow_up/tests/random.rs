//! Random sequences of saves, corrections, errors, interruptions, closing, locking and other
//! weekly hours. The test knows which part of a day each booking is.

use super::*;
use easy_harvest_core::holidays::swiss_public_holidays;
use std::sync::atomic::{AtomicU8, Ordering::SeqCst};

/// A small generator of its own, so that a seed gives the same sequence everywhere.
struct Rng(u64);

impl Rng {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % end
    }

    fn one_of<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kind {
    weekly_hours: bool,
    interruptions: bool,
}

const fn kind(weekly_hours: bool, interruptions: bool) -> Kind {
    Kind {
        weekly_hours,
        interruptions,
    }
}

const KINDS: [Kind; 4] = [
    kind(false, false),
    kind(false, true),
    kind(true, false),
    kind(true, true),
];

/// What a booking is.
#[derive(Debug, Clone, Copy)]
struct Meant {
    /// Unknown once its hours fit no part of a day and the app has forgotten the earlier ones.
    full_day: Option<bool>,
    /// The app corrected it or was asked to, so it knows the part for the session.
    is_decided: bool,
}

const DAYS: [&str; 8] = [
    "2025-03-03",
    "2025-03-04",
    "2025-03-10",
    "2025-05-05",
    "2025-09-10",
    "2025-09-11",
    "2025-12-24",
    "2026-03-02",
];
const CHANGES: [(&str, u32); 3] = [("01.02.2025", 2), ("01.05.2025", 5), ("01.09.2025", 9)];
const PERCENT: [&str; 7] = ["100", "80", "50", "40", "60", "25", "20"];

/// What the stand-in does with a change; it is good for one.
const CARRY_OUT: u8 = 0;
const REFUSE: u8 = 1;
const NO_REPLY: u8 = 2;

struct Sequence {
    app: EasyHarvest,
    entries: Entries,
    log: Log,
    /// What happens to the change after `skipped` others.
    fault: Arc<AtomicU8>,
    skipped: Arc<AtomicU8>,
    meant: BTreeMap<i64, Meant>,
    rng: Rng,
    seen: usize,
    story: Vec<String>,
    problems: Vec<String>,
    _dir: tempfile::TempDir,
}

fn day_of(id: i64) -> Date {
    let index = usize::try_from(id - 1).unwrap();
    Date::parse_iso(DAYS[index]).unwrap()
}

fn is_same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.02
}

impl Sequence {
    fn new(seed: u64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let entries: Entries = Arc::default();
        let (fault, skipped) = (Arc::new(AtomicU8::new(0)), Arc::new(AtomicU8::new(0)));
        let (store, next, skip) = (
            Arc::clone(&entries),
            Arc::clone(&fault),
            Arc::clone(&skipped),
        );
        let (url, log) = stub(move |request, _| {
            let mut entries = store.lock().unwrap();
            if request.method == "GET" {
                let range = between(request, "from=")..=between(request, "to=");
                let found = entries.iter().filter(|e| range.contains(&e.date));
                return entry_list(&found.map(held_json).collect::<Vec<_>>());
            }
            let fault = if skip.load(SeqCst) == 0 {
                next.swap(CARRY_OUT, SeqCst)
            } else {
                skip.fetch_sub(1, SeqCst);
                CARRY_OUT
            };
            if fault == REFUSE {
                return (422, "{}".to_owned());
            }
            let id: i64 = request.path.rsplit('/').next().unwrap().parse().unwrap();
            let entry = entries.iter_mut().find(|e| e.id == id).unwrap();
            let hours = request.json()["hours"].as_f64().unwrap();
            entry.hours = (hours * 100.0).round() / 100.0;
            if fault == NO_REPLY {
                return NO_ANSWER;
            }
            (200, held_json(entry))
        });
        let mut sequence = Self {
            app: app(dir.path(), &url),
            entries,
            log,
            fault,
            skipped,
            meant: BTreeMap::new(),
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x00AB_CDEF),
            seen: 0,
            story: Vec::new(),
            problems: Vec::new(),
            _dir: dir,
        };
        for (id, day) in (1..).zip(DAYS) {
            let full_day = sequence.rng.below(2) == 0;
            let hours = (sequence.part(id, full_day) * 100.0).round() / 100.0;
            sequence.entries.lock().unwrap().push(held(id, day, hours));
            let meant = Meant {
                full_day: Some(full_day),
                is_decided: false,
            };
            sequence.meant.insert(id, meant);
        }
        sequence
    }

    /// The hours of a full or half day on the day of entry `id` now.
    fn part(&self, id: i64, full_day: bool) -> f64 {
        let day = day_of(id);
        let holidays = swiss_public_holidays(day.year());
        let hours = self.app.work_hours(OWN);
        hours.vacation_hours(day, full_day, &holidays)
    }

    fn listed(&self) -> Vec<StaleBooking> {
        match self.app.follow_up(OWN).map(|follow_up| &follow_up.state) {
            Some(State::Listed(bookings)) => bookings.clone(),
            _ => Vec::new(),
        }
    }

    async fn set_pensum(&mut self, (date, month): (&str, u32)) {
        let percent = self.rng.one_of(&PERCENT);
        self.story.push(format!("{percent} % from {date}"));
        let day = d(2025, month, 1);
        let changes = &self.app.work_hours(OWN).pensum.changes;
        if changes.contains_key(&day) {
            edited(&mut self.app, OWN, day, percent).await;
        } else {
            changed(&mut self.app, OWN, date, percent).await;
        }
    }

    async fn set_weekly_hours(&mut self) {
        let hours = self.rng.one_of(&["40", "41"]);
        self.story.push(format!("{hours} h a week"));
        weekly_hours(&mut self.app, hours).await;
    }

    /// Presses the common button or that of an unsure group; an interruption comes after some of
    /// the messages.
    async fn press(&mut self, is_common: bool, kind: Kind) {
        let listed = self.listed();
        let group = if is_common {
            Some(Group::Sure)
        } else {
            let shown = self.app.pensum_follow_up(OWN);
            let unsure = shown.map_or_default(|listed| listed.unsure);
            let mut buttons = unsure.into_iter().filter_map(|group| group.correct);
            buttons.next().map(|(_, group)| group)
        };
        let Some(group) = group else { return };
        let fault = self.rng.one_of(&[CARRY_OUT, CARRY_OUT, REFUSE, NO_REPLY]);
        self.fault.store(fault, SeqCst);
        let skipped = self.rng.one_of(&[0, 1, 2]);
        self.skipped.store(skipped, SeqCst);
        let is_interrupted = kind.interruptions && self.rng.below(3) == 0;
        let mut left = if is_interrupted {
            1 + self.rng.below(8)
        } else {
            usize::MAX
        };
        self.story.push(format!(
            "press {group:?}, fault {fault} after {skipped}, {left} messages"
        ));
        let task = Message::Pensum(PensumMsg::CorrectBookings(group.clone()));
        let mut waiting = vec![task];
        while let Some(message) = waiting.pop() {
            if left == 0 {
                break;
            }
            left -= 1;
            waiting.extend(messages(self.app.update(message)).await);
        }
        self.fault.store(CARRY_OUT, SeqCst);
        self.check_sent(&group);
        if group == Group::Sure {
            for booking in listed.iter().filter(|b| !b.is_locked) {
                if Group::of(booking) == Group::Sure {
                    self.meant.get_mut(&booking.entry_id).unwrap().is_decided = true;
                }
            }
        }
        if self.app.is_correcting_bookings() {
            // What is on its way is lost with the request.
            if kind.weekly_hours && self.rng.below(2) == 0 {
                self.set_weekly_hours().await;
            } else {
                self.set_pensum(CHANGES[2]).await;
            }
        }
    }

    /// Each change since the last look gives a booking the hours of its own part of a day.
    fn check_sent(&mut self, group: &Group) {
        let all = sent(&self.log);
        for (line, body) in &all[self.seen..] {
            let id: i64 = line.rsplit('/').next().unwrap().parse().unwrap();
            let hours = body["hours"].as_f64().unwrap();
            let meant = self.meant[&id];
            if let Group::MaybeRight { was_full_day, .. } = group {
                // The user decided with the button; a refused change leaves it open for the app.
                let full_day = Some(*was_full_day);
                if meant.is_decided && meant.full_day != full_day {
                    self.problems.push(format!("{id} was decided already"));
                }
                let entries = self.entries.lock().unwrap();
                let is_made = entries
                    .iter()
                    .any(|e| e.id == id && is_same(e.hours, hours));
                let is_decided = meant.is_decided || is_made;
                self.meant.insert(
                    id,
                    Meant {
                        full_day,
                        is_decided,
                    },
                );
            }
            if let Some(full_day) = self.meant[&id].full_day {
                let right = self.part(id, full_day);
                if !is_same(right, hours) {
                    let problem = format!("{id} ({meant:?}) got {hours}, right is {right}");
                    self.problems.push(problem);
                }
            }
        }
        self.seen = all.len();
    }

    /// Nothing the app was told is asked again. Without a list the user leaves every booking as
    /// it is: one that fits a part of a day now counts as that part.
    fn follow_list(&mut self) {
        for booking in self.listed() {
            let is_decided = self.meant[&booking.entry_id].is_decided;
            if is_decided && Group::of(&booking) != Group::Sure {
                self.problems.push(format!("asks again: {booking:?}"));
            }
        }
        let follow_up = self.app.pensum.follow_ups.get(&OWN);
        if follow_up.is_some_and(|follow_up| !follow_up.is_finished()) {
            return;
        }
        for entry in self.entries.lock().unwrap().iter() {
            let fits = |full_day| is_same(self.part(entry.id, full_day), entry.hours);
            let meant = self.meant[&entry.id];
            if !meant.is_decided && !meant.full_day.is_some_and(fits) {
                let now = [true, false].into_iter().find(|&full_day| fits(full_day));
                let full_day = now.filter(|_| meant.full_day.is_some());
                self.meant.insert(entry.id, Meant { full_day, ..meant });
            }
        }
    }

    async fn step(&mut self, kind: Kind) {
        match self.rng.below(if kind.weekly_hours { 11 } else { 10 }) {
            0..=2 => {
                let change = self.rng.one_of(&CHANGES);
                self.set_pensum(change).await;
            }
            3..=6 => self.press(true, kind).await,
            7 => self.press(false, kind).await,
            8 => {
                self.story.push("close".into());
                let close = PensumMsg::CloseFollowUp(OWN);
                run(&mut self.app, Message::Pensum(close)).await;
            }
            9 => {
                let index = self.rng.below(DAYS.len());
                let entry = &mut self.entries.lock().unwrap()[index];
                entry.locked = !entry.locked;
                let (id, locked) = (entry.id, entry.locked);
                self.story.push(format!("{id} locked: {locked}"));
            }
            _ => self.set_weekly_hours().await,
        }
        self.follow_list();
    }
}

/// Runs the sequence of `seed`; returns how many changes it sent, and what went wrong.
async fn sequence(seed: u64, kind: Kind) -> (usize, Option<String>) {
    let mut sequence = Sequence::new(seed);
    for _ in 0..12 {
        sequence.step(kind).await;
        if !sequence.problems.is_empty() {
            let (problems, story) = (&sequence.problems, &sequence.story);
            let text = format!("seed {seed}, {kind:?}: {problems:?} after {story:#?}");
            return (sequence.seen, Some(text));
        }
    }
    (sequence.seen, None)
}

#[tokio::test]
async fn no_booking_gets_the_hours_of_another_part_of_a_day() {
    let mut changes = 0;
    for kind in KINDS {
        for seed in 1..=5 {
            let (sent, problem) = sequence(seed, kind).await;
            assert_eq!(problem, None);
            changes += sent;
        }
    }
    assert!(
        changes > 20,
        "{changes} changes are too few to say anything"
    );
}

#[tokio::test]
#[ignore = "takes minutes; run it after a change of what is corrected"]
async fn no_booking_gets_the_hours_of_another_part_of_a_day_in_many_sequences() {
    for kind in KINDS {
        let (mut changes, mut wrong) = (0, Vec::new());
        for seed in 1..=1500 {
            let (sent, problem) = sequence(seed, kind).await;
            changes += sent;
            wrong.extend(problem);
        }
        println!("{kind:?}: {changes} changes, {} wrong", wrong.len());
        assert_eq!(wrong.first(), None);
    }
}
