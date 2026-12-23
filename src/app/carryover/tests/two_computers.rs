//! Two computers change and calculate the same people at the same time.

use super::adjusted::adjustments;
use super::*;
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;

/// A Harvest in which everyone takes 25 days of vacation and works one hour too much each year.
fn harvest() -> String {
    let full_time = Pensum::constant(pct(100.0));
    let years = (2021..=2025).map(|year| (year, entry_list(&worked(&full_time, year, 1.0, 25))));
    let answers: BTreeMap<_, _> = years.collect();
    stub(move |request, _| answers[&asked(request).1].clone()).0
}

/// Two computers with the same folder. Everyone since 2021 with 25 days a year, all years
/// calculated.
async fn two_computers(dir: &Path, url: &str) -> [EasyHarvest; 2] {
    let mut first = app(dir, url, 2021);
    for who in BOTH {
        calculate(&mut first, who).await;
    }
    assert!(first.save_team_or_warn());
    let mut second = connected(dir, url);
    second.settings = first.settings.clone();
    second.settings_seen = first.settings_seen.clone();
    [first, second]
}

fn give(app: &mut EasyHarvest, who: Person, year: i32, days: f64) {
    change(app, who, |person| {
        let note = "cake for ten years of testing";
        person.extra_vacation.add(year, days, note.into());
    });
}

/// 80 % from July of `year` on.
fn reduce(person: &mut PersonPensum, year: i32) {
    let percentage = pct(80.0);
    let change = PensumChange { percentage };
    person.pensum.changes.insert(d(year, 7, 1), change);
}

/// The vacation days and hours of overtime carried into 2022 to 2025.
fn carried(app: &EasyHarvest, who: Person) -> [(f64, f64); 4] {
    [2022, 2023, 2024, 2025].map(|year| {
        let carried = app.year_inputs(who, year).unwrap().carried;
        (carried.vacation_days, carried.overtime_hours)
    })
}

#[track_caller]
fn assert_carried_into_all(app: &EasyHarvest, who: Person, expected: [(f64, f64); 4]) {
    let found = carried(app, who);
    let mut pairs = found.iter().zip(&expected);
    let is_right = pairs.all(|(a, b)| is_same(a.0, b.0) && is_same(a.1, b.1));
    assert!(is_right, "{who:?}: {found:?} instead of {expected:?}");
    assert_eq!(stored(app, who).recalculate_from, None, "{who:?}");
    assert_eq!(app.carryover_note(who), None, "{who:?}");
}

const NOTHING_LEFT: [(f64, f64); 4] = [(0.0, 1.0), (0.0, 2.0), (0.0, 3.0), (0.0, 4.0)];

/// `here` calculates 2022 again. Before its answer, `there` makes a change, calculates, takes it
/// back and is closed before that is calculated.
async fn changed_and_taken_back(
    who: Person,
    make: fn(&mut PersonPensum),
    take_back: fn(&mut PersonPensum),
) {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
    assert!(here.mark_adjusted_year(who, 2022));
    let job = here.start_carryover_job(who);
    let answers = messages(job).await;

    change(&mut there, who, make);
    calculate(&mut there, who).await;
    let wrong = carried(&there, who)[3];
    assert!(!is_same(wrong.0, 0.0) || !is_same(wrong.1, 4.0), "{who:?}");
    change(&mut there, who, take_back);
    assert_eq!(stored(&there, who).recalculate_from, Some(2022), "{who:?}");

    for answer in answers {
        run(&mut here, answer).await;
    }
    assert_carried_into_all(&here, who, NOTHING_LEFT);
}

#[tokio::test]
async fn days_given_and_taken_back_during_a_job_leave_nothing() {
    for who in BOTH {
        changed_and_taken_back(
            who,
            |person| person.extra_vacation.add(2022, 5.0, "potato".into()),
            |person| assert!(person.extra_vacation.remove(0)),
        )
        .await;
    }
}

#[tokio::test]
async fn a_pensum_changed_and_taken_back_during_a_job_leaves_the_overtime() {
    for who in BOTH {
        changed_and_taken_back(
            who,
            |person| reduce(person, 2022),
            |person| person.pensum.changes.clear(),
        )
        .await;
    }
}

/// They were entered before New Year, without a mark, and synced after the job of the new year.
#[tokio::test]
async fn days_of_last_year_that_arrive_late_are_carried_over_at_the_next_look() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = two_computers(dir.path(), &harvest()).await;
    for who in BOTH {
        let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
        let person = entry_mut(&mut there, who).unwrap();
        person
            .extra_vacation
            .add(2024, 5.0, "companion cube".into());
        there.save(dir.path()).unwrap();
        let look = here.follow_other_computers_on_page();
        finish(&mut here, look).await;
        let mut expected = NOTHING_LEFT;
        expected[3].0 = 5.0;
        assert_carried_into_all(&here, who, expected);
    }
}

/// A save of something else brings them in first, so the look finds nothing new.
#[tokio::test]
async fn late_days_that_came_in_through_a_save_are_carried_over_too() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = two_computers(dir.path(), &harvest()).await;
    let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
    let own = there.own.as_mut().unwrap();
    own.extra_vacation.add(2024, 5.0, "companion cube".into());
    there.save(dir.path()).unwrap();
    give(&mut here, SAM, 2025, 1.0);
    assert_eq!(stored(&here, Person::Own).extra_vacation.total(2024), 5.0);
    let look = here.follow_other_computers_on_page();
    finish(&mut here, look).await;
    let mut expected = NOTHING_LEFT;
    expected[3].0 = 5.0;
    assert_carried_into_all(&here, Person::Own, expected);
}

/// The same for a pensum. The figures here agree with a calculation from scratch.
async fn late_pensum(who: Person, bring_in: impl AsyncFn(&mut EasyHarvest)) {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = two_computers(dir.path(), &harvest()).await;
    let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
    reduce(entry_mut(&mut there, who).unwrap(), 2024);
    there.save(dir.path()).unwrap();
    bring_in(&mut here).await;
    let look = here.follow_other_computers_on_page();
    finish(&mut here, look).await;
    let found = carried(&here, who);
    let reset = here.on_carryover_reset(who);
    finish(&mut here, reset).await;
    let right = carried(&here, who);
    assert!(!is_same(right[3].1, 4.0), "{who:?}: {right:?}");
    assert_eq!(found, right, "{who:?}");
}

#[tokio::test]
async fn a_pensum_of_last_year_that_arrives_late_is_calculated_at_the_next_look() {
    for who in BOTH {
        late_pensum(who, async |_| {}).await;
    }
}

#[tokio::test]
async fn a_late_pensum_that_came_in_through_a_save_is_calculated_too() {
    for (who, other) in [(Person::Own, SAM), (SAM, Person::Own)] {
        late_pensum(who, async |here| give(here, other, 2025, 1.0)).await;
    }
}

/// 200 hours in `year`, as `there` enters them, with their mark.
fn adjust(app: &mut EasyHarvest, dir: &Path, who: Person, year: i32) {
    assert!(app.mark_adjusted_year(who, year));
    push_adjustment(app, dir, who, year);
}

/// The adjustment alone, as v1.13.0 or a folder that is half synced has it.
fn push_adjustment(app: &mut EasyHarvest, dir: &Path, who: Person, year: i32) {
    let store = adjustments(app, who);
    let id = store.next_id;
    store.next_id += 1;
    store.adjustments_for_mut(year).push(OvertimeAdjustment {
        id,
        date: format!("{year}-12-31"),
        hours: 200.0,
        reason: "The cake is a lie".into(),
    });
    match who {
        Person::Own => app.overtime_adjustments.save(dir).unwrap(),
        Person::Member(_) => app.team_settings.save(dir).unwrap(),
    };
}

const WITH_200_HOURS: [(f64, f64); 4] = [(0.0, 1.0), (0.0, 202.0), (0.0, 203.0), (0.0, 204.0)];

/// The other computer enters it while a job runs here, and is closed before or after its own job
/// has ended.
#[tokio::test]
async fn an_adjustment_entered_there_during_a_job_is_calculated_too() {
    for who in BOTH {
        for is_finished in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
            assert!(here.mark_adjusted_year(who, 2022));
            let job = here.start_carryover_job(who);
            let answers = messages(job).await;
            adjust(&mut there, dir.path(), who, 2022);
            if is_finished {
                calculate(&mut there, who).await;
            }
            for answer in answers {
                run(&mut here, answer).await;
            }
            assert_carried_into_all(&here, who, WITH_200_HOURS);
        }
    }
}

/// v1.13.0 sets no mark, and one that is entered before New Year needs none.
#[tokio::test]
async fn an_adjustment_that_arrives_without_a_mark_is_calculated_at_the_next_look() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
        push_adjustment(&mut there, dir.path(), who, 2022);
        let look = here.follow_other_computers_on_page();
        finish(&mut here, look).await;
        assert_carried_into_all(&here, who, WITH_200_HOURS);
        let number = there.carryover_jobs.last_number;
        let look = there.follow_other_computers_on_page();
        finish(&mut there, look).await;
        assert_carried_into_all(&there, who, WITH_200_HOURS);
        assert_eq!(there.carryover_jobs.last_number, number, "{who:?}: once");
    }
}

#[tokio::test]
async fn an_adjustment_that_arrives_without_a_mark_is_found_at_the_start() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [_, mut there] = two_computers(dir.path(), &harvest()).await;
        push_adjustment(&mut there, dir.path(), who, 2022);
        there.reload_history();
        assert_eq!(stored(&there, who).recalculate_from, Some(2022), "{who:?}");
        calculate(&mut there, who).await;
        assert_carried_into_all(&there, who, WITH_200_HOURS);
    }
}

/// Neither a build before the note nor v1.13.0 leaves one.
#[tokio::test]
async fn results_without_a_note_stay_and_get_one_at_the_start() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = two_computers(dir.path(), &harvest()).await;
    let mut there = easy_harvest_store::pensum_history::load(dir.path()).0;
    for who in BOTH {
        for result in entry_mut(&mut there, who).unwrap().carryover.values_mut() {
            assert!(result.calculated_with.take().is_some());
            // Not what a calculation gives, so that one is noticed.
            result.vacation_days = 7.0;
        }
    }
    there.save(dir.path()).unwrap();
    here.reload_history();
    let in_file = || std::fs::read(dir.path().join("pensum_history.json")).unwrap();
    let noted = in_file();
    for who in BOTH {
        let person = stored(&here, who);
        assert_eq!(person.recalculate_from, None, "{who:?}");
        assert!(carried(&here, who).iter().all(|days| is_same(days.0, 7.0)));
        let mut results = person.carryover.values();
        assert!(results.all(|result| result.calculated_with.is_some()));
    }
    here.reload_history();
    assert_eq!(in_file(), noted, "written once");
    change(&mut here, SAM, |sam| reduce(sam, 2023));
    assert_eq!(stored(&here, SAM).recalculate_from, Some(2023));
}

/// Days of this year change no result, so nothing is out of date.
#[tokio::test]
async fn days_of_this_year_that_arrive_during_a_job_start_no_other_one() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &harvest()).await;
    for who in BOTH {
        assert!(here.mark_adjusted_year(who, 2022));
        let job = here.start_carryover_job(who);
        let number = here.carryover_jobs.last_number;
        let answers = messages(job).await;
        give(&mut there, who, 2025, 5.0);
        for answer in answers {
            run(&mut here, answer).await;
        }
        assert_eq!(here.carryover_jobs.last_number, number, "{who:?}");
        assert_carried_into_all(&here, who, NOTHING_LEFT);
    }
}

/// A small xorshift generator: the same seed gives the same sequence everywhere.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from((self.0 >> 11) % u64::try_from(sides).unwrap()).unwrap()
    }
}

/// Answers on their way, with the computer that waits for each.
type Waiting = Vec<(usize, Message)>;

async fn send_off(waiting: &mut Waiting, at: usize, task: Task<Message>) {
    let answers = messages(task).await;
    waiting.extend(answers.into_iter().map(|answer| (at, answer)));
}

/// One change, job, look or answer on one of the two computers.
async fn one_step(dice: &mut Dice, apps: &mut [EasyHarvest; 2], waiting: &mut Waiting) -> String {
    let (at, who) = (dice.roll(2), BOTH[dice.roll(2)]);
    let year = 2021 + i32::try_from(dice.roll(6)).unwrap();
    let step = dice.roll(10);
    let app = &mut apps[at];
    let task = match step {
        0..=2 => {
            give(app, who, year, 5.0);
            app.start_carryover_job(who)
        }
        3 | 4 => {
            let lists = stored(app, who).extra_vacation.years;
            let ids: Vec<_> = lists.values().flatten().map(|entry| entry.id).collect();
            if !ids.is_empty() {
                let id = ids[dice.roll(ids.len())];
                change(app, who, |person| assert!(person.extra_vacation.remove(id)));
            }
            app.start_carryover_job(who)
        }
        5 => {
            change(app, who, |person| {
                if person.pensum.changes.is_empty() {
                    reduce(person, year.min(2024));
                } else {
                    person.pensum.changes.clear();
                }
            });
            app.start_carryover_job(who)
        }
        6 => app.follow_other_computers_on_page(),
        _ if waiting.is_empty() => Task::none(),
        _ => {
            let (at, answer) = waiting.remove(dice.roll(waiting.len()));
            let task = apps[at].update(answer);
            send_off(waiting, at, task).await;
            return format!("{at} answer");
        }
    };
    send_off(waiting, at, task).await;
    format!("{at} {who:?} {step} {year}")
}

/// Seeds that each end wrong without one of the checks in `pensum/marks.rs` or in the merge.
const CHAMBERS: [u64; 7] = [1, 40, 96, 221, 231, 430, 574];

/// Whatever the order, both computers end with what a calculation from scratch gives. The numbers
/// of the test chambers are the seeds.
#[tokio::test]
async fn in_any_order_both_end_with_the_right_carryover() {
    let url = harvest();
    for chamber in CHAMBERS {
        let dir = tempfile::tempdir().unwrap();
        let mut apps = two_computers(dir.path(), &url).await;
        let mut dice = Dice(chamber.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut waiting, mut log) = (Waiting::new(), Vec::new());
        for _ in 0..16 {
            log.push(one_step(&mut dice, &mut apps, &mut waiting).await);
        }
        while !waiting.is_empty() {
            let (at, answer) = waiting.remove(0);
            let task = apps[at].update(answer);
            send_off(&mut waiting, at, task).await;
        }
        for at in [0, 1, 0, 1] {
            let look = apps[at].follow_other_computers_on_page();
            finish(&mut apps[at], look).await;
        }
        let numbers = apps.each_ref().map(|app| app.carryover_jobs.last_number);
        for app in &mut apps {
            let look = app.follow_other_computers_on_page();
            finish(app, look).await;
        }
        let after = apps.each_ref().map(|app| app.carryover_jobs.last_number);
        assert_eq!(
            after, numbers,
            "chamber {chamber} does not settle: {log:#?}"
        );
        let ends = apps.each_ref().map(|app| BOTH.map(|who| carried(app, who)));
        for (n, who) in BOTH.into_iter().enumerate() {
            let reset = apps[0].on_carryover_reset(who);
            finish(&mut apps[0], reset).await;
            let right = carried(&apps[0], who);
            for end in &ends {
                let mut pairs = end[n].iter().zip(&right);
                let is_right = pairs.all(|(a, b)| is_same(a.0, b.0) && is_same(a.1, b.1));
                assert!(
                    is_right,
                    "chamber {chamber}, {who:?}: {:?} instead of {right:?}: {log:#?}",
                    end[n]
                );
            }
        }
    }
}
