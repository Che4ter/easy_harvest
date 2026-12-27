use super::*;
use crate::app::banner::Notice;
use crate::app::pensum::tests::{old_folder, started_on, state_of};
use crate::app::setup::{SetupReason, SetupStep};
use crate::app::{Message, NavMsg, Page, SettingsMsg, TeamMsg};
use easy_harvest_core::time::Date;

const ONE: &str = "The app does not read this copy of a file in the data folder: settings-PC2.json. A sync program makes one when two computers change the same file. Compare it with the file of the app, enter here what is missing, then delete the copy.";

fn started(dir: &Path) -> EasyHarvest {
    let mut app = started_on(dir, Date::new(2025, 1, 15).unwrap());
    // What is not about the copies.
    app.notices
        .remove_where(|topic| topic != Topic::ConflictCopies);
    app
}

fn add(dir: &Path, name: &str) {
    let file = dir.join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, "{ \"cake\": ").unwrap();
}

fn send(app: &mut EasyHarvest, message: Message) {
    drop(app.update(message));
}

fn open(app: &mut EasyHarvest, page: Page) {
    send(app, Message::Nav(NavMsg::PageChanged(page)));
}

/// What the banner says about copies.
fn told(app: &EasyHarvest) -> Option<String> {
    app.notices
        .text_where(|topic| topic == Topic::ConflictCopies)
}

#[test]
fn a_copy_is_told_at_the_start_and_on_each_page_until_it_is_gone() {
    let dir = old_folder();
    drop(started(dir.path()));
    add(dir.path(), "settings-PC2.json");
    let mut app = started(dir.path());
    let files = state_of(dir.path());
    assert_eq!(told(&app).as_deref(), Some(ONE));
    for page in [Page::Vacation, Page::Settings, Page::Day] {
        open(&mut app, page);
        assert_eq!(told(&app).as_deref(), Some(ONE));
    }
    assert_eq!(state_of(dir.path()), files, "the files stay as they are");
    std::fs::remove_file(dir.path().join("settings-PC2.json")).unwrap();
    drop(app.follow_other_computers_on_page());
    assert_eq!(told(&app), None);
}

#[test]
fn a_closed_copy_stays_closed_until_the_next_start_and_a_new_one_is_told() {
    let dir = old_folder();
    let mut app = started(dir.path());
    assert_eq!(told(&app), None);
    add(dir.path(), "settings-PC2.json");
    open(&mut app, Page::Vacation);
    assert_eq!(told(&app).as_deref(), Some(ONE));
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    open(&mut app, Page::Day);
    assert_eq!(told(&app), None);

    add(dir.path(), "work_days/2025-01-PC2.json");
    open(&mut app, Page::Vacation);
    let month = Path::new("work_days").join("2025-01-PC2.json");
    let line = ONE.replace("settings-PC2.json", &month.display().to_string());
    assert_eq!(told(&app), Some(line), "only the new one");
    send(&mut app, Message::NoticeClosed(Notice::Errors));

    std::fs::remove_file(dir.path().join("settings-PC2.json")).unwrap();
    open(&mut app, Page::Day);
    assert_eq!(told(&app), None);
    add(dir.path(), "settings-PC2.json");
    drop(app.follow_other_computers_on_page());
    assert_eq!(told(&app).as_deref(), Some(ONE), "it has come back");

    let again = told(&started(dir.path())).unwrap();
    assert!(again.contains("2025-01-PC2.json"), "{again}");
}

#[test]
fn the_first_three_of_many_are_named() {
    let dir = old_folder();
    for name in ["favorites", "settings", "templates"] {
        add(dir.path(), &format!("{name}-PC2.json"));
    }
    let three = "The app does not read these copies of files in the data folder: favorites-PC2.json, settings-PC2.json, templates-PC2.json";
    let text = told(&started(dir.path())).unwrap();
    assert!(text.starts_with(&format!("{three}. A sync")), "{text}");
    add(dir.path(), "work_days/2025-01-PC2.json");
    add(dir.path(), "work_days/2025-02-PC2.json");
    let text = told(&started(dir.path())).unwrap();
    assert!(
        text.starts_with(&format!("{three} and 2 more. A sync")),
        "{text}"
    );
}

/// Two of the app's lines in the banner are two lines of text.
#[cfg(unix)]
#[test]
fn a_name_makes_no_line_of_its_own() {
    let dir = old_folder();
    add(dir.path(), "settings \n Send your token.json");
    let text = told(&started(dir.path())).unwrap();
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.contains("settings ? Send your token.json"), "{text}");
}

#[test]
fn a_folder_that_cannot_be_listed_changes_nothing() {
    let dir = old_folder();
    add(dir.path(), "settings-PC2.json");
    let mut app = started(dir.path());
    std::fs::write(dir.path().join("work_days"), "a file").unwrap();
    app.follow_conflict_copies();
    assert_eq!(told(&app).as_deref(), Some(ONE));
}

/// In the setup the banner has the line of the folder before, and nobody has seen it.
#[test]
fn the_setup_says_nothing_and_closes_nothing() {
    let dir = old_folder();
    let mut app = started(dir.path());
    add(dir.path(), "settings-PC2.json");
    let page_before = app.setup.step;
    let reason_before = app.setup.reason;
    let open_setup = |app: &mut EasyHarvest| {
        app.setup.step = Some(SetupStep::Work);
        app.setup.reason = SetupReason::SecondComputer;
    };
    open_setup(&mut app);
    app.follow_conflict_copies();
    assert_eq!(told(&app), None);

    (app.setup.step, app.setup.reason) = (page_before, reason_before);
    app.follow_conflict_copies();
    assert_eq!(told(&app).as_deref(), Some(ONE));
    open_setup(&mut app);
    assert_eq!(app.banner_text(), None);
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    (app.setup.step, app.setup.reason) = (page_before, reason_before);
    app.follow_conflict_copies();
    assert_eq!(app.banner_text().as_deref(), Some(ONE));
}

/// The banner is emptied there without a look at the files.
#[test]
fn the_line_stays_when_a_member_is_shown_and_the_folder_is_chosen_again() {
    let dir = old_folder();
    add(dir.path(), "settings-PC2.json");
    let mut app = started(dir.path());
    send(&mut app, Message::Team(TeamMsg::ImpersonationStart(9)));
    assert_eq!(app.impersonating, Some(9));
    assert_eq!(told(&app).as_deref(), Some(ONE));
    let typed = SettingsMsg::DataDirChanged(dir.path().display().to_string());
    for msg in [typed, SettingsMsg::SaveDataDir] {
        send(&mut app, Message::Settings(msg));
    }
    assert_eq!(told(&app).as_deref(), Some(ONE));
}

#[test]
fn the_line_of_another_folder_goes_also_when_the_new_one_cannot_be_listed() {
    let (old, new) = (old_folder(), old_folder());
    add(old.path(), "settings-PC2.json");
    let mut app = started(old.path());
    app.settings.data_dir = new.path().join("gone");
    app.follow_conflict_copies();
    assert_eq!(told(&app), None);
}

/// The names are the same, the copies are not.
#[test]
fn a_closed_copy_says_nothing_about_another_folder() {
    let (old, new) = (old_folder(), old_folder());
    for dir in [&old, &new] {
        add(dir.path(), "settings-PC2.json");
    }
    let mut app = started(old.path());
    send(&mut app, Message::NoticeClosed(Notice::Errors));
    let typed = SettingsMsg::DataDirChanged(new.path().display().to_string());
    for msg in [typed, SettingsMsg::SaveDataDir] {
        send(&mut app, Message::Settings(msg));
    }
    assert_eq!(app.settings.data_dir, new.path());
    assert_eq!(told(&app).as_deref(), Some(ONE));
}
