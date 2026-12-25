//! Changes, jobs and looks on two computers in a random order.

use super::adjusted::adjustments;
use super::late_files::started;
use super::start_day_lost::lose_the_start_day;
use super::two_computers::{carried, give, harvest, push_adjustment, reduce, two_computers};
use super::typed_days::save_in_form;
use super::vacation_tasks::set_tasks;
use super::*;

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

/// Changes `edit` in `file` alone, as v1.13.0 or a folder that is half synced has it.
pub(super) fn edit_file(dir: &Path, file: &str, edit: impl FnOnce(&mut serde_json::Value)) {
    let path = dir.join(file);
    let mut json = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    edit(&mut json);
    std::fs::write(path, json.to_string()).unwrap();
}

/// Takes the adjustments of `who` away, or enters 200 hours when there are none.
fn toggle_adjustment(app: &mut EasyHarvest, dir: &Path, who: Person, year: i32, in_the_app: bool) {
    let mut years = adjustments(app, who).years.clone().into_iter();
    let entered = years.find(|(_, list)| !list.is_empty());
    let year = entered.as_ref().map_or(year, |(year, _)| *year);
    if in_the_app {
        assert!(app.stale_adjusted_year(who, year).is_some());
    }
    if entered.is_none() {
        return push_adjustment(app, dir, who, year);
    }
    adjustments(app, who).adjustments_for_mut(year).clear();
    match who {
        Person::Own => app.overtime_adjustments.save(dir).unwrap(),
        Person::Member(_) => app.team_settings.save(dir).unwrap(),
    };
}

/// Lets nothing count as vacation, or `VACATION` again.
fn toggled_tasks(tasks: &[i64]) -> Vec<i64> {
    if tasks.is_empty() {
        vec![VACATION]
    } else {
        Vec::new()
    }
}

fn toggle_pensum(person: &mut PersonPensum, year: i32) {
    if person.pensum.changes.is_empty() {
        reduce(person, year.min(2024));
    } else {
        person.pensum.changes.clear();
    }
}

/// The vacation days that were typed last for each year.
type TypedDays = BTreeMap<i32, f64>;

fn is_typed(app: &EasyHarvest, year: i32) -> bool {
    let entry = app.settings.carryover.get(&year);
    entry.is_some_and(|entry| entry.is_user_defined)
}

/// Types a carryover into `year`, or deletes the typed one.
fn toggle_typed(app: &mut EasyHarvest, year: i32, days: &mut TypedDays) -> Task<Message> {
    let mut years = app.settings.carryover.iter();
    let typed = years.find(|(_, entry)| entry.is_user_defined);
    if let Some((&year, _)) = typed {
        days.remove(&year);
        return app.on_carryover_delete(Person::Own, year);
    }
    type_days(app, year, 2.0, days)
}

/// Types `vacation_days` into `year`, over what is typed there already.
fn type_days(
    app: &mut EasyHarvest,
    year: i32,
    vacation_days: f64,
    days: &mut TypedDays,
) -> Task<Message> {
    days.insert(year, vacation_days);
    save_in_form(app, year, vacation_days)
}

/// v1.13.0 types 20 hours into every year that has a typed carryover.
fn type_hours_in_v1_13_0(dir: &Path) {
    edit_file(dir, "settings.json", |settings| {
        let years = settings["carryover"].as_object_mut().into_iter().flatten();
        for (_, entry) in years.filter(|(_, entry)| entry["is_user_defined"] == true) {
            entry["holiday_hours"] = 20.0.into();
        }
    });
}

/// 1 January 2021 or 1 March 2022, as the form and the card set it.
fn toggle_first_work_day(app: &mut EasyHarvest, who: Person) -> Task<Message> {
    let first = d(2021, 1, 1);
    let is_first = app.first_work_day(who) == Some(first);
    let other = if is_first { d(2022, 3, 1) } else { first };
    match who {
        Person::Own => {
            app.fill_profile_form();
            app.settings_form.first_work_day_input = other.swiss();
            app.update(Message::Settings(SettingsMsg::SaveProfile))
        }
        Person::Member(id) => app.set_member_first_work_day(id, Some(other)),
    }
}

/// A lost start day, another full-time week, "Recalculate All" or a late own booking in `year`.
fn rare_step(
    app: &mut EasyHarvest,
    dir: &Path,
    who: Person,
    step: usize,
    year: i32,
) -> Task<Message> {
    match step {
        22 if who == SAM => app.set_member_first_work_day(9, None),
        22 => {
            lose_the_start_day(dir);
            Task::none()
        }
        23 => {
            app.fill_profile_form();
            let is_full = is_same(app.settings.total_weekly_hours, 41.0);
            app.settings_form.weekly_hours_input = if is_full { "40" } else { "41" }.into();
            app.update(Message::Settings(SettingsMsg::SaveProfile))
        }
        24 => app.on_carryover_reset(who),
        _ => app.follow_own_booking(d(year, 6, 4)),
    }
}

/// One change, job, look or answer on one of the two computers, or a change that only
/// arrives in its file.
async fn one_step(
    dice: &mut Dice,
    dir: &Path,
    apps: &mut [EasyHarvest; 2],
    waiting: &mut Waiting,
    days: &mut TypedDays,
    url: &str,
) -> String {
    let (at, who) = (dice.roll(2), BOTH[dice.roll(2)]);
    let year = 2021 + i32::try_from(dice.roll(6)).unwrap();
    let step = dice.roll(27);
    let app = &mut apps[at];
    let task = match step {
        0 | 1 => {
            give(app, who, year, 5.0);
            app.start_carryover_job(who)
        }
        2 => {
            let lists = stored(app, who).extra_vacation.years;
            let ids: Vec<_> = lists.values().flatten().map(|entry| entry.id).collect();
            if !ids.is_empty() {
                let id = ids[dice.roll(ids.len())];
                change(app, who, |person| assert!(person.extra_vacation.remove(id)));
            }
            app.start_carryover_job(who)
        }
        3 => {
            change(app, who, |person| toggle_pensum(person, year));
            app.start_carryover_job(who)
        }
        4 | 5 => {
            toggle_adjustment(app, dir, who, year, true);
            app.start_carryover_job(who)
        }
        6 => {
            let tasks = match who {
                Person::Own => &app.settings.holiday_task_ids,
                Person::Member(id) => &app.team_settings.member(id).unwrap().holiday_task_ids,
            };
            set_tasks(app, dir, who, &toggled_tasks(tasks));
            app.start_carryover_job(who)
        }
        7 => {
            let mut history = easy_harvest_store::pensum_history::load(dir).0;
            toggle_pensum(entry_mut(&mut history, who).unwrap(), year);
            history.save(dir).unwrap();
            Task::none()
        }
        8 => {
            toggle_adjustment(app, dir, who, year, false);
            Task::none()
        }
        9 => {
            let toggle = |person: &mut serde_json::Value| {
                let tasks = serde_json::from_value::<Vec<i64>>(person["holiday_task_ids"].take());
                person["holiday_task_ids"] = toggled_tasks(&tasks.unwrap()).into();
            };
            match who {
                Person::Own => edit_file(dir, "settings.json", toggle),
                Person::Member(_) => edit_file(dir, "team_settings.json", |team| {
                    toggle(&mut team["members"][0]);
                }),
            }
            Task::none()
        }
        10 | 11 => app.follow_other_computers_on_page(),
        12 if who == Person::Own => toggle_typed(app, year.clamp(2021, 2025), days),
        12 => app.on_carryover_delete(who, year.clamp(2021, 2025)),
        13 => toggle_first_work_day(app, who),
        14 => {
            let vacation_days = [1.0, 2.5, 4.0][dice.roll(3)];
            type_days(app, year.clamp(2021, 2025), vacation_days, days)
        }
        // A calculated year is deleted here, which the other computer has just typed: that stays.
        15 if who == SAM && !is_typed(app, year.clamp(2021, 2025)) => {
            let year = year.clamp(2021, 2025);
            let typed = type_days(&mut apps[1 - at], year, 3.0, days);
            send_off(waiting, 1 - at, typed).await;
            apps[at].on_carryover_delete(Person::Own, year)
        }
        15 => {
            type_hours_in_v1_13_0(dir);
            days.clear();
            Task::none()
        }
        22..=25 => rare_step(app, dir, who, step, year),
        // Closed and started again: no answer is waited for any more.
        26 => {
            waiting.retain(|(of, _)| *of != at);
            *app = started(dir, url, app.now.date()).await;
            Task::none()
        }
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

/// Seeds that each end wrong, or never settle, without one of the comparisons in `pensum/due.rs`, a
/// rule for two computers in the merge, the look at the folder before a typed carryover is saved, or
/// the one after a deletion for what the other computer typed. Another first work day alone has no such
/// seed.
const CHAMBERS: [u64; 4] = [19, 32, 290, 595];

/// Whatever the order, both computers end with what a calculation from scratch gives, and keep it when
/// the start day is lost. The numbers of the test chambers are the seeds.
#[tokio::test]
async fn in_any_order_both_end_with_the_right_carryover() {
    let url = harvest();
    for chamber in CHAMBERS {
        let dir = tempfile::tempdir().unwrap();
        let mut apps = two_computers(dir.path(), &url).await;
        let mut dice = Dice(chamber.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let (mut waiting, mut log) = (Waiting::new(), Vec::new());
        let mut days = TypedDays::new();
        for _ in 0..20 {
            log.push(
                one_step(
                    &mut dice,
                    dir.path(),
                    &mut apps,
                    &mut waiting,
                    &mut days,
                    &url,
                )
                .await,
            );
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
        for (year, typed) in days {
            for app in &apps {
                let carried = app.year_inputs(Person::Own, year).unwrap().carried;
                assert_eq!(
                    carried.vacation_days, typed,
                    "chamber {chamber}, typed for {year}: {log:#?}"
                );
            }
        }
        let ends = apps.each_ref().map(|app| BOTH.map(|who| carried(app, who)));
        for who in BOTH {
            let reset = apps[0].on_carryover_reset(who);
            finish(&mut apps[0], reset).await;
        }
        let right = BOTH.map(|who| carried(&apps[0], who));
        lose_the_start_day(dir.path());
        for app in &mut apps {
            let look = app.follow_other_computers_on_page();
            finish(app, look).await;
        }
        let without_start = apps.each_ref().map(|app| BOTH.map(|who| carried(app, who)));
        for found in ends.into_iter().chain(without_start) {
            let mut pairs = found.iter().flatten().zip(right.iter().flatten());
            let is_right = pairs.all(|(a, b)| is_same(a.0, b.0) && is_same(a.1, b.1));
            assert!(
                is_right,
                "chamber {chamber}: {found:?} instead of {right:?}: {log:#?}"
            );
        }
    }
}
