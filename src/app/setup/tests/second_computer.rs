//! The folder of another computer: its files are there, arrive while somebody types, or come too
//! late. None of them may change before the last button, and what was typed never wins.

use super::*;

/// What the first computer has in its folder: 60 % of 42 h since 1 July 2020.
pub(super) async fn first_computer() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(dir.path().to_path_buf());
    settings.account_id = "10254".into();
    settings.total_weekly_hours = 42.0;
    settings.old_work_percentage = 0.6;
    settings.old_vacation_days_per_year = 27;
    settings.old_first_work_day = Some(d(2020, 7, 1));
    settings.holiday_task_ids = vec![7];
    settings_file::save(&settings).unwrap();
    std::fs::create_dir(dir.path().join("work_days")).unwrap();
    std::fs::write(dir.path().join("work_days").join("2026-11.json"), "{}").unwrap();
    // It has calculated what there is to calculate: the next start changes nothing.
    let computer = Computer::new().connected();
    for _ in 0..2 {
        use_all_day(&mut computer.begin(dir.path(), true)).await;
    }
    let before = files(dir.path());
    assert!(before.contains_key(FACTS), "{before:?}");
    use_all_day(&mut computer.begin(dir.path(), true)).await;
    assert_eq!(files(dir.path()), before);
    dir
}

/// Everything a start loads and calculates.
async fn use_all_day(app: &mut EasyHarvest) {
    run(app, Message::LoadProfile).await;
    assert_eq!(app.notices.text(), None);
}

pub(super) const SETTINGS: &str = "settings.json";
pub(super) const FACTS: &str = "employment.json";

/// The files `names` arrive in `to`; all of them without names.
pub(super) fn arrive(from: &tempfile::TempDir, to: &Path, names: &[&str]) {
    for (name, bytes) in files(from.path()) {
        if names.is_empty() || names.contains(&name.as_str()) {
            let file = to.join(name);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, bytes).unwrap();
        }
    }
}

fn assert_first_computer(app: &EasyHarvest) {
    assert_eq!(app.first_work_day(Person::Own), Some(d(2020, 7, 1)));
    assert_eq!(app.settings.total_weekly_hours, 42.0);
    let known = app.facts_of(Person::Own).unwrap();
    assert_eq!(known.vacation_days_per_year.of_year(2026), 27);
    assert_eq!(app.known_pensum(Person::Own).share(), 0.6);
}

/// Types other values than those of the first computer.
async fn type_values(app: &mut EasyHarvest) {
    for msg in [
        SetupMsg::Change,
        SetupMsg::WeekChanged("40".into()),
        SetupMsg::PensumChanged("100".into()),
        SetupMsg::DaysChanged("20".into()),
    ] {
        send(app, msg).await;
    }
}

#[tokio::test]
async fn a_folder_that_is_set_up_asks_nothing() {
    let first = first_computer().await;
    let before = files(first.path());
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    assert_eq!(
        step(&app),
        (Some(SetupStep::Connect), SetupReason::SecondComputer)
    );
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    for text in [
        "This folder is set up already.",
        "Connected as Chell Johnson, Aperture Science.",
        "A full-time week is 42 hours.",
        "Your pensum is 60 %, so you work 25.2 hours a week.",
        "You have 27 vacation days a year.",
        "The app counts from 1 July 2020.",
    ] {
        assert_shown(&app, text).await;
    }
    assert!(app.can_change_carryover(), "these are real settings");
    assert_eq!(files(first.path()), before);
    send(&mut app, SetupMsg::Next).await;
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    assert_first_computer(&app);
    assert_eq!(app.notices.text(), None);
    assert_eq!(files(first.path()), before);
}

type Look = fn() -> Message;

fn tick() -> Message {
    Message::WorkDay(WorkDayMsg::Tick)
}

/// The start day 01.07.2020 had become 01.01.2026 here.
#[tokio::test]
async fn files_that_arrive_during_the_setup_win_over_what_was_typed() {
    let looks: [(&str, Look); 4] = [
        ("the last button", || Message::Setup(SetupMsg::FitsMe)),
        ("the clock", tick),
        ("the window", || Message::TrayToggle),
        ("the tasks", || Message::Setup(SetupMsg::LoadTasks)),
    ];
    for (name, look) in looks {
        let first = first_computer().await;
        let computer = Computer::new();
        let dir = computer.root.path().join("OneDrive").join("EasyHarvest");
        let mut app = computer.at_work(&dir).await;
        type_values(&mut app).await;
        arrive(&first, &dir, &[]);
        run(&mut app, look()).await;
        if name == "the tasks" {
            // They do not look into the folder, so the button does.
            send(&mut app, SetupMsg::FitsMe).await;
        }
        assert_eq!(app.setup.step, Some(SetupStep::Check), "{name}");
        assert_shown(&app, texts::SET_UP).await;
        for text in [
            "A full-time week is 42 hours.",
            "You have 27 vacation days a year.",
        ] {
            assert_shown(&app, text).await;
        }
        assert_first_computer(&app);
        assert_eq!(files(&dir), files(first.path()), "{name}");
        send(&mut app, SetupMsg::Next).await;
        assert_eq!((step(&app).0, &app.page), (None, &Page::Day), "{name}");
        assert_first_computer(&app);
        assert_eq!(files(&dir), files(first.path()), "{name}");
    }
}

#[tokio::test]
async fn files_that_arrive_on_the_first_pages_are_found_too() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("OneDrive").join("EasyHarvest");
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    app.settings_form.data_dir_input = dir.display().to_string();
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_shown(&app, texts::OTHER_COMPUTER).await;
    arrive(&first, &dir, &[]);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_shown(&app, texts::SET_UP).await;

    let dir = computer.root.path().join("Portal");
    choose(&mut app, &dir).await;
    assert_eq!(step(&app), (Some(SetupStep::Connect), SetupReason::First));
    arrive(&first, &dir, &[]);
    connect(&mut app).await;
    assert_eq!(
        step(&app),
        (Some(SetupStep::Check), SetupReason::SecondComputer)
    );
    assert_first_computer(&app);
    assert_eq!(files(&dir), files(first.path()));
}

/// The app was ended on the page with the values, and the files came before the next start.
#[tokio::test]
async fn files_that_arrive_while_the_app_is_closed_are_a_folder_that_is_set_up() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    drop(computer.at_work(&dir).await);
    arrive(&first, &dir, &[]);
    let app = computer.begin(&dir, true);
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    assert_first_computer(&app);
    assert_eq!(files(&dir), files(first.path()));
}

/// The later pages take them over as page 3 does, and also at the very last moment.
#[tokio::test]
async fn files_that_arrive_on_the_last_two_pages_win_too() {
    let looks: [(SetupStep, Look); 4] = [
        (SetupStep::Start, tick),
        (SetupStep::Start, || Message::TrayToggle),
        (SetupStep::Check, tick),
        (SetupStep::Check, || Message::Setup(SetupMsg::Finish)),
    ];
    for (at, look) in looks {
        let first = first_computer().await;
        let computer = Computer::new();
        let dir = computer.root.path().join("Portal");
        let mut app = computer.at_work(&dir).await;
        type_values(&mut app).await;
        send(&mut app, SetupMsg::FitsMe).await;
        if at == SetupStep::Check {
            say_before(&mut app, "12.5", "3").await;
        }
        assert_eq!(app.setup.step, Some(at));
        arrive(&first, &dir, &[]);
        run(&mut app, look()).await;
        assert_eq!(
            step(&app),
            (Some(SetupStep::Check), SetupReason::SecondComputer),
            "{at:?}"
        );
        assert_shown(&app, texts::SET_UP).await;
        assert_shown(&app, "The app counts from 1 July 2020.").await;
        assert_eq!(files(&dir), files(first.path()), "{at:?}");
        send(&mut app, SetupMsg::Finish).await;
        assert_eq!((step(&app).0, &app.page), (None, &Page::Day), "{at:?}");
        assert_first_computer(&app);
        assert_eq!(files(&dir), files(first.path()), "{at:?}");
    }
}

/// Half a file at the last moment: nothing is saved, and what it is stays until it is whole.
#[tokio::test]
async fn half_settings_stop_the_very_last_button_too() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "12.5", "3").await;
    arrive(&first, &dir, &[SETTINGS]);
    let whole = cut(&dir.join(SETTINGS));
    let before = files(&dir);
    for _ in 0..2 {
        send(&mut app, SetupMsg::Finish).await;
        assert_eq!(step(&app), (Some(SetupStep::Check), SetupReason::First));
        let shown = page(&app).await;
        let half = half_text(&dir);
        let told = shown.iter().filter(|text| **text == half).count();
        assert_eq!(told, 1, "{shown:?}");
        assert_eq!(files(&dir), before);
    }
    std::fs::write(dir.join(SETTINGS), &whole).unwrap();
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!(app.setup.reason, SetupReason::SecondComputer);
    assert_eq!(files(&dir)[SETTINGS], whole);
}

/// After "Set up anew" with facts of 100 %, newer ones arrive on the last page: their pensum is
/// said, and nothing is saved over it.
#[tokio::test]
async fn facts_that_change_on_the_last_page_are_told_before_anything_is_saved() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir(&dir).unwrap();
    let whole = files(first.path())[FACTS].clone();
    let older = whole.replace("0.6", "1.0");
    assert_ne!(older, whole);
    std::fs::write(dir.join(FACTS), older).unwrap();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose_anew(&mut app, &dir).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "12.5", "3").await;
    assert_shown(&app, "You work 41 h a week: 100 % of 41 h.").await;
    arrive(&first, &dir, &[FACTS]);
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!(step(&app), (Some(SetupStep::Check), SetupReason::First));
    let text = "Your pensum is 60 %, not 100 %. Check the hours a week.";
    assert_shown(&app, text).await;
    assert_shown(&app, "You work 24.6 h a week: 60 % of 41 h.").await;
    assert_eq!(files(&dir)[FACTS], files(first.path())[FACTS]);
    assert!(!files(&dir).contains_key(SETTINGS));
}

// ── Half a settings.json ─────────────────────────────────────────────────────

/// The first half of a file, as a sync program leaves it for a while.
fn half(whole: &str) -> &str {
    whole.split_at(whole.len() / 2).0
}

/// What is said of half a `settings.json` in `dir`: whoever has to rename it has to find it.
fn half_text(dir: &Path) -> String {
    format!(
        "The file {} is not complete. OneDrive may still be loading it: then wait, this page looks again by itself. If it stays like this, rename the file.",
        dir.join(SETTINGS).display()
    )
}

/// Leaves only the first half of the file.
fn cut(file: &Path) -> String {
    let whole = std::fs::read_to_string(file).unwrap();
    std::fs::write(file, half(&whole)).unwrap();
    whole
}

#[tokio::test]
async fn half_settings_at_the_start_are_waited_for() {
    let folder = first_computer().await;
    let file = folder.path().join(SETTINGS);
    let whole = cut(&file);
    let before = files(folder.path());
    let computer = Computer::new().connected();
    let mut app = computer.start(folder.path(), true).await;
    // Nothing is asked and nothing goes on.
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    for message in [
        Message::Setup(SetupMsg::Next),
        Message::WorkDay(WorkDayMsg::Tick),
        Message::TrayToggle,
        Message::Setup(SetupMsg::Next),
        Message::Setup(SetupMsg::Next),
    ] {
        run(&mut app, message).await;
        assert_eq!(app.setup.step, Some(SetupStep::Folder));
        assert_shown(&app, &half_text(folder.path())).await;
        assert_eq!(files(folder.path()), before);
    }
    std::fs::write(&file, &whole).unwrap();
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_shown(&app, texts::SET_UP).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(
        step(&app),
        (Some(SetupStep::Check), SetupReason::SecondComputer)
    );
    assert_first_computer(&app);
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.page, Page::Day);
    let now = files(folder.path());
    assert_eq!(now[SETTINGS], whole);
    assert_eq!(
        now.len(),
        before.len(),
        "no copy of a damaged file: {now:?}"
    );
}

#[tokio::test]
async fn half_settings_that_arrive_during_the_setup_stop_the_last_button() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    type_values(&mut app).await;
    arrive(&first, &dir, &[SETTINGS]);
    let whole = cut(&dir.join(SETTINGS));
    let before = files(&dir);
    for _ in 0..3 {
        send(&mut app, SetupMsg::FitsMe).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
        let shown = page(&app).await;
        let half = half_text(&dir);
        let told = shown.iter().filter(|text| **text == half).count();
        assert_eq!(told, 1, "{shown:?}");
        assert_eq!(files(&dir), before);
    }
    std::fs::write(dir.join(SETTINGS), &whole).unwrap();
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_eq!(files(&dir)[SETTINGS], whole);
}

// ── The facts come at another time than the settings ──────────────────────

#[tokio::test]
async fn facts_that_are_later_than_the_settings_are_told_and_used_when_they_come() {
    let first = first_computer().await;
    let computer = Computer::new();
    let dir = computer.root.path().join("Portal");
    let mut app = computer.at_work(&dir).await;
    type_values(&mut app).await;
    arrive(&first, &dir, &[SETTINGS]);
    send(&mut app, SetupMsg::FitsMe).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    let texts = page(&app).await;
    let is_told = |texts: &[String]| texts.iter().any(|t| t.contains("still syncing"));
    assert!(is_told(&texts), "{texts:?}");
    let before = files(&dir);

    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.page, Page::Day);
    assert!(is_told(&page(&app).await));
    let now = files(&dir);
    assert_eq!(now[SETTINGS], before[SETTINGS]);
    assert!(!now.contains_key(FACTS), "no history in its place");
    arrive(&first, &dir, &[FACTS]);
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Day))));
    assert_first_computer(&app);
    assert!(!is_told(&page(&app).await));
    assert_eq!(files(&dir)[FACTS], files(first.path())[FACTS]);
}

/// Its pensum is known then, but not the rest: somebody has to say whether more is on its way.
#[tokio::test]
async fn files_without_settings_that_arrive_lead_back_to_the_folder() {
    let looks: [(SetupStep, &str, Look); 7] = [
        (SetupStep::Work, "the button", || {
            Message::Setup(SetupMsg::FitsMe)
        }),
        (SetupStep::Work, "the clock", tick),
        (SetupStep::Work, "the window", || Message::TrayToggle),
        (SetupStep::Start, "the clock", tick),
        (SetupStep::Check, "the last button", || {
            Message::Setup(SetupMsg::Finish)
        }),
        (SetupStep::Check, "the clock", tick),
        (SetupStep::Check, "the window", || Message::TrayToggle),
    ];
    for (at, name, look) in looks {
        let name = format!("{at:?}, {name}");
        for is_facts_save in [true, false] {
            let first = first_computer().await;
            let computer = Computer::new();
            let dir = computer.root.path().join("Portal");
            let mut app = computer.at_work(&dir).await;
            type_values(&mut app).await;
            if at != SetupStep::Work {
                send(&mut app, SetupMsg::FitsMe).await;
            }
            if at == SetupStep::Check {
                say_before(&mut app, "12.5", "3").await;
            }
            assert_eq!(app.setup.step, Some(at));
            let arrived = if is_facts_save {
                FACTS
            } else {
                "work_days/2026-11.json"
            };
            arrive(&first, &dir, &[arrived]);
            let before = files(&dir);
            run(&mut app, look()).await;
            assert_eq!(app.setup.step, Some(SetupStep::Folder), "{name} {arrived}");
            assert_eq!(app.settings_form.data_dir_input, dir.display().to_string());
            assert_shown(&app, texts::STILL_LOADING).await;
            for again in [SetupMsg::Next, SetupMsg::FitsMe, SetupMsg::Finish] {
                send(&mut app, again).await;
                assert_eq!(app.setup.step, Some(SetupStep::Folder), "{name} {arrived}");
            }
            assert_eq!(files(&dir), before, "{name} {arrived}");
            // The settings follow.
            arrive(&first, &dir, &[]);
            send(&mut app, SetupMsg::Next).await;
            assert_eq!(app.setup.step, Some(SetupStep::Check));
            assert_first_computer(&app);
            assert_eq!(files(&dir), files(first.path()));
        }
    }
}

/// The page for the token is left too, before anybody is connected.
#[tokio::test]
async fn files_without_settings_that_arrive_are_told_before_the_connection() {
    let first = first_computer().await;
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    let dir = computer.root.path().join("Portal");
    choose(&mut app, &dir).await;
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
    arrive(&first, &dir, &[FACTS]);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_shown(&app, texts::STILL_LOADING).await;
}

#[tokio::test]
async fn a_damaged_file_has_its_two_ways_out_on_the_page() {
    // The second one is whole JSON, but lacks what is always written.
    let without_members = |whole: &str| {
        let mut facts: serde_json::Value = serde_json::from_str(whole).unwrap();
        facts.as_object_mut().unwrap().remove("members").unwrap();
        facts.to_string()
    };
    for (is_new, is_whole) in [(false, false), (true, false), (false, true), (true, true)] {
        let first = first_computer().await;
        let whole = files(first.path())[FACTS].clone();
        let damaged = if is_whole {
            without_members(&whole)
        } else {
            half(&whole).to_string()
        };
        let computer = Computer::new();
        let dir = computer.root.path().join("Portal");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(FACTS), &damaged).unwrap();
        let before = files(&dir);
        let mut app = computer
            .start(&computer.root.path().join("default"), false)
            .await;
        choose_anew(&mut app, &dir).await;
        connect(&mut app).await;
        assert_shown(&app, "Start a new history").await;
        send(&mut app, SetupMsg::FitsMe).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
        if is_new {
            run(&mut app, Message::Pensum(PensumMsg::StartNew)).await;
        } else {
            run(&mut app, Message::Pensum(PensumMsg::TryAgain)).await;
            assert_shown(&app, "Try again").await;
            assert_eq!(files(&dir), before);
            std::fs::write(dir.join(FACTS), &whole).unwrap();
            run(&mut app, Message::Pensum(PensumMsg::TryAgain)).await;
            let text = "Your pensum is 60 %, so you work 24.6 hours a week.";
            assert_shown(&app, text).await;
        }
        assert_not_shown(&app, "Start a new history").await;
        assert!(files(&dir).len() == 1, "nothing is written yet");
        finish_from(&mut app, "01.01.2026").await;
        assert_eq!(
            (app.setup.error.clone(), &app.page),
            (None, &Page::Day),
            "{is_new}"
        );
        let share = app.known_pensum(Person::Own).share();
        assert_eq!(share, if is_new { 1.0 } else { 0.6 });
        if is_new {
            assert_eq!(files(&dir)["employment.json.corrupt"], damaged);
        }
    }
}

// ── The files come after the end of the setup ────────────────────────────────

/// OneDrive puts the files of the first computer in the place of the new ones, in any order.
#[tokio::test]
async fn files_that_arrive_after_the_end_win() {
    for order in [[SETTINGS, FACTS], [FACTS, SETTINGS]] {
        let first = first_computer().await;
        let computer = Computer::new();
        let dir = computer.root.path().join("Portal");
        let mut app = computer.at_work(&dir).await;
        type_values(&mut app).await;
        finish_from(&mut app, "01.01.2026").await;
        assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
        assert_eq!(app.first_work_day(Person::Own), Some(d(2026, 1, 1)));
        let look = |app: &mut EasyHarvest| {
            drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
        };
        for name in order {
            arrive(&first, &dir, &[name]);
            look(&mut app);
        }
        arrive(&first, &dir, &[]);
        look(&mut app);
        assert_first_computer(&app);
        // A later save here brings nothing of what was typed back.
        drop(app.update(Message::Settings(SettingsMsg::TeamLeadModeToggle)));
        let app = computer.begin(&dir, true);
        assert_first_computer(&app);
        assert!(app.settings.team_lead_mode);
    }
}

/// "Start" would open the app with the usual values, and the first save would put them there.
#[tokio::test]
async fn start_waits_for_settings_that_are_gone_again() {
    const GONE: &str = "The settings are not in this folder any more. OneDrive may still be loading: then wait, this page looks again by itself.";
    for is_empty in [false, true] {
        let first = first_computer().await;
        let computer = Computer::new();
        let mut app = computer
            .start(&computer.root.path().join("default"), false)
            .await;
        choose(&mut app, first.path()).await;
        connect(&mut app).await;
        let away = tempfile::tempdir().unwrap();
        arrive(&first, away.path(), &[]);
        for name in files(first.path()).keys() {
            if is_empty || name == SETTINGS {
                std::fs::remove_file(first.path().join(name)).unwrap();
            }
        }
        if is_empty {
            for dir in ["work_days", "cache"] {
                std::fs::remove_dir_all(first.path().join(dir)).unwrap();
            }
        }
        let before = files(first.path());
        for _ in 0..2 {
            send(&mut app, SetupMsg::Next).await;
            assert_eq!(app.setup.step, Some(SetupStep::Check), "{is_empty}");
            assert_shown(&app, GONE).await;
            assert_eq!(files(first.path()), before);
            run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        }
        arrive(&away, first.path(), &[]);
        send(&mut app, SetupMsg::Next).await;
        assert_eq!(app.page, Page::Day, "{is_empty}");
        assert_first_computer(&app);
    }
}

/// The work day of the first computer was open at midnight. A start splits it, the setup does not.
#[tokio::test]
async fn an_open_work_day_is_not_split_before_the_end() {
    let first = first_computer().await;
    let mut computer = Computer::new();
    let mut app = computer.begin(first.path(), true);
    run(&mut app, Message::WorkDay(WorkDayMsg::Start)).await;
    drop(app);
    let before = files(first.path());
    assert!(before.contains_key("work_days/2026-12.json"), "{before:?}");

    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    computer.day = d(2026, 12, 24);
    app.clock = Clock::Fixed(computer.day.at_noon());
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.now.date(), d(2026, 12, 24));
    assert_eq!(files(first.path()), before);
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.current_date, d(2026, 12, 24));
    let now = files(first.path());
    assert_ne!(
        now["work_days/2026-12.json"],
        before["work_days/2026-12.json"]
    );
}
