//! Changes, looks and answers on two computers in a random order.

use super::adjusted::{adjustments, save_adjustments};
use super::extra_vacation::give;
use super::late_files::started;
use super::two_computers::{files, reduce, two_computers};
use super::typed::{delete, type_in_form};
use super::vacation_tasks::set_tasks;
use super::*;
use crate::app::AccountRequest;
use crate::app::pensum::PensumMsg;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::carryover::year_starts;
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::state::team::TeamSettings;
use easy_harvest_store::Tracked;
use std::sync::Mutex;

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

/// What was booked late, by user and year: one more hour on 4 June with each step.
type Late = Arc<Mutex<BTreeMap<(i64, i32), i32>>>;

/// The bookings of `user` in `year`: one hour too much and all days of vacation, and the late ones.
fn booked_by(late: &Late, user: i64, year: i32) -> Vec<String> {
    let mut entries = worked(&Pensum::constant(pct(100.0)), year, 1.0, 25);
    let hours = late.lock().unwrap().get(&(user, year)).copied();
    if let Some(hours) = hours {
        entries.push(booked_json(&format!("{year}-06-04"), hours.into(), 1));
    }
    entries
}

const fn user_of(who: Person) -> i64 {
    match who {
        Person::Own => 1,
        Person::Member(id) => id,
    }
}

/// What the test knows of a figure, from its own steps alone.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Noted {
    /// Typed in this version: the days and the hours of overtime.
    Typed(f64, f64),
    /// Typed in v1.13.0: the hours of vacation and those of overtime.
    TypedInHours(f64, f64),
    Imported(f64, f64),
}

/// The figures that each person has by the steps so far, in the order of [`BOTH`]. A year that is
/// not here has none, or it was deleted.
type Book = [BTreeMap<i32, Noted>; 2];

const fn place(who: Person) -> usize {
    match who {
        Person::Own => 0,
        Person::Member(_) => 1,
    }
}

/// A correction of 200 hours that is there is taken away, else one is entered.
fn toggled(store: &mut OvertimeAdjustmentStore, year: i32) {
    let mut years = store.years.clone().into_iter();
    if let Some((year, _)) = years.find(|(_, list)| !list.is_empty()) {
        store.adjustments_for_mut(year).clear();
    } else {
        store.add(d(year, 12, 31), 200.0, "The cake is a lie".into());
    }
}

fn toggle_adjustment(app: &mut EasyHarvest, dir: &Path, who: Person, year: i32) {
    toggled(adjustments(app, who), year);
    save_adjustments(app, dir, who);
}

/// On a third computer: here it arrives only in its file.
fn toggle_adjustment_in_file(dir: &Path, who: Person, year: i32) {
    match who {
        Person::Own => {
            let mut store = Tracked::<OvertimeAdjustmentStore>::load(dir).0;
            toggled(&mut store, year);
            store.save(dir).unwrap();
        }
        Person::Member(id) => {
            let mut team = Tracked::<TeamSettings>::load(dir).0;
            toggled(&mut team.member_mut(id).unwrap().overtime_adjustments, year);
            team.save(dir).unwrap();
        }
    }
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

/// The user types a figure into `year`, over what is there already.
fn type_figure(app: &mut EasyHarvest, year: i32, days: f64, hours: f64, book: &mut Book) {
    book[0].insert(year, Noted::Typed(days, hours));
    type_in_form(app, year, &days.to_string(), &hours.to_string());
}

/// The question before the figure of `year` is deleted.
fn ask_to_delete(app: &mut EasyHarvest, who: Person, year: i32) {
    let ask = PensumMsg::DeleteAsk(who, ListEntry::Carryover(year));
    drop(app.update(Message::Pensum(ask)));
}

/// The figure of `who` at `place` in the list is deleted; without one the user types one.
fn delete_figure(app: &mut EasyHarvest, who: Person, place_in_list: usize, book: &mut Book) {
    let years: Vec<_> = book[place(who)].keys().copied().collect();
    if years.is_empty() {
        return type_figure(
            app,
            2021 + i32::try_from(place_in_list).unwrap(),
            2.0,
            9.0,
            book,
        );
    }
    let year = years[place_in_list % years.len()];
    book[place(who)].remove(&year);
    ask_to_delete(app, who, year);
    delete(app, who, year);
}

/// The question about the figure of `year` is open on `at` while the other computer types another
/// one, with `hours` that no other figure has: that stays.
fn delete_what_the_other_types(
    apps: &mut [EasyHarvest; 2],
    at: usize,
    (year, hours): (i32, f64),
    book: &mut Book,
) {
    ask_to_delete(&mut apps[at], Person::Own, year);
    type_figure(&mut apps[1 - at], year, 3.0, hours, book);
    delete(&mut apps[at], Person::Own, year);
}

/// v1.13.0 types 21.3 hours of vacation into every year of the user that has a typed figure. No
/// number of days that is typed here has as many.
fn type_hours_in_v1_13_0(dir: &Path, book: &mut Book) {
    edit_file(dir, "settings.json", |settings| {
        let years = settings["carryover"].as_object_mut().into_iter().flatten();
        for (_, entry) in years.filter(|(_, entry)| entry["is_user_defined"] == true) {
            entry["holiday_hours"] = 21.3.into();
        }
    });
    for noted in book[0].values_mut() {
        if let Noted::Typed(_, hours) | Noted::TypedInHours(_, hours) = *noted {
            *noted = Noted::TypedInHours(21.3, hours);
        }
    }
}

/// A figure of Sam that is typed comes from v1.13.0: this version has no field for it.
fn type_for_sam_in_v1_13_0(dir: &Path, year: i32, book: &mut Book) {
    edit_file(dir, "team_settings.json", |team| {
        team["members"][0]["carryover"][year.to_string()] = serde_json::json!({
            "holiday_hours": 24.6, "overtime_hours": -5.5, "is_user_defined": true
        });
    });
    book[1].insert(year, Noted::TypedInHours(24.6, -5.5));
}

/// What "Recalculate All" removes, and what goes with a start day after 1 January.
fn forget_imported(book: &mut BTreeMap<i32, Noted>, is_gone: impl Fn(i32) -> bool) {
    book.retain(|&year, noted| !(matches!(noted, Noted::Imported(..)) && is_gone(year)));
}

/// v1.13.0 chooses the vacation tasks.
fn toggle_tasks_in_v1_13_0(dir: &Path, who: Person) {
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
}

/// 1 January 2021 or 1 March 2022, as the form and the card set it.
fn toggle_first_work_day(app: &mut EasyHarvest, who: Person, book: &mut Book) -> Task<Message> {
    let first = d(2021, 1, 1);
    let is_first = app.first_work_day(who) == Some(first);
    if is_first {
        forget_imported(&mut book[place(who)], |year| year == 2022);
    }
    let other = if is_first { d(2022, 3, 1) } else { first }.swiss();
    match who {
        Person::Own => {
            app.fill_profile_form();
            app.settings_form.first_work_day_input = other;
            app.update(Message::Settings(SettingsMsg::SaveProfile))
        }
        Person::Member(id) => {
            app.team.first_work_day_inputs.insert(id, other);
            app.update(Message::Team(TeamMsg::FirstWorkDaySave(id)))
        }
    }
}

fn toggle_weekly_hours(app: &mut EasyHarvest) -> Task<Message> {
    app.fill_profile_form();
    let is_full = is_same(app.settings.total_weekly_hours, 41.0);
    app.settings_form.weekly_hours_input = if is_full { "40" } else { "41" }.into();
    app.update(Message::Settings(SettingsMsg::SaveProfile))
}

/// Two computers, their folder and Harvest.
struct Chamber<'a> {
    dir: &'a Path,
    url: &'a str,
    late: &'a Late,
    apps: [EasyHarvest; 2],
    waiting: Waiting,
    book: Book,
    steps: i32,
}

/// One change, look or answer on one of the two computers, or a change that only arrives in its
/// file. Whoever changes a figure has opened the settings, which looks at the files.
async fn one_step(dice: &mut Dice, chamber: &mut Chamber<'_>) -> String {
    let Chamber {
        dir,
        url,
        late,
        apps,
        waiting,
        book,
        steps,
    } = chamber;
    *steps += 1;
    let dir: &Path = dir;
    let (at, who) = (dice.roll(2), BOTH[dice.roll(2)]);
    let year = 2021 + i32::try_from(dice.roll(5)).unwrap();
    let step = dice.roll(28);
    let app = &mut apps[at];
    if matches!(step, 11..=13 | 15 | 17) {
        drop(app.follow_other_computers_on_page());
    }
    let mut task = Task::none();
    match step {
        0 | 1 => give(app, who, year, 5.0),
        2 => {
            let lists = app.person_pensum(who).unwrap().extra_vacation.years.clone();
            let ids: Vec<_> = lists.values().flatten().map(|entry| entry.id).collect();
            if !ids.is_empty() {
                let id = ids[dice.roll(ids.len())];
                change(app, who, |person| assert!(person.extra_vacation.remove(id)));
            }
        }
        3 => change(app, who, |person| toggle_pensum(person, year)),
        4 | 5 => toggle_adjustment(app, dir, who, year),
        6 => {
            let tasks = match who {
                Person::Own => &app.settings.holiday_task_ids,
                Person::Member(id) => &app.team_settings.member(id).unwrap().holiday_task_ids,
            };
            let tasks = toggled_tasks(tasks);
            set_tasks(app, who, &tasks);
        }
        7 => {
            let mut history = easy_harvest_store::pensum_history::load(dir).0;
            toggle_pensum(entry_mut(&mut history, who).unwrap(), year);
            history.save(dir).unwrap();
        }
        8 => toggle_tasks_in_v1_13_0(dir, who),
        9 | 10 => task = app.follow_other_computers_on_page(),
        11 | 12 => delete_figure(app, who, dice.roll(5), book),
        13 => {
            let days = [1.0, 2.5, 4.0][dice.roll(3)];
            type_figure(app, year, days, [9.0, -3.25][dice.roll(2)], book);
        }
        14 if who == SAM => type_for_sam_in_v1_13_0(dir, year, book),
        14 => type_hours_in_v1_13_0(dir, book),
        15 => task = toggle_first_work_day(app, who, book),
        16 => task = toggle_weekly_hours(app),
        17 => {
            let first = app.first_work_day(who).unwrap().year();
            forget_imported(&mut book[place(who)], |year| year != first);
            app.on_carryover_reset(who);
        }
        // Booked late in Harvest, and both computers read the year again.
        18 | 20 => {
            let hours = &mut *late.lock().unwrap();
            *hours.entry((user_of(who), year)).or_default() += 1;
            for app in apps.iter_mut() {
                app.read_past_years_again(who);
            }
        }
        21 => toggle_adjustment_in_file(dir, who, year),
        22 | 23 => {
            delete_what_the_other_types(apps, at, (year, 100.0 + f64::from(*steps)), book);
        }
        // Closed and started again: no answer is waited for any more.
        19 => {
            waiting.retain(|(of, _)| *of != at);
            *app = started(dir, url, d(2025, 1, 15)).await;
        }
        _ if waiting.is_empty() => {}
        _ => {
            let (at, answer) = waiting.remove(dice.roll(waiting.len()));
            let task = apps[at].update(answer);
            send_off(waiting, at, task).await;
            return format!("{at} answer");
        }
    }
    send_off(waiting, at, task).await;
    let missing = apps[at].load_missing_years();
    send_off(waiting, at, missing).await;
    format!("{at} {who:?} {step} {year}")
}

/// The days and hours into 2021 to 2025.
type Starts = [(f64, f64); 5];

/// What the facts in the files give with everything that is booked.
async fn from_the_files(chamber: &Chamber<'_>) -> [Starts; 2] {
    let fresh = started(chamber.dir, chamber.url, d(2025, 1, 15)).await;
    BOTH.map(|who| {
        let years = 2021..=2025;
        let entries = years.flat_map(|year| booked_by(chamber.late, user_of(who), year));
        let entries: Vec<TimeEntry> = entries
            .map(|entry| serde_json::from_str(&entry).unwrap())
            .collect();
        let booked = BookedHours::by_year(&entries, 2021..=2025);
        let starts = fresh.with_facts(who, |facts| year_starts(facts, &booked, 2025));
        let starts = starts.unwrap();
        [2021, 2022, 2023, 2024, 2025].map(|year| {
            let start = starts.start_of(year).unwrap();
            (start.vacation_days, start.overtime_hours)
        })
    })
}

fn shown_on(app: &EasyHarvest) -> [Starts; 2] {
    BOTH.map(|who| [2021, 2022, 2023, 2024, 2025].map(|year| into(app, who, year)))
}

fn number(value: &serde_json::Value) -> f64 {
    value.as_f64().unwrap()
}

/// The figures of `who` as the files have them, read without the app: the typed ones of the settings
/// with their days in the history, and those that only the history has.
fn in_the_files(dir: &Path, who: Person) -> BTreeMap<i32, Noted> {
    let read = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join(name)).unwrap()).unwrap()
    };
    let history = read("pensum_history.json");
    let (old, person) = match who {
        Person::Own => (read("settings.json"), &history["own"]),
        Person::Member(_) => (
            read("team_settings.json")["members"][0].clone(),
            &history["members"]["9"],
        ),
    };
    let years = |of: &serde_json::Value| -> Vec<(i32, serde_json::Value)> {
        let years = of.as_object().into_iter().flatten();
        years
            .map(|(year, entry)| (year.parse().unwrap(), entry.clone()))
            .collect()
    };
    let mut found = BTreeMap::new();
    for (year, entry) in years(&person["carryover"]) {
        assert_eq!(entry["adopted"], true, "a stored result: {entry}");
        let days = number(&entry["vacation_days"]);
        let hours = number(&entry["overtime_hours"]);
        found.insert(year, Noted::Imported(days, hours));
    }
    for (year, entry) in years(&old["carryover"]) {
        if entry["is_user_defined"] != true {
            continue;
        }
        let (vacation, hours) = (
            number(&entry["holiday_hours"]),
            number(&entry["overtime_hours"]),
        );
        let days = &person["typed_vacation"][year.to_string()];
        let is_of_entry = days["holiday_hours"] == entry["holiday_hours"];
        let typed = if is_of_entry {
            Noted::Typed(number(&days["vacation_days"]), hours)
        } else {
            Noted::TypedInHours(vacation, hours)
        };
        found.insert(year, typed);
    }
    for (year, days) in years(&person["typed_vacation"]) {
        let hours = days["overtime_hours"].as_f64().unwrap_or(f64::NAN);
        let left = Noted::Typed(number(&days["vacation_days"]), hours);
        found.entry(year).or_insert(left);
    }
    found
}

/// `app` shows the figures of the `book`.
fn assert_noted(app: &EasyHarvest, book: &Book, what: &str) {
    for who in BOTH {
        for (&year, &noted) in &book[place(who)] {
            let (days, hours) = match noted {
                Noted::Typed(days, hours) | Noted::Imported(days, hours) => (days, hours),
                Noted::TypedInHours(vacation, hours) => {
                    let daily = app.work_hours(who).daily_hours(d(year, 1, 1));
                    (vacation / daily, hours)
                }
            };
            let found = into(app, who, year);
            let is_right = is_same(found.0, days) && is_same(found.1, hours);
            assert!(is_right, "{who:?} {year}: {found:?}, not {noted:?}, {what}");
        }
    }
}

/// Any numbers do: each is a sequence of its own.
const CHAMBERS: [u64; 6] = [4, 17, 19, 32, 290, 595];

/// Whatever the order, both computers show what the files give once each has looked at them, the
/// files have the figures that were typed, taken over and not deleted, and neither computer writes
/// any more. The numbers of the test chambers are the seeds.
#[tokio::test]
async fn in_any_order_both_show_what_the_files_give() {
    let late = Late::default();
    let (url, _) = stub({
        let late = Arc::clone(&late);
        move |request, _| {
            let user = asked(request).0;
            by_year(request, |year| booked_by(&late, user, year))
        }
    });
    for chamber in CHAMBERS {
        Box::pin(run_chamber(chamber, &url, &late)).await;
    }
}

/// Two computers of which the first one has taken over what an older version left, in two chambers
/// of three.
async fn chamber_of<'a>(seed: u64, dir: &'a Path, url: &'a str, late: &'a Late) -> Chamber<'a> {
    late.lock().unwrap().clear();
    let mut book = Book::default();
    // As the first start of both leaves it.
    easy_harvest_store::schema::write(dir).unwrap();
    let mut apps = two_computers(dir, url).await;
    if !seed.is_multiple_of(3) {
        for (who, into) in [(Person::Own, [2022, 2024]), (SAM, [2023, 2024])] {
            let figures = into.map(|year| (year, (4.0, f64::from(year - 1980))));
            take_over(&mut apps[0], who, &figures);
            for (year, (days, hours)) in figures {
                book[place(who)].insert(year, Noted::Imported(days, hours));
            }
        }
    }
    Chamber {
        dir,
        url,
        late,
        apps,
        waiting: Waiting::new(),
        book,
        steps: 0,
    }
}

async fn run_chamber(seed: u64, url: &str, late: &Late) {
    let dir = tempfile::tempdir().unwrap();
    let mut chamber = chamber_of(seed, dir.path(), url, late).await;
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut log = Vec::new();
    for _ in 0..30 {
        log.push(one_step(&mut dice, &mut chamber).await);
    }
    while !chamber.waiting.is_empty() {
        let (at, answer) = chamber.waiting.remove(0);
        let task = chamber.apps[at].update(answer);
        send_off(&mut chamber.waiting, at, task).await;
    }
    for app in &mut chamber.apps {
        // The helpers drop what a change asks for: its answer never comes.
        for who in BOTH {
            let request = AccountRequest::PastYears(who);
            app.account_requests.reads.stop(request);
        }
        look(app).await;
    }
    let settled = files(dir.path());
    let what = format!("chamber {seed}: {log:?}");
    for who in BOTH {
        let found = in_the_files(dir.path(), who);
        assert_eq!(found, chamber.book[place(who)], "{who:?}, {what}");
    }
    let right = from_the_files(&chamber).await;
    for app in &mut chamber.apps {
        for _ in 0..2 {
            let shown = shown_on(app);
            let mut pairs = shown.iter().flatten().zip(right.iter().flatten());
            let is_right = pairs.all(|(a, b)| is_same(a.0, b.0) && is_same(a.1, b.1));
            assert!(is_right, "{shown:?} instead of {right:?}: {what}");
            assert_noted(app, &chamber.book, &what);
            look(app).await;
        }
    }
    assert_eq!(files(dir.path()), settled, "{what}");
}
