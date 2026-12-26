//! Changes, looks and answers on two computers in a random order.

use super::adjusted::{adjustments, save_adjustments};
use super::extra_vacation::give;
use super::late_files::started;
use super::two_computers::{files, reduce, two_computers};
use super::typed::{delete, type_in_form};
use super::vacation_tasks::set_tasks;
use super::*;
use crate::app::AccountRequest;
use crate::app::older_version::tests::v1_13_0::{OldVersion, typed};
use crate::app::pensum::PensumMsg;
use easy_harvest_core::booked::BookedHours;
use easy_harvest_core::carryover::year_starts;
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::state::employment::Employments;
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

#[derive(Debug, Clone, Copy, PartialEq)]
enum Vacation {
    Days(f64),
    Hours(f64),
}

/// A figure: its vacation and the hours of overtime.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Noted {
    Typed(Vacation, f64),
    Imported(Vacation, f64),
}

/// The facts of a person by the steps so far alone, as `employment.json` has to have them.
#[derive(Debug, Clone, Default, PartialEq)]
struct Page {
    first_work_day: String,
    /// The share in percent, and the changes by day.
    initial: f64,
    changes: BTreeMap<String, f64>,
    /// The days per year, and the changes by year.
    days: u64,
    days_from: BTreeMap<i32, u64>,
    /// How many entries of extra days each year has: all have 5.
    extra: BTreeMap<i32, usize>,
    /// A year that is not here has none, or it was deleted.
    figures: BTreeMap<i32, Noted>,
}

impl Page {
    /// 80 % from July on, or without the changes that `known` has when it has some.
    fn toggle_pensum(&mut self, known: &Employment, year: i32) {
        if known.pensum.changes.is_empty() {
            self.changes
                .insert(d(year.min(2024), 7, 1).to_string(), 80.0);
        }
        for day in known.pensum.changes.keys() {
            self.changes.remove(&day.to_string());
        }
    }

    fn days_now(&self) -> u64 {
        *self.days_from.values().next_back().unwrap_or(&self.days)
    }

    /// Everybody has worked for years, so other days count from this year on.
    fn enter_days(&mut self, days: u64) {
        if self.days_now() != days {
            self.days_from.clear();
            if self.days != days {
                self.days_from.insert(2025, days);
            }
        }
    }
}

/// What each person has, in the order of [`BOTH`].
type Book = [Page; 2];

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

fn toggle_pensum(person: &mut Employment, year: i32) {
    if person.pensum.changes.is_empty() {
        reduce(person, year.min(2024));
    } else {
        person.pensum.changes.clear();
    }
}

/// The user types a figure into `year`, over what is there already.
fn type_figure(app: &mut EasyHarvest, year: i32, days: f64, hours: f64, book: &mut Book) {
    let noted = Noted::Typed(Vacation::Days(days), hours);
    book[0].figures.insert(year, noted);
    type_in_form(app, year, &days.to_string(), &hours.to_string());
}

/// A figure of `who` that no form enters: of a member, or in hours as an older version had them.
fn put_figure(app: &mut EasyHarvest, (who, year): (Person, i32), noted: Noted, book: &mut Book) {
    let (Noted::Typed(vacation, overtime_hours) | Noted::Imported(vacation, overtime_hours)) =
        noted;
    let figure = Figure {
        origin: match noted {
            Noted::Typed(..) => FigureOrigin::Typed,
            Noted::Imported(..) => FigureOrigin::Imported,
        },
        vacation: match vacation {
            Vacation::Days(days) => CarriedVacation::Days(days),
            Vacation::Hours(hours) => CarriedVacation::Hours(hours),
        },
        overtime_hours,
    };
    let saved = app.change_facts(who, |known| {
        known.figures.insert(year, figure);
    });
    saved.unwrap();
    book[place(who)].figures.insert(year, noted);
}

/// 27 days a year from now on, or 25 again. For the user it is the form that says so.
fn toggle_days(app: &mut EasyHarvest, who: Person, book: &mut Book) -> Task<Message> {
    let page = &mut book[place(who)];
    let days = |known: u32| if known == 25 { 27 } else { 25 };
    match who {
        Person::Own => {
            app.fill_profile_form();
            let known = &app.facts_of(who).unwrap().vacation_days_per_year;
            let days = days(known.of_year(2025));
            page.enter_days(days.into());
            app.settings_form.holidays_input = days.to_string();
            app.update(Message::Settings(SettingsMsg::SaveProfile))
        }
        Person::Member(_) => {
            let saved = app.change_facts(who, |known| {
                let first = known.first_work_day.map(Date::year);
                let known = &mut known.vacation_days_per_year;
                let days = days(known.of_year(2025));
                page.enter_days(days.into());
                known.enter(2025, days, first);
            });
            saved.unwrap();
            Task::none()
        }
    }
}

/// Sam leaves the team and joins it again: they start anew.
fn remove_and_add(app: &mut EasyHarvest, book: &mut Book) {
    let Person::Member(id) = SAM else {
        panic!("{SAM:?}");
    };
    app.team.add_form.id_input = id.to_string();
    app.team.add_form.name_input = "Sam".into();
    for msg in [
        TeamMsg::RemoveMember(id),
        TeamMsg::AddMember,
        TeamMsg::FirstWorkDayInputChanged(id, "01.01.2021".into()),
        TeamMsg::FirstWorkDaySave(id),
    ] {
        drop(app.update(Message::Team(msg)));
    }
    assert_eq!(app.team.add_form.error, None);
    book[1] = Page {
        first_work_day: "2021-01-01".into(),
        initial: 100.0,
        days: book[0].days_now(),
        ..Page::default()
    };
}

/// For a moment the file is not there or cannot be read: a look changes nothing, and nothing is
/// saved over it.
fn without_the_file(apps: &mut [EasyHarvest; 2], dir: &Path, is_locked: bool) {
    let (file, away) = (dir.join("employment.json"), dir.join("away"));
    std::fs::rename(&file, &away).unwrap();
    if is_locked {
        std::fs::create_dir(&file).unwrap();
    }
    for app in apps {
        drop(app.follow_other_computers_on_page());
        for who in BOTH {
            let saved = app.change_facts(who, |known| reduce(known, 2025));
            assert!(saved.is_err());
        }
        drop(app.follow_other_computers_on_page());
    }
    if is_locked {
        std::fs::remove_dir(&file).unwrap();
    }
    assert!(!file.exists());
    std::fs::rename(away, file).unwrap();
}

/// The question before the figure of `year` is deleted.
fn ask_to_delete(app: &mut EasyHarvest, who: Person, year: i32) {
    let ask = PensumMsg::DeleteAsk(who, ListEntry::Carryover(year));
    drop(app.update(Message::Pensum(ask)));
}

/// The first work day of `who` in the file.
fn start_in_file(dir: &Path, who: Person) -> Date {
    let facts = easy_harvest_store::employment::load(dir).0;
    entry_of(&facts, who).first_work_day.unwrap()
}

fn entry_of(facts: &Employments, who: Person) -> &Employment {
    match who {
        Person::Own => facts.own.as_ref().unwrap(),
        Person::Member(id) => &facts.members[&id],
    }
}

/// The figure of `who` at `place` in the list on the page is deleted; without one the user types
/// one. What another computer has typed over it since the last look stays.
fn delete_figure(
    (app, dir): (&mut EasyHarvest, &Path),
    who: Person,
    place_in_list: usize,
    book: &mut Book,
) {
    let shown = app.facts_of(who).unwrap().figures.clone();
    if shown.is_empty() {
        let year = 2021 + i32::try_from(place_in_list).unwrap();
        return type_figure(app, year, 2.0, 9.0, book);
    }
    let (year, figure) = shown.iter().nth(place_in_list % shown.len()).unwrap();
    let facts = easy_harvest_store::employment::load(dir).0;
    if entry_of(&facts, who).figures.get(year) == Some(figure) {
        book[place(who)].figures.remove(year);
    }
    ask_to_delete(app, who, *year);
    delete(app, who, *year);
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

/// What "Recalculate All" removes, and what goes with a start day after 1 January.
fn forget_imported(page: &mut Page, is_gone: impl Fn(i32) -> bool) {
    page.figures
        .retain(|&year, noted| !(matches!(noted, Noted::Imported(..)) && is_gone(year)));
}

/// The user of a v1.13.0 that is still open changes everything it knows of `who`, also what holds no
/// fact any more, and it saves both files as it has them in memory. The start day is lost or another
/// one.
fn change_in_v1_13_0(old: &mut OldVersion, who: Person, year: i32) {
    let person = match who {
        Person::Own => &mut old.settings,
        Person::Member(_) => &mut old.members[0],
    };
    let tasks = serde_json::from_value::<Vec<i64>>(person["holiday_task_ids"].take());
    person["holiday_task_ids"] = toggled_tasks(&tasks.unwrap()).into();
    person["work_percentage"] = 0.3.into();
    person["total_holiday_days_per_year"] = 11.into();
    person["first_work_day"] = if year % 2 == 0 {
        serde_json::Value::Null
    } else {
        format!("{year}-05-01").into()
    };
    person["carryover"] = serde_json::json!({ year.to_string(): typed(24.6, -5.5) });
    old.save_settings();
    old.save_team();
}

/// 1 January 2021 or 1 March 2022, as the form and the card set it.
fn toggle_first_work_day(
    (app, dir): (&mut EasyHarvest, &Path),
    who: Person,
    book: &mut Book,
) -> Task<Message> {
    let [first, march] = [d(2021, 1, 1), d(2022, 3, 1)];
    let is_first = app.first_work_day(who) == Some(first);
    let other = if is_first { march } else { first };
    if other == march && start_in_file(dir, who) != march {
        forget_imported(&mut book[place(who)], |year| year == 2022);
    }
    book[place(who)].first_work_day = other.to_string();
    let other = other.swiss();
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
    /// Open on a third computer.
    old: OldVersion,
    waiting: Waiting,
    book: Book,
    steps: i32,
}

/// Deletes one entry of the extra days. Another computer can have deleted it.
fn take_back((app, dir): (&mut EasyHarvest, &Path), who: Person, dice: &mut Dice, book: &mut Book) {
    let lists = app.facts_of(who).unwrap().extra_vacation.years.clone();
    let ids: Vec<_> = lists.values().flatten().map(|entry| entry.id).collect();
    if ids.is_empty() {
        return;
    }
    let id = ids[dice.roll(ids.len())];
    forget_extra(&mut book[place(who)], dir, who, id);
    change(app, who, |person| {
        person.extra_vacation.remove(id);
    });
}

/// "Recalculate All".
fn recalculate((app, dir): (&mut EasyHarvest, &Path), who: Person, book: &mut Book) {
    let first = start_in_file(dir, who).year();
    let page = &mut book[place(who)];
    forget_imported(page, |year| year != first);
    page.days = page.days_now();
    page.days_from.clear();
    app.on_carryover_reset(who);
}

/// A figure as v1.13.0 left it.
fn in_hours(dice: &mut Dice, overtime: f64) -> Noted {
    let vacation = Vacation::Hours([16.4, 4.1][dice.roll(2)]);
    if dice.roll(2) == 0 {
        Noted::Typed(vacation, overtime)
    } else {
        Noted::Imported(vacation, overtime)
    }
}

/// One change, look or answer on one of the two computers, or a change that only arrives in its
/// file.
async fn one_step(dice: &mut Dice, chamber: &mut Chamber<'_>) -> String {
    let Chamber {
        dir,
        url,
        late,
        apps,
        old,
        waiting,
        book,
        steps,
    } = chamber;
    *steps += 1;
    let dir: &Path = dir;
    let (at, who) = (dice.roll(2), BOTH[dice.roll(2)]);
    let year = 2021 + i32::try_from(dice.roll(5)).unwrap();
    let step = dice.roll(36);
    let app = &mut apps[at];
    let mut task = Task::none();
    match step {
        0 | 1 => {
            *book[place(who)].extra.entry(year).or_default() += 1;
            give(app, who, year, 5.0);
        }
        2 => take_back((app, dir), who, dice, book),
        3 => {
            change(app, who, |person| {
                book[place(who)].toggle_pensum(person, year);
                toggle_pensum(person, year);
            });
        }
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
            let mut facts = easy_harvest_store::employment::load(dir).0;
            let known = entry_mut(&mut facts, who).unwrap();
            book[place(who)].toggle_pensum(known, year);
            toggle_pensum(known, year);
            facts.save(dir).unwrap();
        }
        // v1.13.0 reads the files only when it starts.
        8 => *old = OldVersion::start(dir),
        9 | 10 => task = app.follow_other_computers_on_page(),
        11 | 12 => delete_figure((app, dir), who, dice.roll(5), book),
        13 => {
            let days = [1.0, 2.5, 4.0][dice.roll(3)];
            type_figure(app, year, days, [9.0, -3.25][dice.roll(2)], book);
        }
        14 => change_in_v1_13_0(old, who, year),
        15 => task = toggle_first_work_day((app, dir), who, book),
        16 => task = toggle_weekly_hours(app),
        17 => recalculate((app, dir), who, book),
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
        24 => {
            let noted = Noted::Typed(Vacation::Days(2.0), f64::from(300 + *steps));
            put_figure(app, (SAM, year), noted, book);
        }
        25 => {
            let noted = in_hours(dice, f64::from(400 + *steps));
            put_figure(app, (who, year), noted, book);
        }
        26 | 27 => task = toggle_days(app, who, book),
        28 => remove_and_add(app, book),
        29 => without_the_file(apps, dir, year % 2 == 0),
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

/// One of the entries with extra days goes, unless another computer has deleted it already.
fn forget_extra(page: &mut Page, dir: &Path, who: Person, id: u64) {
    let person = raw(dir, who);
    let years = person["extra_vacation"]["years"].as_object();
    for (year, list) in years.into_iter().flatten() {
        let mut list = list.as_array().unwrap().iter();
        if list.any(|entry| entry["id"] == id) {
            *page.extra.get_mut(&year.parse().unwrap()).unwrap() -= 1;
        }
    }
    page.extra.retain(|_, entries| *entries > 0);
}

/// `who` in `employment.json`, read without the app.
fn raw(dir: &Path, who: Person) -> serde_json::Value {
    let file = std::fs::read(dir.join("employment.json")).unwrap();
    let mut facts: serde_json::Value = serde_json::from_slice(&file).unwrap();
    match who {
        Person::Own => facts["own"].take(),
        Person::Member(id) => facts["members"][id.to_string()].take(),
    }
}

fn noted(figure: &serde_json::Value) -> Noted {
    let vacation = match (figure.get("vacation_days"), figure.get("vacation_hours")) {
        // Hours of an older version stay as unrounded days when their days are typed as shown.
        (Some(days), None) => Vacation::Days((number(days) * 1e6).round() / 1e6),
        (None, Some(hours)) => Vacation::Hours(number(hours)),
        _ => panic!("{figure}"),
    };
    let overtime = number(&figure["overtime_hours"]);
    match figure["origin"].as_str() {
        Some("typed") => Noted::Typed(vacation, overtime),
        Some("imported") => Noted::Imported(vacation, overtime),
        _ => panic!("{figure}"),
    }
}

/// `values` by year, none when the field is left out.
fn by_years<T>(
    values: &serde_json::Value,
    read: impl Fn(&serde_json::Value) -> T,
) -> BTreeMap<i32, T> {
    let values = values.as_object().into_iter().flatten();
    let values = values.map(|(year, value)| (year.parse().unwrap(), read(value)));
    values.collect()
}

fn percent_in(value: &serde_json::Value) -> f64 {
    (number(value) * 100.0).round()
}

fn in_the_file(dir: &Path, who: Person) -> Page {
    let person = raw(dir, who);
    let (pensum, days) = (&person["pensum"], &person["vacation_days_per_year"]);
    let changes = pensum["changes"].as_object().unwrap().iter();
    let changes = changes.map(|(day, change)| (day.clone(), percent_in(&change["percentage"])));
    let mut extra = by_years(&person["extra_vacation"]["years"], |list| {
        let list = list.as_array().unwrap();
        assert!(list.iter().all(|entry| entry["days"] == 5.0), "{list:?}");
        list.len()
    });
    extra.retain(|_, entries| *entries > 0);
    Page {
        first_work_day: person["first_work_day"].as_str().unwrap().into(),
        initial: percent_in(&pensum["initial"]),
        changes: changes.collect(),
        days: days["initial"].as_u64().unwrap(),
        days_from: by_years(&days["changes"], |change| change["days"].as_u64().unwrap()),
        extra,
        figures: by_years(&person["figures"], noted),
    }
}

/// `app` shows the figures of the `book`. What days those in hours are is for the tests of the
/// calculation.
fn assert_noted(app: &EasyHarvest, book: &Book, what: &str) {
    for who in BOTH {
        for (&year, &noted) in &book[place(who)].figures {
            let (Noted::Typed(vacation, overtime) | Noted::Imported(vacation, overtime)) = noted;
            let found = into(app, who, year);
            let is_right = is_same(found.1, overtime)
                && match vacation {
                    Vacation::Days(days) => is_same(found.0, days),
                    Vacation::Hours(_) => true,
                };
            assert!(is_right, "{who:?} {year}: {found:?}, not {noted:?}, {what}");
        }
    }
}

/// Any numbers do: each is a sequence of its own.
const CHAMBERS: [u64; 7] = [4, 17, 19, 32, 290, 595, 1093];

/// Whatever the order, both computers show what the files give once each has looked at them, the
/// files have the facts that the steps have entered and nothing else, and neither computer writes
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
    let mut apps = two_computers(dir, url).await;
    let mut book = BOTH.map(|who| in_the_file(dir, who));
    if !seed.is_multiple_of(3) {
        for (who, into) in [(Person::Own, [2022, 2024]), (SAM, [2023, 2024])] {
            let figures = into.map(|year| (year, (4.0, f64::from(year - 1980))));
            take_over(&mut apps[0], who, &figures);
            for (year, (days, hours)) in figures {
                let noted = Noted::Imported(Vacation::Days(days), hours);
                book[place(who)].figures.insert(year, noted);
            }
        }
    }
    Chamber {
        dir,
        url,
        late,
        apps,
        old: OldVersion::start(dir),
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
        let found = in_the_file(dir.path(), who);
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
