//! The five pages of the setup and the question for the start day for `scripts/gallery.sh`.

use super::notices::{pages, with_every_notice};
use super::question::{CALCULATED, CHRISTMAS, computer_with_bookings, on, write_old_folder};
use super::*;
use crate::app::gallery::{folder, save};

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_setup() {
    let mut computer = Computer::new();
    computer.root = folder("setup");
    let (mut app, pages) = pages(&computer).await;
    for (number, (step, _)) in (1..).zip(pages) {
        app.setup.step = Some(step);
        save(&app, &format!("setup-{number}")).await;
    }
    app.setup.step = Some(SetupStep::Start);
    send(&mut app, SetupMsg::Since(Since::ThisYear)).await;
    save(&app, "setup-4-this-year").await;
    app.setup.step = Some(SetupStep::Work);
    send(&mut app, SetupMsg::Change).await;
    save(&app, "setup-3-fields").await;
    send(&mut app, SetupMsg::WeekChanged("cake".into())).await;
    send(&mut app, SetupMsg::Next).await;
    save(&app, "setup-3-wrong").await;
    let none = SetupMsg::TaskPicked(TaskChoice::NotInTheList);
    send(&mut app, none).await;
    save(&app, "setup-3-no-task").await;
    app.setup.step = Some(SetupStep::Folder);
    with_every_notice(&mut app);
    save(&app, "setup-1-notices").await;
    let before = app.setup.folder.clone();
    app.setup.folder = Some(FolderState::DamagedNumber);
    app.setup.number = TypedNumber::Damaged;
    save(&app, "setup-1-damaged").await;
    app.setup.number = TypedNumber::Asked;
    save(&app, "setup-1-damaged-question").await;
    (app.setup.folder, app.setup.number) = (before, TypedNumber::Fine);
    app.setup.step = Some(SetupStep::Work);
    app.setup.task = TaskChoice::Open;
    app.assignments.clear();
    app.settings_form.cached_task_list.clear();
    app.assignments_load = AssignmentsLoad::Failed("The lift is stuck.".into());
    save(&app, "setup-3-no-list").await;
}

#[tokio::test]
#[ignore = "writes pictures, for scripts/gallery.sh"]
async fn gallery_start_question() {
    let mut computer = computer_with_bookings();
    computer.root = folder("start-question");
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    save(&app, "start-question-bar").await;
    send(&mut app, SetupMsg::AnswerStart).await;
    save(&app, "start-question").await;
    send(&mut app, SetupMsg::Since(Since::Before)).await;
    send(&mut app, SetupMsg::Next).await;
    save(&app, "start-question-check").await;
}
