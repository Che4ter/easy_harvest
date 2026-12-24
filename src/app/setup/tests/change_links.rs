//! The links on the last page that lead back to what was typed.

use super::*;

const HOURS: &str = "You work 24.6 h a week: 60 % of 41 h.";
const START: &str =
    "The app counts from 1 January 2026, with 12.5 h overtime and 3 vacation days from before.";

/// Page 5 of somebody new with 60 %, all of 2026 booked exactly.
async fn last_page() -> (Computer, EasyHarvest) {
    let computer = Computer::new();
    let part = hours(41.0, 60.0);
    computer.book(booked(&part, d(2026, 1, 1), d(2026, 12, 22), 0));
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    for msg in [
        SetupMsg::Change,
        SetupMsg::PensumChanged("60".into()),
        SetupMsg::FitsMe,
    ] {
        send(&mut app, msg).await;
    }
    say_before(&mut app, "12.5", "3").await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    (computer, app)
}

fn overtime(app: &EasyHarvest) -> f64 {
    match &app.setup.preview {
        Preview::Known(balance) => (balance.overtime * 100.0).round() / 100.0,
        other => panic!("no balance: {other:?}"),
    }
}

/// Where the texts `text` of the page are, in a window of `width`.
async fn places(app: &EasyHarvest, width: f32, text: &str) -> Vec<iced::Rectangle> {
    let view = app.view(iced::window::Id::unique());
    let texts = drawn_on(view, iced::Size::new(width, 1600.0)).await.0;
    all(&texts, text)
}

#[tokio::test]
async fn every_line_with_values_has_its_link_at_the_same_edge() {
    let (_computer, app) = last_page().await;
    for width in [480.0, 520.0] {
        let edge = |place: &iced::Rectangle| (place.x + place.width).round();
        let other = places(&app, width, "Not you?").await[0];
        let links = places(&app, width, "Change").await;
        assert_eq!(links.len(), 3, "{links:?}");
        let vacation = "You have 25 vacation days a year. You book them on \"Vacation\".";
        for (link, line) in links.iter().zip([HOURS, vacation, START]) {
            assert_eq!(edge(link), edge(&other), "{line}");
            assert_eq!(link.height, other.height, "{line}");
            let view = app.view(iced::window::Id::unique());
            let drawn = draw(view, iced::Size::new(width, 1600.0)).await;
            // The room of the line, which a longer text fills.
            let line = drawn.around(line)[0];
            assert!(line.y < link.center_y() && link.center_y() < line.y + line.height);
            assert!(link.x - line.x - line.width >= BETWEEN, "{line:?} {link:?}");
        }
    }
}

/// The hours, the pensum, the vacation days and its task are on page 3.
#[tokio::test]
async fn hours_and_vacation_are_changed_on_page_3() {
    let (_computer, mut app) = last_page().await;
    send(&mut app, SetupMsg::ChangeOn(SetupStep::Work)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    for text in ["Full-time hours a week", "Your pensum", HOURS] {
        assert_shown(&app, text).await;
    }
    let setup = &app.setup;
    let typed = [&setup.week_input, &setup.pensum_input, &setup.days_input];
    assert_eq!(typed, ["41", "60", "25"]);
    assert_eq!(setup.task, TaskChoice::Task(VACATION));

    for msg in [SetupMsg::PensumChanged("50".into()), SetupMsg::FitsMe] {
        send(&mut app, msg).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    let start = &app.setup.start;
    assert_eq!(
        [&start.overtime_input, &start.vacation_input],
        ["12.5", "3"]
    );
    let before = 12.5;
    send(&mut app, SetupMsg::Next).await;
    assert_shown(&app, "You work 20.5 h a week: 50 % of 41 h.").await;
    // The bookings are those of 60 %, so there is more overtime now.
    assert!(overtime(&app) > before + 100.0, "{}", overtime(&app));
}

/// Also when the usual values were confirmed without the fields.
#[tokio::test]
async fn the_fields_are_open_and_filled_after_the_link() {
    let computer = Computer::new();
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    send(&mut app, SetupMsg::FitsMe).await;
    say_before(&mut app, "0", "0").await;
    send(&mut app, SetupMsg::ChangeOn(SetupStep::Work)).await;
    assert_shown(&app, "Vacation days a year").await;
    assert_eq!(app.setup.pensum_input, "100");
    assert!(app.can_confirm_work());
}

#[tokio::test]
async fn the_start_is_changed_on_page_4() {
    let (_computer, mut app) = last_page().await;
    assert_eq!(overtime(&app), 12.5);
    send(&mut app, SetupMsg::ChangeOn(SetupStep::Start)).await;
    assert_eq!(app.setup.step, Some(SetupStep::Start));
    assert_eq!(app.setup.start.overtime_input, "12.5");
    for msg in [SetupMsg::OvertimeChanged("20".into()), SetupMsg::Next] {
        send(&mut app, msg).await;
    }
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_eq!(overtime(&app), 20.0);
    assert_shown(&app, HOURS).await;
}

/// It was about a save, and there is none on the pages before.
#[tokio::test]
async fn why_nothing_was_saved_does_not_go_along() {
    let (computer, mut app) = last_page().await;
    let settings = computer.root.path().join("Portal").join("settings.json");
    std::fs::create_dir(settings).unwrap();
    for step in [SetupStep::Work, SetupStep::Start] {
        app.setup.step = Some(SetupStep::Check);
        drop(app.save_setup());
        assert!(app.setup.error.is_some());
        send(&mut app, SetupMsg::ChangeOn(step)).await;
        assert_eq!(
            (app.setup.step, app.setup.error.clone()),
            (Some(step), None)
        );
    }
}

/// "My task is not in the list" is an answer too: it stays, and the list is there to correct it.
#[tokio::test]
async fn an_answer_that_no_task_fits_stays() {
    let computer = Computer::new();
    let mut app = computer.at_work(&computer.root.path().join("Portal")).await;
    let none = SetupMsg::TaskPicked(TaskChoice::NotInTheList);
    for msg in [none, SetupMsg::FitsMe] {
        send(&mut app, msg).await;
    }
    say_before(&mut app, "0", "0").await;
    let later = "Choose your vacation task later in Settings → Vacation task.";
    send(&mut app, SetupMsg::ChangeOn(SetupStep::Work)).await;
    for text in [later, "On which task do you book vacation?", "Testing"] {
        assert_shown(&app, text).await;
    }
    assert!(app.can_confirm_work());
    let found = SetupMsg::TaskPicked(TaskChoice::Task(VACATION));
    for msg in [found, SetupMsg::FitsMe, SetupMsg::Next] {
        send(&mut app, msg).await;
    }
    let text = "You have 25 vacation days a year. You book them on \"Vacation\".";
    assert_shown(&app, text).await;
}

/// The settings hold what is said there, and that is where it is changed.
#[tokio::test]
async fn a_second_computer_has_no_links() {
    let first = super::second_computer::first_computer().await;
    let computer = Computer::new();
    let default = computer.root.path().join("default");
    let mut app = computer.start(&default, false).await;
    choose(&mut app, first.path()).await;
    connect(&mut app).await;
    assert_eq!(app.setup.step, Some(SetupStep::Check));
    assert_not_shown(&app, "Change").await;
    for step in [SetupStep::Work, SetupStep::Start] {
        send(&mut app, SetupMsg::ChangeOn(step)).await;
        assert_eq!(app.setup.step, Some(SetupStep::Check));
    }
}
