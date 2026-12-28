//! The page with the usual values.

use super::*;

/// The page of somebody new to whom Harvest gives these answers for the tasks.
async fn work_page(answers: Vec<Reply>) -> (Computer, EasyHarvest) {
    let computer = Computer::with(vec![accounts(&[SCIENCE])], answers);
    let app = computer.at_work(&computer.root.path().join("Portal")).await;
    (computer, app)
}

fn saved(computer: &Computer) -> Settings {
    settings_file::read(&computer.root.path().join("Portal")).unwrap()
}

const QUESTION: &str = "On which task do you book vacation?";

#[tokio::test]
async fn the_usual_values_are_sentences_and_the_button_names_them() {
    let answer = tasks(&[(1, "Testing"), (7, "Vacation"), (8, "Public holiday")]);
    let (computer, mut app) = work_page(vec![answer]).await;
    for text in [
        "Step 3 of 5",
        "Is this right for you?",
        "Connected as Chell Johnson, Aperture Science.",
        "Not you?",
        "A full-time week is 41 hours.",
        "Your pensum is 100 %, so you work 41 hours a week.",
        "You have 25 vacation days a year.",
        "You book vacation in Harvest on \"Vacation\" (Aperture Science, Absences).",
        "If your pensum changed this year, today's counts here. Add the change later in Settings → Pensum.",
        "Yes, 100 % and 41 h a week",
        "No, change",
    ] {
        assert_shown(&app, text).await;
    }
    for text in [
        QUESTION,
        "Full-time hours a week",
        "Your pensum",
        "Counts from",
    ] {
        assert_not_shown(&app, text).await;
    }
    finish_from(&mut app, "01.01.2026").await;
    let saved = saved(&computer);
    assert_eq!(saved.total_weekly_hours, 41.0);
    let known = app.facts_of(Person::Own).unwrap();
    assert_eq!(known.pensum.initial.share(), 1.0);
    assert_eq!(known.vacation_days_per_year.of_year(2026), 25);
    assert_eq!(saved.holiday_task_ids, [7]);
}

/// Several tasks fit, or none: only the user knows.
#[tokio::test]
async fn the_task_is_a_question_when_its_name_does_not_tell_it() {
    let several = tasks(&[(1, "Testing"), (7, "Vacation"), (8, "Ferien")]);
    let none = tasks(&[(1, "Testing"), (2, "Cake")]);
    for (answer, first) in [(several, "Ferien"), (none, "Cake")] {
        let (_computer, mut app) = work_page(vec![answer]).await;
        assert_shown(&app, QUESTION).await;
        assert_eq!(app.vacation_task_choices()[0].1, first);
        assert!(!app.can_confirm_work());
        send(&mut app, SetupMsg::FitsMe).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
        let id = app.vacation_task_choices()[0].0;
        send(&mut app, SetupMsg::TaskPicked(TaskChoice::Task(id))).await;
        assert_not_shown(&app, QUESTION).await;
        finish_from(&mut app, "01.01.2026").await;
        assert_eq!(app.page, Page::Day);
        assert_eq!(app.settings.holiday_task_ids, [id]);
    }
}

#[tokio::test]
async fn a_task_of_two_projects_is_one_task() {
    let vacation: &[(i64, &str)] = &[(7, "Vacation")];
    let answer = projects(&[("Absences", vacation), ("Test chambers", vacation)]);
    let (_computer, app) = work_page(vec![answer]).await;
    assert_eq!(app.setup.task, TaskChoice::Task(7));
    assert_shown(&app, "You book vacation in Harvest on \"Vacation\".").await;
}

#[tokio::test]
async fn somebody_without_their_task_in_the_list_goes_on() {
    let (computer, mut app) = work_page(vec![tasks(&[(1, "Testing")])]).await;
    assert_shown(&app, "My task is not in the list").await;
    send(&mut app, SetupMsg::TaskPicked(TaskChoice::NotInTheList)).await;
    assert_shown(
        &app,
        "Choose your vacation task later in Settings → Vacation task.",
    )
    .await;
    // A slip: the list comes back with the fields, and the answer stays.
    send(&mut app, SetupMsg::Change).await;
    assert_shown(&app, QUESTION).await;
    assert!(app.can_confirm_work());
    finish_from(&mut app, "01.01.2026").await;
    assert_eq!(app.page, Page::Day);
    assert!(saved(&computer).holiday_task_ids.is_empty());
}

#[tokio::test]
async fn other_values_are_typed_and_the_button_follows() {
    let (computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    send(&mut app, SetupMsg::Change).await;
    for text in [
        "Full-time hours a week",
        "Your pensum",
        "Vacation days a year",
    ] {
        assert_shown(&app, text).await;
    }
    assert_not_shown(&app, "No, change").await;
    send(&mut app, SetupMsg::WeekChanged("42".into())).await;
    send(&mut app, SetupMsg::PensumChanged("60".into())).await;
    assert_shown(&app, "You work 25.2 h a week: 60 % of 42 h.").await;
    assert_shown(&app, "Yes, 60 % and 25.2 h a week").await;
    finish_from(&mut app, "01.01.2026").await;
    let saved = saved(&computer);
    assert_eq!(saved.total_weekly_hours, 42.0);
    let known = app.facts_of(Person::Own).unwrap();
    assert_eq!(known.pensum.initial.share(), 0.6);
}

/// The settings of an older version took them, and nobody has to change them here.
#[tokio::test]
async fn saved_hours_above_the_limit_stay_until_another_number_is_typed() {
    let (_computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    app.settings.total_weekly_hours = 70.0;
    send(&mut app, SetupMsg::Change).await;
    assert_eq!(app.setup.week_input, "70");
    assert_eq!(app.work().ok().map(|work| work.week), Some(70.0));
    send(&mut app, SetupMsg::WeekChanged("71".into())).await;
    app.work().unwrap_err();
}

#[tokio::test]
async fn a_value_that_cannot_be_right_is_refused() {
    const WEEK: &str = "Enter the hours of a full-time week, for example 41 (at most 60).";
    const PENSUM: &str = "Enter your pensum from 1 to 100.";
    const DAYS: &str = "Enter whole days from 0 to 60.";
    let (computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    send(&mut app, SetupMsg::Change).await;
    let week = |v: &str| SetupMsg::WeekChanged(v.into());
    let pensum = |v: &str| SetupMsg::PensumChanged(v.into());
    let days = |v: &str| SetupMsg::DaysChanged(v.into());
    for (wrong, right, text) in [
        (week("0"), week("41"), WEEK),
        (week("61"), week("41"), WEEK),
        (week("x"), week("41"), WEEK),
        (week("nan"), week("41"), WEEK),
        (pensum("0"), pensum("100"), PENSUM),
        (pensum("101"), pensum("33,3"), PENSUM),
        (days("61"), days("25"), DAYS),
        (days("2.5"), days("0"), DAYS),
    ] {
        send(&mut app, wrong).await;
        send(&mut app, SetupMsg::FitsMe).await;
        assert_eq!(app.setup.error.as_deref(), Some(text));
        assert_shown(&app, text).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
        send(&mut app, right).await;
        assert_eq!(app.setup.error, None);
    }
    finish_from(&mut app, "01.01.2026").await;
    assert_eq!(app.page, Page::Day);
    assert_eq!(saved(&computer).total_weekly_hours, 41.0);
    assert!((app.known_pensum(Person::Own).share() - 0.333).abs() < 1e-9);
}

#[tokio::test]
async fn tasks_that_do_not_load_can_be_asked_for_again_or_left_out() {
    let failed = (503, String::new());
    let answers = vec![failed.clone(), failed, tasks(&[(7, "Vacation")])];
    let (_computer, mut app) = work_page(answers).await;
    let texts = page(&app).await;
    let is_told = |t: &String| t.starts_with("The tasks could not be loaded: ");
    assert!(texts.iter().any(is_told), "{texts:?}");
    assert_eq!(app.notices.text(), None, "said once");
    assert!(has(&texts, "Try again") && has(&texts, "Go on without"));
    assert!(!app.can_confirm_work());
    send(&mut app, SetupMsg::TaskPicked(TaskChoice::NotInTheList)).await;
    assert!(app.can_confirm_work());
    send(&mut app, SetupMsg::TaskPicked(TaskChoice::Open)).await;
    for _ in 0..2 {
        send(&mut app, SetupMsg::LoadTasks).await;
    }
    assert_eq!(app.setup.task, TaskChoice::Task(7));

    // While they are on their way.
    drop(app.update(Message::Setup(SetupMsg::LoadTasks)));
    app.settings_form.cached_task_list.clear();
    app.setup.task = TaskChoice::Open;
    assert_shown(&app, "Loading your tasks from Harvest…").await;
    assert_not_shown(&app, "Try again").await;

    let (_computer, app) = work_page(vec![projects(&[])]).await;
    let nobody = "No projects are assigned to you in Harvest. Ask your project lead.";
    assert_shown(&app, nobody).await;
}

/// The account was the wrong one. Until another one is connected the token stays.
#[tokio::test]
async fn somebody_else_goes_back_to_the_accounts() {
    let computer = Computer::with(
        vec![accounts(&[SCIENCE, MESA])],
        vec![tasks(&[(7, "Vacation")])],
    );
    let mut app = computer
        .start(&computer.root.path().join("default"), false)
        .await;
    choose(&mut app, &computer.root.path().join("Portal")).await;
    connect(&mut app).await;
    let pick = |id| Message::Connect(ConnectMsg::Choose(id));
    run(&mut app, pick(10254)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    send(&mut app, SetupMsg::NotMe).await;
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
    assert_shown(&app, "Which account do you use for work?").await;
    assert_eq!(computer.store.stored().as_deref(), Some(TOKEN));
    run(&mut app, pick(10255)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_shown(&app, "Connected as Chell Johnson, Black Mesa.").await;
    finish_from(&mut app, "01.01.2026").await;
    assert_eq!(saved(&computer).account_id, "10255");
}

/// Also for somebody who is not in the setup and comes back to the same account.
#[tokio::test]
async fn the_same_account_leads_back_to_the_page() {
    let (_computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    send(&mut app, SetupMsg::NotMe).await;
    let token = ConnectMsg::TokenChanged(ApiToken::new(TOKEN));
    for msg in [token, ConnectMsg::Submit] {
        run(&mut app, Message::Connect(msg)).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    app.setup.reason = SetupReason::Login;
    send(&mut app, SetupMsg::NotMe).await;
    run(
        &mut app,
        Message::Connect(ConnectMsg::TokenChanged(ApiToken::new(TOKEN))),
    )
    .await;
    run(&mut app, Message::Connect(ConnectMsg::Submit)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
}

#[tokio::test]
async fn a_token_that_harvest_does_not_answer_leads_to_its_page_after_a_restart() {
    let computer = Computer::with(vec![NO_ANSWER], vec![nothing()]).connected();
    let dir = computer.root.path().join("Portal");
    std::fs::create_dir(&dir).unwrap();
    let mut app = computer.start(&dir, true).await;
    send(&mut app, SetupMsg::Next).await;
    assert_eq!(app.setup.step, Some(SetupStep::Connect));
    assert_shown(&app, "Account ID").await;
    assert_eq!(computer.store.stored().as_deref(), Some(TOKEN));
}

/// The page stays with the reason, and the setup is not finished.
#[tokio::test]
async fn a_folder_that_is_gone_at_the_last_button_leaves_the_page_open() {
    let (computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    let dir = computer.root.path().join("Portal");
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "0", "0").await;
    std::fs::remove_dir(&dir).unwrap();
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert!(!dir.exists());
    let error = app.setup.error.clone().unwrap_or_default();
    assert!(error.ends_with("or choose another folder."), "{error}");
    assert!(app.is_setup_open());
    assert_tabs(&app, false).await;
    std::fs::create_dir(&dir).unwrap();
    send(&mut app, SetupMsg::Finish).await;
    assert_eq!((app.setup.error.clone(), &app.page), (None, &Page::Day));
}

// ── The search above the tasks ──────────────────────────────────────────────

/// `count` tasks for chores, none of them for vacation.
fn chores(count: i64) -> Reply {
    let names = ["Cake", "Testing", "Cleaning", "Café", "Portals", "Turrets"];
    let ids = 1..=count;
    tasks(&ids.zip(names).collect::<Vec<_>>())
}

/// The names of the tasks in the list on the page.
async fn listed(app: &EasyHarvest) -> Vec<String> {
    let project = "Aperture Science — Absences";
    let texts = page(app).await;
    let rows = texts.windows(2).filter(|pair| pair[1] == project);
    rows.map(|pair| pair[0].clone()).collect()
}

/// Three tasks fit into the list, the fourth one needs scrolling.
#[tokio::test]
async fn the_tasks_can_be_searched_once_the_list_scrolls() {
    for (count, scrolls) in [(3, false), (4, true)] {
        let (_computer, app) = work_page(vec![chores(count)]).await;
        let names: Vec<_> = app.vacation_task_choices();
        let names: Vec<_> = names.iter().map(|(_, name, _)| name.as_str()).collect();
        let view = app.view(iced::window::Id::unique());
        let drawn = draw(view, iced::Size::new(520.0, 1600.0)).await;
        assert_eq!(drawn.scrolls(names[0]), scrolls, "{count}");
        // The search is the only field of this page.
        assert_eq!(fields(&app).await.len(), usize::from(scrolls), "{count}");
    }
}

#[tokio::test]
async fn a_search_shows_the_tasks_that_match_and_forgets_no_answer() {
    let (_computer, mut app) = work_page(vec![chores(6)]).await;
    let search = |text: &str| SetupMsg::TaskSearched(text.into());
    send(&mut app, SetupMsg::Change).await;
    send(&mut app, SetupMsg::TaskPicked(TaskChoice::Task(2))).await;
    for (typed, found) in [
        ("cafe", vec!["Café"]),
        ("SCIENCE  turr", vec!["Turrets"]),
        ("absences ca", vec!["Café", "Cake"]),
    ] {
        send(&mut app, search(typed)).await;
        assert_eq!(listed(&app).await, found, "{typed}");
        assert_eq!(app.setup.task, TaskChoice::Task(2));
        assert!(app.can_confirm_work());
    }
    // Enter belongs to nothing here.
    assert!(enter_in(&app, "absences ca").await.is_empty());
    assert!(!app.is_next_on_enter());

    send(&mut app, search(" companion cube ")).await;
    assert_shown(&app, "No task matches \"companion cube\".").await;
    assert!(listed(&app).await.is_empty());
    for text in ["My task is not in the list", "Your pensum"] {
        assert_shown(&app, text).await;
    }
    send(&mut app, search("")).await;
    assert_eq!(listed(&app).await.len(), 6);

    // The page begins anew after the one with the folder.
    for msg in [search("cube"), SetupMsg::Back, SetupMsg::Next] {
        send(&mut app, msg).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    assert_eq!(listed(&app).await.len(), 6);
}

/// The shape of a real company, with invented names: one internal project with a task per kind of
/// absence, beside the projects of the customers.
#[tokio::test]
async fn the_only_vacation_task_of_a_company_is_chosen_without_a_question() {
    let internal: &[(i64, &str)] = &[
        (101, "Vacation"),
        (102, "Sick leave"),
        (103, "Military service"),
        (104, "Public holiday"),
        (105, "Meeting"),
    ];
    let names: Vec<_> = (1..=20).map(|n| format!("Test chamber {n}")).collect();
    let work: &[(i64, &str)] = &[(1, "Testing"), (2, "Cake baking"), (3, "Travel")];
    let customers = names.iter().map(|name| (name.as_str(), work));
    let all: Vec<_> = customers.chain([("Internal", internal)]).collect();
    let (computer, mut app) = work_page(vec![projects(&all)]).await;
    assert_eq!(app.setup.task, TaskChoice::Task(101));
    let text = "You book vacation in Harvest on \"Vacation\" (Aperture Science, Internal).";
    assert_shown(&app, text).await;
    for text in [QUESTION, "Sick leave"] {
        assert_not_shown(&app, text).await;
    }
    assert!(fields(&app).await.is_empty(), "no search either");
    finish_from(&mut app, "01.01.2026").await;
    assert_eq!(saved(&computer).holiday_task_ids, [101]);
}

/// The page is in the middle of the window, so a list that shrinks would move the field away from
/// whoever types in it.
#[tokio::test]
async fn nothing_moves_while_somebody_searches() {
    let (_computer, mut app) = work_page(vec![chores(6)]).await;
    let labels = [QUESTION, "My task is not in the list", "Back"];
    let before = text_places(&app, &labels).await;
    for typed in ["cafe", "companion cube"] {
        send(&mut app, SetupMsg::TaskSearched(typed.into())).await;
        assert_eq!(text_places(&app, &labels).await, before, "{typed}");
    }
}

/// Where these texts of the page are.
async fn text_places(app: &EasyHarvest, labels: &[&str]) -> Vec<iced::Rectangle> {
    let view = app.view(iced::window::Id::unique());
    let texts = drawn_on(view, iced::Size::new(520.0, 1600.0)).await.0;
    labels.iter().map(|label| place(&texts, label)).collect()
}

// ── The buttons ──────────────────────────────────────────────────────────────

fn is_confirmed(messages: &[Message]) -> bool {
    matches!(messages, [Message::Setup(SetupMsg::FitsMe)])
}

#[tokio::test]
async fn enter_confirms_only_with_the_fields_open() {
    let (_computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    // No key of the window either: the values are not read then.
    assert!(!app.is_next_on_enter());
    send(&mut app, SetupMsg::Change).await;
    for field in ["41", "100", "25"] {
        let messages = enter_in(&app, field).await;
        assert!(is_confirmed(&messages), "{field}: {messages:?}");
    }
}

#[tokio::test]
async fn nothing_is_confirmed_without_a_connection() {
    let (computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    assert!(app.can_confirm_work());
    app.client = None;
    assert!(!app.can_confirm_work());
    drop(app.on_fits_me());
    assert!(files(&computer.root.path().join("Portal")).is_empty());
}

/// The buttons of the page that say `labels`.
async fn button_places(app: &EasyHarvest, width: f32, labels: &[&str]) -> Vec<iced::Rectangle> {
    let view = app.view(iced::window::Id::unique());
    let drawn = draw(view, iced::Size::new(width, 1600.0)).await;
    labels.iter().map(|label| drawn.button(label)).collect()
}

/// As on the other pages: back at the left, the main button at the right.
#[tokio::test]
async fn the_buttons_of_the_page_are_in_one_line() {
    let (_computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    for (week, share, yes) in [
        (41.0, 1.0, "Yes, 100 % and 41 h a week"),
        (41.0, 0.6, "Yes, 60 % and 24.6 h a week"),
        (41.25, 0.333, "Yes, 33.3 % and 13.74 h a week"),
    ] {
        app.settings.total_weekly_hours = week;
        app.set_share(Person::Own, share);
        for width in [480.0, 520.0] {
            app.fill_work();
            app.preselect_task();
            let places = button_places(&app, width, &["Back", "No, change", yes]).await;
            let [back, change, main] = places[..] else {
                panic!("{places:?}");
            };
            for (left, right) in [(back, change), (change, main)] {
                let gap = right.x - left.x - left.width;
                assert!(gap >= BETWEEN, "{yes} {width}: {gap}");
                let is_level = (left.center_y() - right.center_y()).abs() < 1.5;
                assert!(is_level, "{yes} {width}: {places:?}");
            }
            app.open_work_fields();
            let places = button_places(&app, width, &["Back", yes]).await;
            let sides = [places[0].x, places[1].x];
            assert_eq!(sides, [back.x, main.x], "the same place with the fields");
        }
    }
}

/// A label that is too long does not push the button out of the card.
#[tokio::test]
async fn a_long_main_button_stays_at_the_right() {
    let (_computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    let right = |place: iced::Rectangle| place.x + place.width;
    let labels = ["Yes, 100 % and 41 h a week"];
    let usual = button_places(&app, 420.0, &labels).await[0];
    app.settings.total_weekly_hours = 41.25;
    app.set_share(Person::Own, 0.333);
    let labels = ["Yes, 33.3 % and 13.74 h a week", "No, change", "Back"];
    // Narrower than the window can be.
    let places = button_places(&app, 420.0, &labels).await;
    assert!((right(places[0]) - right(usual)).abs() < 1.0, "{places:?}");
    for place in &places {
        assert_eq!(place.height, usual.height, "in one line: {places:?}");
    }
    assert!(places[2].x < places[1].x, "{places:?}");
}

#[tokio::test]
async fn back_leads_to_the_folder() {
    let (computer, mut app) = work_page(vec![tasks(&[(7, "Vacation")])]).await;
    let dir = computer.root.path().join("Portal");
    for is_changing in [false, true] {
        if is_changing {
            send(&mut app, SetupMsg::Change).await;
        }
        assert_shown(&app, "Back").await;
        send(&mut app, SetupMsg::Back).await;
        assert_eq!(app.setup.step, Some(SetupStep::Folder));
        assert_eq!(app.settings_form.data_dir_input, dir.display().to_string());
        send(&mut app, SetupMsg::Next).await;
        assert_eq!(app.setup.step, Some(SetupStep::Work));
    }
}

/// The connection worked, but the first question after it did not.
#[tokio::test]
async fn a_user_who_loads_the_second_time_leaves_no_banner() {
    let asked = std::sync::atomic::AtomicUsize::new(0);
    let (url, _) = stub(move |request, _| match request.path.as_str() {
        "/accounts" => accounts(&[SCIENCE]),
        "/users/me" => match asked.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
            1 => (503, String::new()),
            _ => chell(),
        },
        _ => tasks(&[(7, "Vacation")]),
    });
    let computer = Computer {
        url,
        ..Computer::new()
    };
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    let banner = app.notices.text().unwrap_or_default();
    assert!(
        banner.starts_with("Could not load user profile: "),
        "{banner}"
    );
    send(&mut app, SetupMsg::LoadTasks).await;
    assert_eq!(app.setup.task, TaskChoice::Task(7));
    assert_eq!(app.notices.text(), None);
}
