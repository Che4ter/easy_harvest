use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;

use super::folder::texts;
use super::*;
use crate::app::connect::Hosts;
use crate::app::connect::tests::{MESA, SCIENCE, TOKEN, accounts, chell, has, nothing};
use crate::app::drawn::{BETWEEN, all, click, draw, drawn_on, enter_in, fields, place};
use crate::app::harvest_stub::{
    self, Log, NO_ANSWER, booked_json, client, entry_json, entry_list, finish, run, stub,
};
use crate::app::leaving::tests::download;
use crate::app::pensum::tests::{d, old_folder};
use crate::app::startup::{load_token, setup_start};
use crate::app::tests::known::own_in;
use crate::app::{
    Clock, ConnectMsg, HarvestClient, NavMsg, PensumMsg, Person, SettingsMsg, TeamMsg,
    UnsubmittedMsg, load_start,
};
use easy_harvest_core::holidays::swiss_public_holidays;
use easy_harvest_core::pensum::{Pensum, Percentage, WorkHours};
use easy_harvest_core::state::employment::FigureOrigin;
use easy_harvest_core::state::settings::Settings;
use easy_harvest_core::time::{Date, Time, Timestamp, Zone};
use easy_harvest_store::settings as settings_file;
use easy_harvest_store::token::fake::MemoryStore;

mod balance;
mod change_links;
mod figures;
mod folder_page;
mod gallery;
mod last_page;
mod newer_folder;
mod notices;
mod other_account;
mod people;
mod question;
mod second_computer;
mod stored_token;
mod two_files;
mod work_page;

/// The width of the card of the setup.
pub(in crate::app) const CARD: f32 = 460.0;

/// The page with the values after a log in, with everything answered that has no usual value. An
/// app without a client gets one that reaches nothing.
pub(in crate::app) fn open_work(app: &mut EasyHarvest) {
    if app.client.is_none() {
        app.client = Some(client("http://127.0.0.1:9"));
    }
    app.page = Page::Settings;
    app.open_work_page();
    // Who has none is asked for it on the page after this one.
    let day = d(2025, 1, 1);
    if app.has_no_own_pensum() {
        app.settings.old_first_work_day.get_or_insert(day);
    } else if app.has_usable_facts() {
        app.own_mut().first_work_day.get_or_insert(day);
    }
    app.setup.task = TaskChoice::NotInTheList;
}

/// [`open_work`] with the fields open.
pub(in crate::app) fn open_work_fields(app: &mut EasyHarvest) {
    open_work(app);
    app.open_work_fields();
    app.setup.task = TaskChoice::NotInTheList;
}

type Reply = (u16, String);

/// The answer with tasks of Chell: ID and name of each, in the project "Absences".
fn tasks(tasks: &[(i64, &str)]) -> Reply {
    projects(&[("Absences", tasks)])
}

fn projects(projects: &[(&str, &[(i64, &str)])]) -> Reply {
    let list = (1..).zip(projects).map(|(id, (name, tasks))| {
        let tasks = tasks.iter().map(|(id, name)| {
            serde_json::json!({"id": id, "task": {"id": id, "name": name}, "is_active": true, "billable": false})
        });
        serde_json::json!({
            "id": id,
            "project": {"id": id, "name": name, "code": null},
            "client": {"id": 1, "name": "Aperture Science"},
            "is_active": true,
            "task_assignments": tasks.collect::<Vec<_>>(),
        })
    });
    let list: Vec<_> = list.collect();
    let answer = serde_json::json!({"project_assignments": list, "total_pages": 1});
    (200, answer.to_string())
}

/// What Chell has booked, by day; or the status Harvest answers with.
type Bookings = Arc<Mutex<Result<Vec<(Date, String)>, u16>>>;

const VACATION: i64 = 7;

/// `percent` of `weekly` hours.
fn hours(weekly: f64, percent: f64) -> WorkHours {
    WorkHours {
        weekly,
        pensum: Pensum::constant(Percentage::new(percent / 100.0).unwrap()),
    }
}

/// Exactly the hours expected of somebody with `hours` from `start` to `end`. The first `days_off`
/// whole days are vacation.
fn booked(hours: &WorkHours, start: Date, end: Date, days_off: usize) -> Vec<(Date, String)> {
    let mut left = days_off;
    let days = std::iter::successors(Some(start), |day| day.add_days(1));
    let days = days.take_while(|day| *day <= end);
    days.filter_map(|day| {
        let target = hours.target(day, &swiss_public_holidays(day.year()));
        let is_whole = target > 0.0 && (target - hours.daily_hours(day)).abs() < 1e-9;
        let task = if is_whole && left > 0 { VACATION } else { 1 };
        left -= usize::from(task == VACATION);
        (target > 0.0).then(|| (day, booked_json(&day.iso(), target, task)))
    })
    .collect()
}

/// A computer of Chell with its own pointer file and credential store.
pub(in crate::app) struct Computer {
    pub(in crate::app) root: tempfile::TempDir,
    store: MemoryStore,
    url: String,
    log: Log,
    day: Date,
    bookings: Bookings,
    /// Whose token it is.
    user: Arc<Mutex<Reply>>,
}

impl Computer {
    pub(in crate::app) fn new() -> Self {
        Self::with(
            vec![accounts(&[SCIENCE])],
            vec![tasks(&[(1, "Testing"), (7, "Vacation")])],
        )
    }

    /// Harvest gives these answers for the accounts and for the tasks one after the other, and
    /// the last one from then on.
    fn with(lookups: Vec<Reply>, tasks: Vec<Reply>) -> Self {
        let asked = std::sync::Mutex::new([0, 0]);
        let next = move |which: usize, answers: &[Reply]| {
            let mut asked = asked.lock().unwrap();
            let n: usize = asked[which];
            asked[which] += 1;
            answers[n.min(answers.len() - 1)].clone()
        };
        let bookings = Bookings::new(Mutex::new(Ok(Vec::new())));
        let known = Arc::clone(&bookings);
        let user = Arc::new(Mutex::new(chell()));
        let me = Arc::clone(&user);
        let (url, log) = stub(move |request, _| match request.path.as_str() {
            // The running timer and the days without a submission are asked for without a start.
            path if path.starts_with("/time_entries") && !path.contains("from=") => nothing(),
            path if path.starts_with("/time_entries") => match &*known.lock().unwrap() {
                Ok(entries) => {
                    let day_of = |name: &str| {
                        let mut parts = path.split(['?', '&']);
                        Date::parse_iso(parts.find_map(|part| part.strip_prefix(name)).unwrap())
                    };
                    let (from, to) = (day_of("from=").unwrap(), day_of("to=").unwrap());
                    let entries = entries.iter().filter(|(day, _)| (from..=to).contains(day));
                    entry_list(&entries.map(|(_, entry)| entry.clone()).collect::<Vec<_>>())
                }
                Err(status) => (*status, String::new()),
            },
            "/accounts" => next(0, &lookups),
            "/users/me" => me.lock().unwrap().clone(),
            path if path.starts_with("/users/me/project_assignments") => next(1, &tasks),
            _ => nothing(),
        });
        Self {
            root: tempfile::tempdir().unwrap(),
            store: MemoryStore::default(),
            url,
            log,
            day: d(2026, 12, 23),
            bookings,
            user,
        }
    }

    fn book(&self, entries: Vec<(Date, String)>) {
        *self.bookings.lock().unwrap() = Ok(entries);
    }

    /// The years whose bookings were asked for.
    fn years_asked(&self) -> Vec<i32> {
        let requests = self.log.all().into_iter();
        let entries = requests.filter(|request| {
            request.path.starts_with("/time_entries") && request.path.contains("from=")
        });
        entries
            .flat_map(|request| harvest_stub::asked(&request).1)
            .collect()
    }

    pub(in crate::app) fn connected(self) -> Self {
        Self {
            store: MemoryStore::with_token(TOKEN),
            ..self
        }
    }

    /// The app right after a start with the data folder `dir`, before anything is asked for.
    /// `is_chosen` is whether the pointer names it.
    pub(in crate::app) fn begin(&self, dir: &Path, is_chosen: bool) -> EasyHarvest {
        let bootstrap = BootstrapConfig {
            data_dir: dir.to_path_buf(),
        };
        let zone = Zone::utc();
        let noon = Time::new(12, 0, 0).unwrap();
        let at = zone.instant(self.day, noon, None).unwrap();
        let (stores, start) = load_start(&bootstrap, None, (at, &zone), false, is_chosen);
        let loaded = load_token(&self.store, dir, &start);
        // It reads the stores of a folder, which has to be another one.
        let mut app = EasyHarvest::test_instance(&self.root.path().join("elsewhere"));
        app.clock = Clock::Fixed(at);
        app.now_stamp = at;
        app.now = zone.local(at);
        app.use_stores(stores);
        app.connect = crate::app::ConnectForm::new(&app.settings.account_id);
        app.off_thread.credentials = std::sync::Arc::new(self.store.clone());
        app.hosts = Hosts::Stub(self.url.clone());
        app.setup.pointer = self.root.path().join("config").join("bootstrap.json");
        app.window.visible = true;
        app.begin(start, loaded);
        if app.client.is_some() {
            let account = app.settings.account_id.clone();
            let token = ApiToken::new(TOKEN);
            app.client = HarvestClient::for_stub(&token, &account, &self.url).ok();
        }
        app
    }

    /// The app after a start, with everything that follows from it.
    pub(in crate::app) async fn start(&self, dir: &Path, is_chosen: bool) -> EasyHarvest {
        let mut app = self.begin(dir, is_chosen);
        if app.is_setup_open() {
            let task = app.resume_setup();
            finish(&mut app, task).await;
        }
        app
    }

    fn pointer(&self) -> Option<String> {
        std::fs::read_to_string(self.root.path().join("config").join("bootstrap.json")).ok()
    }

    /// The setup of somebody new up to the page with the values, in the folder `dir`.
    pub(in crate::app) async fn at_work(&self, dir: &Path) -> EasyHarvest {
        let mut app = self.start(&self.root.path().join("default"), false).await;
        choose(&mut app, dir).await;
        connect(&mut app).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work), "{:?}", app.setup);
        app
    }
}

pub(in crate::app) async fn send(app: &mut EasyHarvest, msg: SetupMsg) {
    run(app, Message::Setup(msg)).await;
}

/// Enters the folder on the first page and goes on.
async fn choose(app: &mut EasyHarvest, dir: &Path) {
    let typed = SettingsMsg::DataDirChanged(dir.display().to_string());
    run(app, Message::Settings(typed)).await;
    send(app, SetupMsg::Next).await;
}

async fn connect(app: &mut EasyHarvest) {
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
    connect_with(app).await;
    assert_eq!(app.connect.error, None);
}

/// Goes on with a folder that has files but no settings.
async fn choose_anew(app: &mut EasyHarvest, dir: &Path) {
    choose(app, dir).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    send(app, SetupMsg::SetUpAnew).await;
}

/// Enters the token and presses the button.
async fn connect_with(app: &mut EasyHarvest) {
    let token = ConnectMsg::TokenChanged(ApiToken::new(TOKEN));
    for msg in [token, ConnectMsg::Submit] {
        run(app, Message::Connect(msg)).await;
    }
}

/// Somebody who started before the year of the page, with these figures left.
async fn say_before(app: &mut EasyHarvest, overtime: &str, vacation: &str) {
    for msg in [
        SetupMsg::Since(Since::Before),
        SetupMsg::OvertimeChanged(overtime.into()),
        SetupMsg::VacationChanged(vacation.into()),
        SetupMsg::Next,
    ] {
        send(app, msg).await;
    }
}

/// Confirms the values, counts from `day` with nothing brought along, and ends the setup.
pub(in crate::app) async fn finish_from(app: &mut EasyHarvest, day: &str) {
    for msg in [
        SetupMsg::FitsMe,
        SetupMsg::Since(Since::ThisYear),
        SetupMsg::StartDayChanged(day.into()),
        SetupMsg::Next,
        SetupMsg::Finish,
    ] {
        send(app, msg).await;
    }
}

/// The texts of the whole page.
async fn page(app: &EasyHarvest) -> Vec<String> {
    let view = app.view(iced::window::Id::unique());
    let texts = drawn_on(view, iced::Size::new(520.0, 1600.0)).await.0;
    texts.into_iter().map(|(text, _)| text).collect()
}

async fn assert_shown(app: &EasyHarvest, text: &str) {
    let texts = page(app).await;
    assert!(has(&texts, text), "{text}: {texts:?}");
}

async fn assert_not_shown(app: &EasyHarvest, text: &str) {
    let texts = page(app).await;
    assert!(!has(&texts, text), "{text}: {texts:?}");
}

/// Every file below `dir` with its bytes; the names have `/` on every system.
fn files(dir: &Path) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(dir).unwrap().display();
                let name = name.to_string().replace(std::path::MAIN_SEPARATOR, "/");
                found.insert(name, std::fs::read_to_string(&path).unwrap());
            }
        }
    }
    found
}

/// 60 % from March 2027, as another computer writes it into the facts. Returns the whole file.
fn plan_60_percent(dir: &Path) -> serde_json::Value {
    let file = dir.join("employment.json");
    let text = std::fs::read_to_string(&file).unwrap();
    let mut history: serde_json::Value = serde_json::from_str(&text).unwrap();
    history["own"]["pensum"]["changes"]["2027-03-01"] = serde_json::json!({ "percentage": 0.6 });
    std::fs::write(file, history.to_string()).unwrap();
    history
}

const TABS: [&str; 7] = [
    "Day", "Vacation", "Overtime", "Billable", "Projects", "Bookings", "Settings",
];

async fn assert_tabs(app: &EasyHarvest, are_there: bool) {
    let texts = page(app).await;
    for tab in TABS {
        assert_eq!(has(&texts, tab), are_there, "{tab}: {texts:?}");
    }
}

fn step(app: &EasyHarvest) -> (Option<SetupStep>, SetupReason) {
    (app.setup.step, app.setup.reason)
}

// ── Where a start begins ─────────────────────────────────────────────────────

#[test]
fn the_first_page_follows_from_the_token_and_the_settings() {
    assert_eq!(first_step(true, false), None);
    assert_eq!(first_step(false, false), Some(SetupStep::Connect));
    assert_eq!(first_step(true, true), Some(SetupStep::Folder));
    assert_eq!(first_step(false, true), Some(SetupStep::Folder));
}

#[tokio::test]
async fn a_new_person_ends_on_the_day_page_and_is_not_asked_again() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    assert_shown(&app, "Step 3 of 5").await;
    let asked = computer.log.all();
    let asked: Vec<_> = asked.iter().map(|request| request.path.as_str()).collect();
    let [accounts, user, .., tasks] = asked[..] else {
        panic!("{asked:?}");
    };
    assert_eq!((accounts, user), ("/accounts", "/users/me"));
    assert!(
        tasks.starts_with("/users/me/project_assignments"),
        "{asked:?}"
    );
    // Nothing for the pages that are not there yet.
    assert!(asked.len() <= 4, "{asked:?}");
    for msg in [SetupMsg::Change, SetupMsg::PensumChanged("80".into())] {
        send(&mut app, msg).await;
    }
    finish_from(&mut app, "01.07.2026").await;
    assert_eq!((app.setup.error.clone(), app.setup.step), (None, None));
    assert_eq!((app.page.clone(), app.notices.text()), (Page::Day, None));
    let saved = settings_file::read(&dir).unwrap();
    assert_eq!(saved.account_id, "10254");
    assert_eq!(own_in(&dir).first_work_day, Some(d(2026, 7, 1)));
    assert_eq!(saved.holiday_task_ids, [7]);
    assert!(saved.midnight_split_since.is_some());

    // A log out in the same session is one like any other.
    let before = files(&dir);
    run(&mut app, Message::Settings(SettingsMsg::Disconnect)).await;
    assert_eq!(step(&app), (Some(SetupStep::Connect), SetupReason::Login));
    assert_tabs(&app, true).await;
    assert_eq!(settings_file::read(&dir).unwrap().account_id, "");
    connect(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    assert_eq!(files(&dir)["settings.json"], before["settings.json"]);

    let app = computer.begin(&dir, true);
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    assert_eq!(app.known_pensum(Person::Own).share(), 0.8);
    assert_eq!(app.notices.text(), None);
    assert_tabs(&app, true).await;
}

const UPDATE_WAITS: &str = "The update is ready. If you restart now, what you have typed is lost.";

/// The restart would take away what is typed on the pages: nothing of it is saved before the end.
#[tokio::test]
async fn an_update_waits_until_the_first_setup_is_finished() {
    for is_finished in [true, false] {
        let computer = Computer::new();
        let dir = computer.root.path().join("Portal");
        let mut app = computer.at_work(&dir).await;
        for msg in [SetupMsg::Change, SetupMsg::PensumChanged("80".into())] {
            send(&mut app, msg).await;
        }
        download(&mut app);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        assert!(!app.is_installing());
        assert_shown(&app, UPDATE_WAITS).await;
        if is_finished {
            for msg in [
                SetupMsg::FitsMe,
                SetupMsg::Since(Since::ThisYear),
                SetupMsg::StartDayChanged("01.07.2026".into()),
                SetupMsg::Next,
            ] {
                send(&mut app, msg).await;
                assert!(!app.is_installing());
            }
            // Without running what the last button starts: that is the installation.
            drop(app.update(Message::Setup(SetupMsg::Finish)));
        } else {
            click(&mut app, "Restart now").await;
        }
        assert!(app.is_installing(), "{is_finished}");
    }
}

/// The setup has no settings page, whose fields the banner would send to.
#[tokio::test]
async fn the_banner_in_the_first_setup_names_no_page() {
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    let typed = SettingsMsg::DataDirChanged("/aperture".into());
    run(&mut app, Message::Settings(typed)).await;
    download(&mut app);
    assert_shown(&app, UPDATE_WAITS).await;
}

/// The heart of the matter: a second computer may still be waiting for the files of the first.
#[tokio::test]
async fn nothing_is_written_into_the_folder_before_the_end() {
    let mut computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let app = computer.at_work(&dir).await;
    assert!(dir.is_dir() && files(&dir).is_empty(), "{:?}", files(&dir));
    assert!(computer.pointer().unwrap().contains("Portal"));
    assert_eq!(computer.store.stored().as_deref(), Some(TOKEN));
    drop(app);

    // The app was ended; the token is kept, the rest is asked again.
    let mut app = computer.start(&dir, true).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(step(&app), (Some(SetupStep::Work), SetupReason::First));
    assert_shown(&app, "Connected as Chell Johnson, Aperture Science.").await;
    assert_eq!(computer.store.stored().as_deref(), Some(TOKEN));
    app.harvest_user_is_admin = true;

    let address = Ok("https://aperture.harvestapp.com".into());
    let user = crate::app::CurrentUserInfo {
        id: 7,
        is_admin: true,
        name: "Chell Johnson".into(),
    };
    for message in [
        Message::Unsubmitted(UnsubmittedMsg::CompanyLoaded(address)),
        Message::CurrentUserLoaded(Ok(user)),
        Message::Setup(SetupMsg::LoadTasks),
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
        Message::Settings(SettingsMsg::SaveProfile),
        Message::WorkDay(WorkDayMsg::Start),
        Message::WorkDay(WorkDayMsg::Tick),
        Message::Nav(NavMsg::PageChanged(Page::Stats)),
        Message::TrayToggle,
        Message::Setup(SetupMsg::NotMe),
        Message::Setup(SetupMsg::Back),
        Message::Setup(SetupMsg::Next),
    ] {
        let name = format!("{message:?}");
        run(&mut app, message).await;
        assert!(files(&dir).is_empty(), "{name}: {:?}", files(&dir));
        assert!(app.is_setup_open(), "{name}");
    }
    // Midnight passes with the page open.
    computer.day = d(2027, 1, 1);
    let noon = computer.day.at_noon();
    app.clock = Clock::Fixed(noon);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert!(files(&dir).is_empty(), "midnight: {:?}", files(&dir));

    assert_eq!(app.setup.step, Some(SetupStep::Work));
    finish_from(&mut app, "01.01.2027").await;
    assert_eq!(
        (app.setup.error.clone(), app.page.clone()),
        (None, Page::Day)
    );
    assert_eq!(app.current_date, d(2027, 1, 1));
    assert!(files(&dir).contains_key("settings.json"));
}

trait AtNoon {
    fn at_noon(self) -> Timestamp;
}

impl AtNoon for Date {
    fn at_noon(self) -> Timestamp {
        let noon = Time::new(12, 0, 0).unwrap();
        Zone::utc().instant(self, noon, None).unwrap()
    }
}

// ── People who use the app already ───────────────────────────────────────────

#[tokio::test]
async fn an_existing_user_never_sees_the_setup() {
    let folder = old_folder();
    let app = Computer::new().connected().begin(folder.path(), true);
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    assert_eq!(app.notices.text(), None);
    assert_tabs(&app, true).await;
}

#[tokio::test]
async fn without_a_token_an_existing_user_connects_and_goes_on() {
    let folder = old_folder();
    let account = (1, "Aperture Science", "harvest");
    let computer = Computer::with(vec![accounts(&[account])], vec![nothing()]);
    let mut app = computer.start(folder.path(), true).await;
    assert_eq!(step(&app), (Some(SetupStep::Connect), SetupReason::Login));
    assert_tabs(&app, true).await;
    assert_not_shown(&app, "Step 2 of 5").await;
    connect(&mut app).await;
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
}

#[tokio::test]
async fn after_a_log_out_the_tabs_stay() {
    let folder = old_folder();
    let computer = Computer::new().connected();
    let mut app = computer.start(folder.path(), true).await;
    run(&mut app, Message::Settings(SettingsMsg::Disconnect)).await;
    assert_eq!(step(&app), (Some(SetupStep::Connect), SetupReason::Login));
    assert_tabs(&app, true).await;
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Stats))).await;
    assert_eq!(app.page, Page::Stats);

    // Somebody new to the app may be there now, so the values are confirmed.
    run(&mut app, Message::Nav(NavMsg::PageChanged(Page::Settings))).await;
    app.setup.step = Some(SetupStep::Connect);
    connect(&mut app).await;
    assert_eq!(step(&app), (Some(SetupStep::Work), SetupReason::Login));
    assert_tabs(&app, true).await;
    assert_shown(&app, "Your pensum is 80 %, so you work 32.8 hours a week.").await;
}

/// It exists, so it may be read the next time.
#[tokio::test]
async fn settings_that_cannot_be_read_are_no_setup() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::create_dir(folder.path().join("settings.json")).unwrap();
    let app = Computer::new().connected().begin(folder.path(), true);
    assert!(!app.is_setup_open());
    let banner = app.notices.text().unwrap_or_default();
    assert!(banner.starts_with("Failed to read settings: "), "{banner}");
}

// ── The folder ───────────────────────────────────────────────────────────────

#[tokio::test]
async fn a_missing_folder_is_not_replaced_by_an_empty_one() {
    let computer = Computer::new().connected();
    let dir = computer.root.path().join("drive").join("Portal");
    let mut app = computer.start(&dir, true).await;
    assert_eq!(step(&app), (Some(SetupStep::Folder), SetupReason::First));
    let text = format!(
        "The folder {} is not available. Connect its drive or start OneDrive, or choose another folder.",
        dir.display()
    );
    assert_shown(&app, &text).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    choose(&mut app, &dir).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_shown(&app, &text).await;
    // One thing at a time.
    app.setup.company = Some(computer.root.path().join("OneDrive - Aperture Science"));
    assert_not_shown(&app, texts::OUTSIDE).await;
    assert!(!dir.exists() && computer.pointer().is_none());

    // The drive is there again.
    let source = old_folder();
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::copy(
        source.path().join("settings.json"),
        dir.join("settings.json"),
    )
    .unwrap();
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(
        step(&app),
        (Some(SetupStep::Check), SetupReason::SecondComputer)
    );
}

#[tokio::test]
async fn an_empty_folder_in_onedrive_may_be_that_of_another_computer() {
    let computer = Computer::new();
    let root = computer.root.path().to_path_buf();
    let company = root.join("OneDrive - Aperture Science");
    let mut app = computer.start(&root.join("default"), false).await;
    for (dir, asks, warns) in [
        (company.join("EasyHarvest"), true, false),
        (root.join("OneDrive").join("EasyHarvest"), true, true),
        (root.join("Portal"), false, true),
    ] {
        app.setup.company = Some(company.clone());
        app.settings_form.data_dir_input = dir.display().to_string();
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        let texts = page(&app).await;
        assert_eq!(
            has(&texts, texts::OTHER_COMPUTER),
            asks,
            "{dir:?} {texts:?}"
        );
        assert_eq!(has(&texts, texts::OUTSIDE), warns, "{dir:?} {texts:?}");
        // Nobody knows whether there is a company OneDrive.
        app.setup.company = None;
        assert_not_shown(&app, texts::OUTSIDE).await;
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_folder_without_write_access_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).unwrap();
    if std::fs::write(dir.join("probe"), "x").is_ok() {
        eprintln!("skipped: this user can write to a read-only folder (root)");
        return;
    }
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, &dir).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_shown(
        &app,
        "You may not write to this folder. Choose another one.",
    )
    .await;
    assert_eq!(computer.pointer(), None);
}

/// A plaintext token of an old version is moved out at the end, not before.
#[tokio::test]
async fn an_old_token_file_stays_until_the_end() {
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir(&dir).unwrap();
    let file = easy_harvest_store::token::legacy_file_path(&dir);
    std::fs::write(&file, "GLaDOS-0").unwrap();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    assert!(file.exists());
    finish_from(&mut app, "01.01.2026").await;
    assert_eq!(app.page, Page::Day);
    assert!(!file.exists() && app.old_token_notice.is_some());
    assert_eq!(computer.store.stored().as_deref(), Some(TOKEN));
}

// ── The other pages ──────────────────────────────────────────────────────────

#[tokio::test]
async fn there_are_no_other_pages_during_the_setup() {
    let computer = Computer::new();
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    for open in [Page::Stats, Page::Day, Page::Team] {
        run(&mut app, Message::Nav(NavMsg::PageChanged(open))).await;
        assert_eq!(app.page, Page::Settings);
    }
    run(&mut app, Message::Team(TeamMsg::ImpersonationStart(9))).await;
    assert_eq!(app.impersonating, None);
    for at in [
        SetupStep::Work,
        SetupStep::Connect,
        SetupStep::Folder,
        SetupStep::Check,
    ] {
        app.setup.step = Some(at);
        assert_tabs(&app, false).await;
    }
}

#[tokio::test]
async fn the_tray_offers_no_work_day_during_the_setup() {
    use easy_harvest_core::state::work_day::WorkPhase;
    let computer = Computer::new();
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    app.sync_tray_phase();
    assert_eq!(app.tray.as_ref().unwrap().phase(), None);
    finish_from(&mut app, "01.07.2026").await;
    assert_eq!(
        app.tray.as_ref().unwrap().phase(),
        Some(WorkPhase::NotStarted)
    );
}
