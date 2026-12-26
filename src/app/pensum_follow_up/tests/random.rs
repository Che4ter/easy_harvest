//! Random sequences of saves, corrections, errors, interruptions, closing, locking, other weekly
//! hours, new bookings and edits by hand. The test knows which part of a day each booking is.
//!
//! One case is left out, because it is accepted: an edit by hand of a booking whose last change got
//! no answer. The app cannot tell the edit from that change (`Sequence::unanswered`).

use super::*;
use easy_harvest_core::holidays::swiss_public_holidays;
use std::collections::BTreeSet;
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
    /// The bookings whose last change got no answer.
    unanswered: BTreeSet<i64>,
    rng: Rng,
    seen: usize,
    story: Vec<String>,
    problems: Vec<String>,
    _dir: tempfile::TempDir,
}

fn is_same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.02
}

/// The hours of a full or half day on `day` now.
fn part(app: &EasyHarvest, day: &str, full_day: bool) -> f64 {
    let day = Date::parse_iso(day).unwrap();
    let holidays = swiss_public_holidays(day.year());
    let hours = app.known_hours(OWN);
    hours.vacation_hours(day, full_day, &holidays)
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
            unanswered: BTreeSet::new(),
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x00AB_CDEF),
            seen: 0,
            story: Vec::new(),
            problems: Vec::new(),
            _dir: dir,
        };
        for day in DAYS {
            sequence.book(day);
        }
        sequence
    }

    /// Books a full or half day with the hours of now.
    fn book(&mut self, day: &'static str) -> i64 {
        let full_day = self.rng.below(2) == 0;
        let mut entries = self.entries.lock().unwrap();
        let id = entries.last().map_or(1, |last| last.id + 1);
        let hours = part(&self.app, day, full_day);
        entries.push(held(id, day, (hours * 100.0).round() / 100.0));
        let meant = Meant {
            full_day: Some(full_day),
            is_decided: false,
        };
        self.meant.insert(id, meant);
        id
    }

    fn day_of(&self, id: i64) -> &'static str {
        let entries = self.entries.lock().unwrap();
        entries.iter().find(|e| e.id == id).unwrap().date
    }

    /// Someone gives a booking other hours in Harvest, those of a full or half day now: mostly one
    /// the app corrected, because its memory must not outlive the edit.
    fn edit_by_hand(&mut self) {
        let mut entries = self.entries.lock().unwrap();
        let mut found: Vec<_> = entries.iter_mut().collect();
        if self.rng.below(4) > 0 {
            found.retain(|entry| self.meant[&entry.id].is_decided);
        }
        if found.is_empty() {
            return;
        }
        let index = self.rng.below(found.len());
        let full_day = self.rng.below(2) == 0;
        let entry = found.swap_remove(index);
        let hours = part(&self.app, entry.date, full_day);
        if entry.locked || is_same(hours, entry.hours) || self.unanswered.contains(&entry.id) {
            return;
        }
        entry.hours = (hours * 100.0).round() / 100.0;
        let meant = Meant {
            full_day: Some(full_day),
            is_decided: false,
        };
        self.meant.insert(entry.id, meant);
        let (id, hours) = (entry.id, entry.hours);
        self.story.push(format!("{id} by hand: {hours} h"));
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
        let changes = &self.app.known_hours(OWN).pensum.changes;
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
        let is_answer_lost = self.app.is_correcting_bookings()
            && self.log.all().last().is_some_and(|r| r.method == "PATCH");
        let is_unanswered =
            is_answer_lost || fault == NO_REPLY && self.fault.swap(CARRY_OUT, SeqCst) == CARRY_OUT;
        self.fault.store(CARRY_OUT, SeqCst);
        let sent = self.check_sent(&group);
        self.unanswered.retain(|id| !sent.contains(id));
        let last = sent.last().filter(|_| is_unanswered);
        self.unanswered.extend(last);
        if group == Group::Sure {
            self.decide(&listed, &sent);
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

    /// The common button was pressed for `listed` and changed `sent`: the app knows what they are, if
    /// nobody gave them other hours since they were listed.
    fn decide(&mut self, listed: &[StaleBooking], sent: &[i64]) {
        let entries = self.entries.lock().unwrap();
        for booking in listed.iter().filter(|b| !b.is_locked) {
            if Group::of(booking) != Group::Sure {
                continue;
            }
            let id = booking.entry_id;
            let now = entries.iter().find(|e| e.id == id).unwrap().hours;
            if is_same(now, booking.booked) || sent.contains(&id) {
                self.meant.get_mut(&id).unwrap().is_decided = true;
            }
        }
    }

    /// Each change since the last look gives a booking the hours of its own part of a day.
    /// Returns those bookings.
    fn check_sent(&mut self, group: &Group) -> Vec<i64> {
        let all = sent(&self.log);
        let mut ids = Vec::new();
        for (line, body) in &all[self.seen..] {
            let id: i64 = line.rsplit('/').next().unwrap().parse().unwrap();
            ids.push(id);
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
                let right = part(&self.app, self.day_of(id), full_day);
                if !is_same(right, hours) {
                    let problem = format!("{id} ({meant:?}) got {hours}, right is {right}");
                    self.problems.push(problem);
                }
            }
        }
        self.seen = all.len();
        ids
    }

    /// Whether `booking` has the hours of a full or half day in the full-time week of now.
    fn is_of_this_week(&self, booking: &StaleBooking) -> bool {
        let holidays = swiss_public_holidays(booking.date.year());
        let weekly = self.app.settings.total_weekly_hours;
        PERCENT.iter().any(|percent| {
            let share = percent.parse::<f64>().unwrap() / 100.0;
            let pensum = Pensum::constant(Percentage::new(share).unwrap());
            let hours = WorkHours { weekly, pensum };
            let part = |full_day| hours.vacation_hours(booking.date, full_day, &holidays);
            is_same(part(true), booking.booked) || is_same(part(false), booking.booked)
        })
    }

    /// Nothing the app was told is asked again, the usual group names the hours of the right part
    /// of a day, and no booking is compared with the hours of another full-time week. Without a
    /// list the user leaves every booking as it is: one that fits a part of a day now counts as
    /// that part.
    fn follow_list(&mut self) {
        for booking in self.listed() {
            let id = booking.entry_id;
            let meant = self.meant[&id];
            if !self.is_of_this_week(&booking) {
                let problem = format!("lists hours of another full-time week: {booking:?}");
                self.problems.push(problem);
            }
            let CorrectHours::Sure { hours, .. } = booking.correct else {
                if meant.is_decided {
                    self.problems.push(format!("asks again: {booking:?}"));
                }
                continue;
            };
            let entries = self.entries.lock().unwrap();
            let entry = entries.iter().find(|e| e.id == id).unwrap();
            // An edit by hand shows in the list when it is read again.
            if let Some(full_day) = meant.full_day
                && is_same(entry.hours, booking.booked)
                && !is_same(part(&self.app, entry.date, full_day), hours)
            {
                let problem = format!("lists {booking:?}, which is {meant:?}");
                self.problems.push(problem);
            }
        }
        let follow_up = self.app.pensum.follow_ups.get(&OWN);
        if follow_up.is_some_and(|follow_up| !follow_up.is_finished()) {
            return;
        }
        for entry in self.entries.lock().unwrap().iter() {
            let fits = |full_day| is_same(part(&self.app, entry.date, full_day), entry.hours);
            let meant = self.meant[&entry.id];
            if !meant.is_decided && !meant.full_day.is_some_and(fits) {
                let now = [true, false].into_iter().find(|&full_day| fits(full_day));
                let full_day = now.filter(|_| meant.full_day.is_some());
                self.meant.insert(entry.id, Meant { full_day, ..meant });
            }
        }
    }

    async fn step(&mut self, kind: Kind) {
        match self.rng.below(if kind.weekly_hours { 14 } else { 13 }) {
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
                let mut entries = self.entries.lock().unwrap();
                let index = self.rng.below(entries.len());
                let entry = &mut entries[index];
                entry.locked = !entry.locked;
                let (id, locked) = (entry.id, entry.locked);
                self.story.push(format!("{id} locked: {locked}"));
            }
            10 | 11 => self.edit_by_hand(),
            12 => {
                let follow_up = self.app.pensum.follow_ups.get(&OWN);
                if follow_up.is_some_and(|follow_up| !follow_up.is_finished()) {
                    let day = self.rng.one_of(&DAYS);
                    let id = self.book(day);
                    self.story.push(format!("{id} booked on {day}"));
                }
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

/// 15 fails when a corrected booking also stays known by the hours before, 16 when other weekly
/// hours keep the earlier hours.
const SEEDS: [u64; 7] = [1, 2, 3, 4, 5, 15, 16];

#[tokio::test]
async fn no_booking_gets_the_hours_of_another_part_of_a_day() {
    let mut changes = 0;
    for kind in KINDS {
        for seed in SEEDS {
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
