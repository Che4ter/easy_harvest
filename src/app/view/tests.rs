use crate::app::{ExtraVacationMsg, Person, Topic};
use iced::Rectangle;

use super::*;
use crate::app::Clock;
use crate::app::drawn::{shown, texts_in};
use crate::app::harvest_stub::{NOBODY, connected, entry};
use crate::logging::capture::capture_log;
use easy_harvest_core::time::Zone;
use easy_harvest_harvest::client::HarvestClient;

mod add_buttons;
mod buttons;
mod day;
mod focus;
mod fonts;
mod gallery;
mod hour_forms;
mod hour_places;
mod member_card;
mod not_loaded;
mod overtime;
mod projects;
mod rows;
mod symbols;
mod team;

#[test]
fn an_update_this_copy_cannot_install_is_told_without_a_button() {
    let state = UpdateState::AvailableByHand {
        tag: "v1.13.0-beta.2".into(),
    };
    assert_eq!(
        update_text(&state).as_deref(),
        Some(
            "Version 1.13.0-beta.2 is available. This copy cannot update itself because its folder is write-protected. Ask your IT or install it by hand."
        )
    );
    assert_eq!(update_button(&state), None);
    assert!(update_banner(&state).is_some(), "the link is there");
}

#[test]
fn nothing_is_offered_while_updates_are_switched_off() {
    assert!(update_banner(&UpdateState::SwitchedOff).is_none());
}

/// A connected app that shows the settings.
fn settings_page(dir: &std::path::Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.page = Page::Settings;
    let token = easy_harvest_core::secret::ApiToken::new("t");
    app.client = HarvestClient::for_stub(&token, "1", "http://127.0.0.1:9").ok();
    app
}

#[tokio::test]
async fn every_notice_is_drawn_and_one_that_can_be_closed_has_its_button() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let quiet = shown(&app).await;
    app.token_notice = Some("the store is locked".into());
    app.notices
        .add(Topic::EntrySave(1), "the entry was not saved");
    app.update_state = UpdateState::Available {
        tag: "v9.0.0".into(),
        assets: None,
    };
    let texts = shown(&app).await;
    for notice in [
        "the store is locked",
        "the entry was not saved",
        "Update available: v9.0.0",
    ] {
        assert!(!quiet.iter().any(|text| text == notice), "{quiet:?}");
        assert!(
            texts.iter().any(|text| text == notice),
            "{notice}: {texts:?}"
        );
    }
    // The store stays locked, so its notice stays too.
    let crosses = |texts: &[String]| texts.iter().filter(|text| *text == "×").count();
    assert_eq!(crosses(&texts), 1, "{texts:?}");

    app.old_token_notice = Some("create a new token".into());
    let texts = shown(&app).await;
    assert!(texts.iter().any(|text| text == "create a new token"));
    assert_eq!(crosses(&texts), 2, "{texts:?}");
}

/// The settings say who looks after updates while the IT of the company does.
#[tokio::test]
async fn the_settings_show_who_manages_the_updates() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = settings_page(dir.path());
    let parts = ["Updates are managed by your IT.", "Receive test versions"];
    for (state, expected) in [
        (UpdateState::SwitchedOff, [true, false]),
        (UpdateState::Idle, [false, true]),
    ] {
        app.update_state = state;
        let texts = shown(&app).await;
        let found = parts.map(|part| texts.iter().any(|text| text == part));
        assert_eq!(found, expected, "{texts:?}");
    }
}

/// Smaller, the settings are cut off; a new window shows all pages on one line.
#[tokio::test]
async fn a_window_starts_large_enough_and_cannot_be_made_too_small() {
    let window = crate::app::window_settings();
    let smallest = window.min_size.unwrap();
    assert_eq!((smallest.width, smallest.height), (480.0, 480.0));
    let texts = texts_in(nav_bar(&Page::Day, true, false), window.size.width).await;
    let line = texts[0].1.y.to_bits();
    assert!(
        texts.iter().all(|(_, text)| text.y.to_bits() == line),
        "{texts:?}"
    );
}

/// Every label is as wide as in a wide window, inside the bar and beside the others; there are at
/// most two lines, with the settings at the end of the last one.
#[tokio::test]
async fn all_navigation_buttons_are_fully_visible() {
    let window = crate::app::window_settings();
    let smallest = window.min_size.map_or(window.size.width, |s| s.width);
    for (is_team_lead, count) in [(false, 7), (true, 8)] {
        let bar = || nav_bar(&Page::Day, is_team_lead, false);
        let size = |(_, text): &(_, Rectangle)| (text.width.to_bits(), text.height.to_bits());
        let wide: Vec<_> = texts_in(bar(), 2000.0).await.iter().map(size).collect();
        assert_eq!(wide.len(), count);
        let widths = (0u8..100).map(|step| smallest + 2.0 * f32::from(step));
        for width in widths.chain([window.size.width]) {
            let texts = texts_in(bar(), width).await;
            let case = format!("{width} wide, team lead {is_team_lead}: {texts:?}");
            assert_eq!(texts.iter().map(size).collect::<Vec<_>>(), wide, "{case}");
            let lines: std::collections::BTreeSet<_> =
                texts.iter().map(|t| t.1.y.to_bits()).collect();
            assert!(lines.len() <= 2, "{case}");
            let (label, settings) = texts.last().unwrap();
            assert_eq!(label, "Settings", "{case}");
            let last = |(_, t): &(_, Rectangle)| {
                t.y <= settings.y && t.center_x() <= settings.center_x() + 1.0
            };
            assert!(texts.iter().all(last), "{case}");
            for (i, (_, text)) in texts.iter().enumerate() {
                assert!(text.x >= 0.0 && text.x + text.width <= width, "{case}");
                let mut others = texts.iter().skip(i + 1);
                assert!(!others.any(|(_, other)| text.intersects(other)), "{case}");
            }
        }
    }
}

/// On two lines the buttons are below each other.
#[tokio::test]
async fn two_lines_of_pages_have_the_same_columns() {
    let texts = texts_in(nav_bar(&Page::Bookings, true, false), 480.0).await;
    let center = |label: &str| {
        let (_, text) = texts.iter().find(|(text, _)| text == label).unwrap();
        text.center_x().round()
    };
    for (above, below) in [
        ("Day", "Projects"),
        ("Vacation", "Bookings"),
        ("Overtime", "Team"),
        ("Billable", "Settings"),
    ] {
        assert!((center(above) - center(below)).abs() <= 1.0, "{texts:?}");
    }
}

/// An app that shows `entries` as those of the day and as the vacation of the year.
fn with_entries(dir: &std::path::Path, days: &[&str]) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.settings.holiday_task_ids = vec![99];
    app.vacation.year = app.now.date().year();
    let entries = (1..)
        .zip(days)
        .map(|(id, day)| entry(id, day, 8.2, 99, false));
    app.vacation.entries = entries.collect();
    app.entries = app.vacation.entries.clone();
    app.recompute_vacation_summary();
    app
}

/// The bounds of each `wanted` text of the page.
async fn bounds_of(app: &EasyHarvest, wanted: impl Fn(&str) -> bool) -> Vec<Rectangle> {
    let texts = texts_in(app.view(window::Id::unique()), 520.0).await;
    let wanted = texts.into_iter().filter(|(text, _)| wanted(text));
    wanted.map(|(_, bounds)| bounds).collect()
}

#[tokio::test]
async fn the_lines_of_an_entry_start_below_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let app = with_entries(dir.path(), &["2025-01-15"]);
    let name = format!(
        "{} › {}",
        app.entries[0].client.name, app.entries[0].project.name
    );
    let title = bounds_of(&app, |text| text == name).await;
    let task = bounds_of(&app, |text| text == app.entries[0].task.name).await;
    assert_eq!((title.len(), task.len()), (1, 1));
    assert_eq!(title[0].x, task[0].x);
}

/// The words of both forms and of the rows below them.
#[tokio::test]
async fn the_cards_of_the_vacation_page_have_the_same_margin() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = rows::vacation(dir.path());
    for message in [
        ExtraVacationMsg::DaysChanged("5".into()),
        ExtraVacationMsg::NoteChanged("cake".into()),
        ExtraVacationMsg::Save,
        ExtraVacationMsg::Open(Person::Own),
    ] {
        drop(app.update(Message::ExtraVacation(message)));
    }
    let words = ["From", "Vacation task", "Note", "+5.00 days"];
    let found = bounds_of(&app, |text| words.contains(&text)).await;
    let starts: Vec<_> = found.iter().map(|at| at.x).collect();
    assert_eq!(starts, [starts[0]; 4]);
}

#[tokio::test]
async fn a_vacation_row_with_the_delete_cross_is_as_high_as_one_without() {
    let dir = tempfile::tempdir().unwrap();
    let days = ["2025-01-02", "2025-01-03", "2025-06-02", "2025-06-03"];
    let mut app = with_entries(dir.path(), &days);
    for entry in &mut app.vacation.entries {
        entry.notes = None;
    }
    app.page = Page::Vacation;
    assert_eq!(bounds_of(&app, |text| text == "×").await.len(), 2);
    let rows = bounds_of(&app, |text| text.starts_with("1 day")).await;
    let steps: Vec<f32> = rows.windows(2).map(|two| two[1].y - two[0].y).collect();
    assert_eq!(steps.len(), 3);
    let even = steps.iter().all(|step| (step - steps[0]).abs() < 0.01);
    assert!(even, "{steps:?}");
}

#[tokio::test]
async fn the_numbers_are_in_the_middle_of_their_boxes() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = with_entries(dir.path(), &["2025-01-02"]);
    app.page = Page::Vacation;
    // The second of three equal boxes is in the middle of the window.
    let planned = bounds_of(&app, |text| text == "Planned").await;
    let middle = planned[0].x + planned[0].width / 2.0;
    assert!((middle - 260.0).abs() <= 1.0, "{planned:?}");
}

const UNKNOWN_ZONE_START: &str = "The time zone of this computer is not known";

/// Times then count as UTC, one or two hours off here.
#[tokio::test]
async fn an_unknown_time_zone_is_told_as_long_as_it_is_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    let is_told = |texts: Vec<String>| texts.iter().any(|t| t.starts_with(UNKNOWN_ZONE_START));
    assert!(!is_told(shown(&app).await));

    let utc = app.clock.clone();
    let log = capture_log(|| {
        app.clock = Clock::FixedIn(app.now_stamp, Zone::unknown());
        app.refresh_now();
        app.refresh_now();
    });
    assert_eq!(log.matches("time zone").count(), 1, "{log}");
    assert!(is_told(shown(&app).await));

    app.clock = utc;
    app.refresh_now();
    assert!(!is_told(shown(&app).await));
}

#[tokio::test]
async fn the_settings_say_that_there_is_no_log() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.page = Page::Settings;
    let line = "There is no log file: the system names no folder for it.";
    app.settings_form.log_problem = Some(line.into());
    assert!(shown(&app).await.iter().any(|t| t == line));
}

#[tokio::test]
async fn a_month_without_billable_hours_shows_no_minus() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = not_loaded::opened(dir.path(), &Page::Billable);
    let mut booked = entry(1, "2025-01-15", 8.0, 1, false);
    booked.billable = false;
    let answer = not_loaded::billable(&app, Ok(vec![booked]));
    drop(app.update(answer));
    let texts = shown(&app).await;
    let has_share = |text: &String| text.contains("of all hours are billable");
    assert!(texts.iter().any(has_share), "{texts:?}");
    let wrong: Vec<_> = texts.iter().filter(|text| text.contains("-0")).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// The picker of the day page and of a template finds what every other search finds.
#[tokio::test]
async fn a_project_is_found_with_and_without_its_accent() {
    for (name, typed) in [("Z\u{fc}rich", "zurich t1"), ("Zurich", "Z\u{dc}RICH")] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = connected(dir.path(), NOBODY);
        app.assignments = vec![crate::app::harvest_stub::assignment(10, name, 1)];
        app.recompute_project_options();
        app.settings_form.cached_task_list = vec![(1, "T1".into(), name.into())];
        let found = format!("C > {name} \u{2014} T1");
        for msg in [
            crate::app::EntryMsg::ShowForm,
            crate::app::EntryMsg::ProjectQueryChanged(typed.into()),
        ] {
            drop(app.update(crate::app::harvest_stub::entry_msg(msg)));
        }
        let texts = shown(&app).await;
        assert!(texts.contains(&found), "entry, {typed}: {texts:?}");

        app.page = Page::Settings;
        for msg in [
            crate::app::SettingsMsg::TemplateAddOpen,
            crate::app::SettingsMsg::TemplateAddProjectQueryChanged(typed.into()),
        ] {
            drop(app.update(Message::Settings(msg)));
        }
        let texts = shown(&app).await;
        assert!(texts.contains(&found), "template, {typed}: {texts:?}");
    }
}

/// The lines between the figures of the Overtime page were drawn in the colour of their card.
#[tokio::test]
async fn the_lines_on_the_overtime_page_can_be_seen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = not_loaded::opened(dir.path(), &Page::Stats);
    let answer = not_loaded::overtime(&app);
    drop(app.update(answer));
    let size = iced::Size::new(520.0, 2000.0);
    let drawn = crate::app::drawn::draw(app.view(iced::window::Id::unique()), size).await;
    let is_line = |at: &&iced::Rectangle| (at.height - 1.0).abs() < 0.1 && at.width > 200.0;
    let lines: Vec<_> = drawn.boxes().iter().filter(is_line).collect();
    assert!(!lines.is_empty(), "{:?}", drawn.texts);
    for line in lines {
        let at = line.snap().unwrap();
        let row = |y: u32| &drawn.picture[usize::try_from(y).unwrap()];
        let x = usize::try_from(at.x + at.width / 2).unwrap();
        assert_ne!(row(at.y)[x], row(at.y - 2)[x], "{line:?}");
    }
}

/// A bar of 0 % has the colour of the card it is on, so only its outline is seen.
#[tokio::test]
async fn the_empty_bar_of_a_project_on_the_billable_page_can_be_seen() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = not_loaded::opened(dir.path(), &Page::Billable);
    let entries = vec![entry(1, "2025-01-15", 1.5, 1, false)];
    let answer = not_loaded::billable(&app, Ok(entries));
    drop(app.update(answer));
    let size = iced::Size::new(520.0, 2000.0);
    let drawn = crate::app::drawn::draw(app.view(iced::window::Id::unique()), size).await;
    let is_bar = |at: &&iced::Rectangle| (at.height - 4.0).abs() < 0.1 && at.width > 200.0;
    let bar = drawn.boxes().iter().find(is_bar).unwrap().snap().unwrap();
    let row = |y: u32| &drawn.picture[usize::try_from(y).unwrap()];
    let x = usize::try_from(bar.x + bar.width / 2).unwrap();
    let (card, outline) = (row(bar.y - 2)[x][0], row(bar.y)[x][0]);
    assert!(outline.abs_diff(card) > 20, "{card} {outline}");
}
