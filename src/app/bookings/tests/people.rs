//! Whose bookings are listed: the choice, and what the page says when it hides all.

use super::*;
use crate::app::CurrentUserInfo;
use crate::app::drawn::Picture;

/// [`connected_page`] with the choice of a new start.
fn new_page(dir: &std::path::Path) -> EasyHarvest {
    let (mut app, _) = connected_page(dir);
    app.bookings.whose = Whose::default();
    app
}

fn labels(app: &EasyHarvest) -> Vec<&str> {
    app.bookings.people.iter().map(|p| &*p.label).collect()
}

fn profile(id: i64, name: &str) -> Message {
    Message::CurrentUserLoaded(Ok(CurrentUserInfo {
        id,
        is_admin: false,
        name: name.into(),
    }))
}

/// The texts between the sums and the list, or the end.
async fn said(app: &EasyHarvest) -> String {
    let texts = shown(app).await;
    let is_said = |text: &&String| {
        ["You ", "Chell ", "GLaDOS ", "No ", "Show everyone"]
            .iter()
            .any(|start| text.starts_with(start))
            && *text != "No note"
    };
    let said: Vec<_> = texts.iter().filter(is_said).cloned().collect();
    said.join(" | ")
}

/// The smallest window down to `text`, which stands below the field of the person.
async fn above(app: &EasyHarvest, text: &str) -> Picture {
    let size = Size::new(480.0, 720.0);
    let (texts, picture) = drawn_on(app.view(window::Id::unique()), size).await;
    let end = bounds(&texts, text)[0].y;
    let rows = picture.into_iter().zip(0_u16..);
    let rows = rows.take_while(|(_, y)| f32::from(*y) < end);
    rows.map(|(row, _)| row).collect()
}

#[tokio::test]
async fn the_user_is_the_choice_until_another_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    assert_eq!((app.bookings.whose, listed(&app)), (Whose::You, vec![1]));

    act(&mut app, BookingsMsg::PersonChosen(Whose::Everyone)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    act(&mut app, BookingsMsg::PeriodChosen(Period::ThisYear)).await;
    for page in [Page::Settings, Page::Bookings] {
        run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
    }
    assert_eq!(app.bookings.whose, Whose::Everyone, "it stays");
    assert_eq!(listed(&app), [1, 2, 4, 3, 5]);

    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    assert_eq!(app.bookings.whose, Whose::You);
}

#[tokio::test]
async fn the_user_is_named_and_always_second() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    app.harvest_user_id = None;
    drop(app.update(profile(ME.0, "Doug Rattmann")));
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let with_name = ["Everyone", "You (Doug Rattmann)", "Chell", "GLaDOS"];
    assert_eq!(labels(&app), with_name, "without a booking too");
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    assert_eq!(labels(&app), with_name);
    let texts = shown(&app).await;
    assert!(has(&texts, "You") && !has(&texts, "You (Doug Rattmann)"));

    // The next user is not called like the last one.
    let assignments = app.assignments.clone();
    drop(app.update(Message::Settings(SettingsMsg::Disconnect)));
    app.assignments = assignments;
    drop(app.update(profile(CHELL.0, "")));
    app.bookings.projects = vec![(CHAMBER, "Test Chamber 17".into(), String::new())];
    app.list_bookings();
    assert_eq!(labels(&app), ["Everyone", "You"]);
}

#[tokio::test]
async fn the_page_says_what_others_have() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    let text = |text: &str| BookingsMsg::SearchChanged(text.into());
    let whose = BookingsMsg::PersonChosen;
    for (msg, wanted) in [
        (
            BookingsMsg::ProjectChosen(CENTER),
            "You have no bookings here, others have 2. | Show everyone",
        ),
        (
            BookingsMsg::OnlyWithoutNote(true),
            "You have no bookings that match the filters, others have 1. | Show everyone",
        ),
        (
            BookingsMsg::OnlyWithoutNote(false),
            "You have no bookings here, others have 2. | Show everyone",
        ),
        // The user has one here, but without cake.
        (BookingsMsg::ProjectChosen(CHAMBER), ""),
        (
            text("cake"),
            "You have no bookings that match the filters, others have 1. | Show everyone",
        ),
        (text("potato"), "No booking matches the filters."),
        (text("  "), ""),
        (whose(Whose::Other(GLADOS.0)), ""),
        (
            BookingsMsg::OnlyWithoutNote(true),
            "GLaDOS has no bookings that match the filters, others have 2. | Show everyone",
        ),
        (whose(Whose::Everyone), ""),
        (text("cake"), "No booking matches the filters."),
    ] {
        let case = format!("{msg:?}");
        act(&mut app, msg).await;
        assert_eq!(said(&app).await, wanted, "{case}");
    }
}

/// Of a project that is not managed Harvest may keep some, so the number is only the least.
#[tokio::test]
async fn the_number_of_others_is_the_least_when_some_may_be_missing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    app.assignments
        .push(assignment(CENTER, "Enrichment Center", 5));
    app.project_tracking.managed.clear();
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let here = "You have no bookings here, others have at least 2. | Show everyone";
    assert_eq!(said(&app).await, here);
    act(&mut app, BookingsMsg::OnlyWithoutNote(true)).await;
    let filtered =
        "You have no bookings that match the filters, others have at least 1. | Show everyone";
    assert_eq!(said(&app).await, filtered);
    app.harvest_user_is_admin = true;
    let all = filtered.replace("at least ", "");
    assert_eq!(said(&app).await, all);
}

/// Nothing came of a project that is not managed: the page knows that only of the user.
#[tokio::test]
async fn nothing_is_said_of_whom_was_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let (url, _) = stub(|request, _| {
        if request.path.contains("project_id=40&") {
            entry_list(&[])
        } else {
            june(request)
        }
    });
    let mut app = on_page(dir.path(), &url);
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::PersonChosen(Whose::Other(CHELL.0))).await;
    act(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
    let note = "You see only your own bookings of this project. | ";
    let chell = format!("{note}Chell has no bookings in this period.");
    assert_eq!(said(&app).await, chell);
    act(&mut app, BookingsMsg::PersonChosen(Whose::Everyone)).await;
    let everyone = format!("{note}No bookings in this period.");
    assert_eq!(said(&app).await, everyone);
    act(&mut app, BookingsMsg::PersonChosen(Whose::You)).await;
    let you = "You have no bookings in this period.";
    assert_eq!(said(&app).await, you);
}

/// Rather nothing than the bookings of everybody.
#[tokio::test]
async fn an_unknown_user_has_no_bookings() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    app.harvest_user_id = None;
    act(&mut app, BookingsMsg::PersonChosen(Whose::You)).await;
    assert_eq!(listed(&app), [0_i64; 0]);
    assert_eq!(app.bookings.listing.bookings, 0);
}

/// While something is on its way nothing is said about what is not there.
#[tokio::test]
async fn nothing_is_said_about_others_before_all_have_answered() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let load = start(&mut app, BookingsMsg::ProjectChosen(CHAMBER));
    assert_eq!(said(&app).await, "");
    finish(&mut app, load).await;
    assert_eq!(listed(&app), [1]);
}

#[tokio::test]
async fn a_chosen_person_stays_without_a_booking() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    act(&mut app, BookingsMsg::PersonChosen(Whose::Other(CHELL.0))).await;
    assert_eq!(listed(&app), [2]);
    act(&mut app, BookingsMsg::ProjectRemoved(CHAMBER)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
    assert_eq!(app.bookings.whose, Whose::Other(CHELL.0));
    assert_eq!(labels(&app), ["Everyone", "You", "Chell"]);
    let said = said(&app).await;
    let wanted = "Chell has no bookings here, others have at least 1. | Show everyone";
    assert!(said.ends_with(wanted), "{said}");
    act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
    assert_eq!(listed(&app), [2]);
}

/// Also while the bookings are on their way and with only own ones: the page says whose they are and
/// does not jump.
#[tokio::test]
async fn the_choice_is_shown_as_soon_as_a_project_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    let mut load = start(&mut app, BookingsMsg::ProjectChosen(CAKE));
    let mut height = 0;
    for next in ["Loading…", "Only without a note"] {
        app.bookings.whose = Whose::You;
        let you = above(&app, next).await;
        app.bookings.whose = Whose::Everyone;
        assert!(you != above(&app, next).await, "it is not there: {next}");
        height = you.len();
        finish(&mut app, std::mem::replace(&mut load, Task::none())).await;
    }
    assert_eq!(labels(&app), ["Everyone", "You"]);
    act(&mut app, BookingsMsg::ProjectRemoved(CAKE)).await;
    act(&mut app, BookingsMsg::ProjectChosen(CENTER)).await;
    let with_others = above(&app, "Only without a note").await;
    assert_eq!(with_others.len(), height, "the page jumps");
}

/// Own bookings are complete.
#[tokio::test]
async fn no_note_about_others_while_the_user_is_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = new_page(dir.path());
    act(&mut app, BookingsMsg::ProjectChosen(CAKE)).await;
    assert_eq!(listed(&app), [6]);
    assert_eq!(app.access_notes(), [""; 0]);
    act(&mut app, BookingsMsg::PersonChosen(Whose::Other(CHELL.0))).await;
    assert_eq!(app.access_notes().len(), 1);
}

/// The closed field shows the end of a long name too, in the smallest window.
#[tokio::test]
async fn long_names_are_told_apart() {
    let dir = tempfile::tempdir().unwrap();
    let mut pictures = Vec::new();
    for end in ["haugh", "craft"] {
        let name = format!("Bartholomew Rosenzweig-Featherstone{end}");
        let mut app = new_page(dir.path());
        app.harvest_user_id = None;
        drop(app.update(profile(ME.0, &name)));
        act(&mut app, BookingsMsg::ProjectChosen(CHAMBER)).await;
        pictures.push(above(&app, "Only without a note").await);
    }
    assert!(pictures[0] != pictures[1], "the names look the same");
}
