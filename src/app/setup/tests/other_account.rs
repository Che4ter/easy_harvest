//! The Harvest account of a folder that another computer has set up, and the one in use.

use super::second_computer::{SETTINGS, arrive, first_computer};
use super::*;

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
    let start = own_in(first.path()).first_work_day;
    assert_eq!(start, Some(d(2020, 7, 1)));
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
    assert_eq!(app.first_work_day(Person::Own), None);
}
