//! The folder of another computer: its files are there, arrive while somebody types, or come too
//! late. None of them may change before the last button, and what was typed never wins.

use super::*;

/// What the first computer has in its folder: 60 % of 42 h since 1 July 2020.
pub(super) async fn first_computer() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings::new(dir.path().to_path_buf());
    settings.account_id = "10254".into();
    settings.total_weekly_hours = 42.0;
    settings.work_percentage = 0.6;
    settings.total_holiday_days_per_year = 27;
    settings.first_work_day = Some(d(2020, 7, 1));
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
    assert!(before.contains_key(HISTORY), "{before:?}");
    use_all_day(&mut computer.begin(dir.path(), true)).await;
    assert_eq!(files(dir.path()), before);
    dir
}

/// Everything a start loads and calculates.
async fn use_all_day(app: &mut EasyHarvest) {
    run(app, Message::LoadProfile).await;
    assert_eq!(app.error_banner, None);
}

pub(super) const SETTINGS: &str = "settings.json";
pub(super) const HISTORY: &str = "pensum_history.json";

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
    assert_eq!(app.settings.first_work_day, Some(d(2020, 7, 1)));
    assert_eq!(app.settings.total_weekly_hours, 42.0);
    assert_eq!(app.settings.total_holiday_days_per_year, 27);
    assert_eq!(app.pensum_today(Person::Own).share(), 0.6);
}

/// Types other values than those of the first computer.
async fn type_values(app: &mut EasyHarvest) {
    count_from(app, "01.01.2026").await;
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
        "The app counts from 01.07.2020.",
    ] {
        assert_shown(&app, text).await;
    }
    assert_eq!(files(first.path()), before);
    send(&mut app, SetupMsg::Next).await;
    assert_eq!((step(&app).0, &app.page), (None, &Page::Day));
    assert_first_computer(&app);
    assert_eq!(app.error_banner, None);
    assert_eq!(files(first.path()), before);
}

type Look = fn() -> Message;

/// The start day 01.07.2020 had become 01.01.2026 here.
#[tokio::test]
async fn files_that_arrive_during_the_setup_win_over_what_was_typed() {
    let looks: [(&str, Look); 4] = [
        ("the last button", || Message::Setup(SetupMsg::FitsMe)),
        ("the clock", || Message::WorkDay(WorkDayMsg::Tick)),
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

// ── The history comes at another time than the settings ──────────────────────

#[tokio::test]
async fn a_history_that_is_later_than_the_settings_is_told_and_used_when_it_comes() {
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
    assert!(!now.contains_key(HISTORY), "no history in its place");
    arrive(&first, &dir, &[HISTORY]);
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Day))));
    assert_first_computer(&app);
    assert!(!is_told(&page(&app).await));
    assert_eq!(files(&dir)[HISTORY], files(first.path())[HISTORY]);
}

/// Its pensum is known then, but not the rest: somebody has to say whether more is on its way.
#[tokio::test]
async fn files_without_settings_that_arrive_lead_back_to_the_folder() {
    let looks: [(&str, Look); 3] = [
        ("the last button", || Message::Setup(SetupMsg::FitsMe)),
        ("the clock", || Message::WorkDay(WorkDayMsg::Tick)),
        ("the window", || Message::TrayToggle),
    ];
    for (name, look) in looks {
        for is_history in [true, false] {
            let first = first_computer().await;
            let computer = Computer::new();
            let dir = computer.root.path().join("Portal");
            let mut app = computer.at_work(&dir).await;
            type_values(&mut app).await;
            let arrived = if is_history {
                HISTORY
            } else {
                "work_days/2026-11.json"
            };
            arrive(&first, &dir, &[arrived]);
            let before = files(&dir);
            run(&mut app, look()).await;
            assert_eq!(app.setup.step, Some(SetupStep::Folder), "{name} {arrived}");
            assert_eq!(app.settings_form.data_dir_input, dir.display().to_string());
            assert_shown(&app, texts::STILL_LOADING).await;
            for again in [SetupMsg::Next, SetupMsg::FitsMe, SetupMsg::Next] {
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
    arrive(&first, &dir, &[HISTORY]);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Folder));
    assert_shown(&app, texts::STILL_LOADING).await;
}

#[tokio::test]
async fn a_damaged_history_has_its_two_ways_out_on_the_page() {
    for is_new in [false, true] {
        let first = first_computer().await;
        let whole = files(first.path())[HISTORY].clone();
        let computer = Computer::new();
        let dir = computer.root.path().join("Portal");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(HISTORY), half(&whole)).unwrap();
        let before = files(&dir);
        let mut app = computer
            .start(&computer.root.path().join("default"), false)
            .await;
        choose_anew(&mut app, &dir).await;
        connect(&mut app).await;
        count_from(&mut app, "01.01.2026").await;
        assert_shown(&app, "Start a new history").await;
        send(&mut app, SetupMsg::FitsMe).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
        if is_new {
            run(&mut app, Message::Pensum(PensumMsg::StartNew)).await;
        } else {
            run(&mut app, Message::Pensum(PensumMsg::TryAgain)).await;
            assert_shown(&app, "Try again").await;
            assert_eq!(files(&dir), before);
            std::fs::write(dir.join(HISTORY), &whole).unwrap();
            run(&mut app, Message::Pensum(PensumMsg::TryAgain)).await;
            let text = "Your pensum is 60 %, not 100 %. Check the hours a week.";
            assert_shown(&app, text).await;
        }
        assert_not_shown(&app, "Start a new history").await;
        assert!(files(&dir).len() == 1, "nothing is written yet");
        send(&mut app, SetupMsg::FitsMe).await;
        assert_eq!(
            (app.setup.error.clone(), &app.page),
            (None, &Page::Day),
            "{is_new}"
        );
        let share = app.pensum_today(Person::Own).share();
        assert_eq!(share, if is_new { 1.0 } else { 0.6 });
    }
}

// ── The files come after the end of the setup ────────────────────────────────

/// OneDrive puts the files of the first computer in the place of the new ones, in any order.
#[tokio::test]
async fn files_that_arrive_after_the_end_win() {
    for order in [[SETTINGS, HISTORY], [HISTORY, SETTINGS]] {
        let first = first_computer().await;
        let computer = Computer::new();
        let dir = computer.root.path().join("Portal");
        let mut app = computer.at_work(&dir).await;
        type_values(&mut app).await;
        send(&mut app, SetupMsg::FitsMe).await;
        assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
        assert_eq!(app.settings.first_work_day, Some(d(2026, 1, 1)));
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

/// The token of this computer may be for another account than the one of the settings.
#[tokio::test]
async fn the_account_of_the_first_computer_is_taken_when_the_token_has_it() {
    let first = first_computer().await;
    let before = files(first.path());
    let computer = Computer::with(vec![accounts(&[MESA, SCIENCE])], vec![nothing()]);
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_eq!(app.account_id_in_use(), "10254");
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(files(first.path()), before);
}

/// What the last page says when "Start" puts the account in use in the place of the one of `name`.
fn other_account(name: &str) -> String {
    format!(
        "This folder was set up with another Harvest account. Start uses {name} from now on, on all your computers."
    )
}

#[tokio::test]
async fn another_account_than_that_of_the_folder_is_told_before_it_is_changed() {
    let first = first_computer().await;
    let before = files(first.path());
    let computer = Computer::with(vec![accounts(&[MESA])], vec![nothing()]);
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_shown(&app, &other_account("Black Mesa")).await;
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_shown(&app, &other_account("Black Mesa")).await;
    // An ID that was typed has no name.
    app.connect.account_name = None;
    assert_shown(&app, &other_account("account 10255")).await;
    assert_shown(&app, "Back").await;
    assert_eq!(files(first.path()), before);
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.page, Page::Day);
    let saved = settings_file::read(first.path()).unwrap();
    assert_eq!(saved.account_id, "10255");
    assert_eq!(saved.first_work_day, Some(d(2020, 7, 1)));
}

/// The one in the list or on its way was chosen without knowing of the folder.
#[tokio::test]
async fn the_account_of_files_that_arrive_wins_over_a_choice_that_is_open() {
    for is_tried in [false, true] {
        let first = first_computer().await;
        let computer = Computer::with(vec![accounts(&[MESA, SCIENCE])], vec![nothing()]);
        let mut app = computer
            .start(&computer.root.path().join("default"), false)
            .await;
        let dir = computer.root.path().join("Portal");
        choose(&mut app, &dir).await;
        connect(&mut app).await;
        assert_eq!(app.connect.choices.len(), 2);
        let tried = if is_tried {
            app.update(Message::Connect(ConnectMsg::Choose(10255)))
        } else {
            Task::none()
        };
        arrive(&first, &dir, &[]);
        run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
        finish(&mut app, tried).await;
        assert_eq!(app.setup.step, Some(SetupStep::Check), "{is_tried}");
        assert_eq!(app.account_id_in_use(), "10254", "{is_tried}");
        assert_not_shown(&app, &other_account("Aperture Science")).await;
        send(&mut app, SetupMsg::Next).await;
        assert_eq!(files(&dir), files(first.path()), "{is_tried}");
    }
}

/// Where the accounts cannot be asked for, the field has that of the folder.
#[tokio::test]
async fn a_typed_account_that_is_tried_gives_way_to_that_of_files_that_arrive() {
    let first = first_computer().await;
    let computer = Computer::with(vec![NO_ANSWER], vec![nothing()]);
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    let dir = computer.root.path().join("Portal");
    choose(&mut app, &dir).await;
    connect_with(&mut app).await;
    let typed = ConnectMsg::AccountChanged("10255".into());
    run(&mut app, Message::Connect(typed)).await;
    let tried = app.update(Message::Connect(ConnectMsg::Submit));
    arrive(&first, &dir, &[]);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    finish(&mut app, tried).await;
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
    assert!(app.client.is_none());
    assert_eq!(app.connect.account_input, "10254");
    run(&mut app, Message::Connect(ConnectMsg::Submit)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_eq!(app.account_id_in_use(), "10254");
}

/// The page has to say it first, also when the settings change between the last look and the button.
#[tokio::test]
async fn start_changes_no_account_that_the_page_did_not_name() {
    let first = first_computer().await;
    let computer = Computer::new();
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    let file = first.path().join(SETTINGS);
    let other = std::fs::read_to_string(&file).unwrap();
    let other = other.replace("10254", "10255");
    std::fs::write(&file, other).unwrap();
    let before = files(first.path());
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_shown(&app, &other_account("Aperture Science")).await;
    assert_eq!(files(first.path()), before);
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.page, Page::Day);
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

/// Another account is chosen in the folder of the first computer. Its project list and a file that
/// is still on its way stay until the end.
#[tokio::test]
async fn choosing_another_account_touches_no_file() {
    let first = first_computer().await;
    std::fs::write(first.path().join("project_budgets.json"), "{").unwrap();
    std::fs::write(first.path().join("cache").join("company_users.json"), "[]").unwrap();
    let before = files(first.path());
    assert!(before.contains_key("cache/project_assignments.json"));
    let computer = Computer::with(vec![accounts(&[MESA, SCIENCE])], vec![nothing()]);
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    send(&mut app, SetupMsg::NotMe).await;
    run(&mut app, Message::Connect(ConnectMsg::Choose(10255))).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_eq!(app.account_id_in_use(), "10255");
    assert_shown(&app, "Connected as Chell Johnson, Black Mesa.").await;
    assert_shown(&app, &other_account("Black Mesa")).await;
    assert_eq!(files(first.path()), before);
}

/// The files are those of another account than the one somebody has connected.
#[tokio::test]
async fn files_of_another_account_that_arrive_change_to_it() {
    let first = first_computer().await;
    let computer = Computer::with(vec![accounts(&[MESA, SCIENCE])], vec![nothing()]);
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    let dir = computer.root.path().join("Portal");
    choose(&mut app, &dir).await;
    connect(&mut app).await;
    run(&mut app, Message::Connect(ConnectMsg::Choose(10255))).await;
    assert_eq!(app.account_id_in_use(), "10255");
    arrive(&first, &dir, &[]);
    run(&mut app, Message::WorkDay(WorkDayMsg::Tick)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_eq!(app.account_id_in_use(), "10254");
    assert_shown(&app, "Connected as Chell Johnson, Aperture Science.").await;
    assert_eq!(files(&dir), files(first.path()));
}

/// They are told on the next page, not mixed in while Harvest does not answer.
#[tokio::test]
async fn files_that_arrive_before_a_failed_connection_are_not_used_quietly() {
    let first = first_computer().await;
    let computer = Computer::with(vec![NO_ANSWER], vec![nothing()]);
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    let dir = computer.root.path().join("Portal");
    choose(&mut app, &dir).await;
    arrive(&first, &dir, &[]);
    connect_with(&mut app).await;
    assert!(app.connect.error.is_some());
    assert_eq!(step(&app), (Some(SetupStep::Connect), SetupReason::First));
    assert_eq!(app.settings.first_work_day, None);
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
