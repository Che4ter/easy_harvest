//! Extra vacation days in a folder that other computers and older versions use too.

use super::*;
use crate::app::NavMsg;
use crate::app::drawn::texts_in;

const EVERYONE: [Person; 2] = [Person::Own, SAM];

/// 5 days in 2025.
fn give(app: &mut EasyHarvest, who: Person) {
    app.change_history(|history| {
        let extra = &mut entry_mut(history, who).unwrap().extra_vacation;
        extra.add(2025, 5.0, "gift".into());
    })
    .unwrap();
}

/// v1.13.0 does not know the history file; the carryover it writes into its own file is ignored.
#[test]
fn a_save_by_v1_13_0_leaves_them_alone() {
    let dir = old_folder();
    let mut app = started(dir.path());
    for who in EVERYONE {
        give(&mut app, who);
    }
    let history = read(dir.path(), HISTORY);
    std::fs::write(dir.path().join("settings.json"), SETTINGS).unwrap();
    std::fs::write(dir.path().join("team_settings.json"), TEAM).unwrap();
    edit(dir.path(), "settings.json", |settings| {
        settings["carryover"]["2025"]["holiday_hours"] = 0.0.into();
    });

    let app = started_on(dir.path(), d(2025, 1, 20));
    assert_eq!(app.error_banner, None);
    assert_eq!(read(dir.path(), HISTORY), history);
    // 25 + 5 carried + 5, and 20 + 3 + 5.
    for (who, days) in [(Person::Own, 35.0), (SAM, 28.0)] {
        let total = app.vacation_entitlement(who, 2025).unwrap();
        assert!((total - days).abs() < 1e-9, "{who:?}: {total}");
    }
    let settings = String::from_utf8(read(dir.path(), "settings.json")).unwrap();
    assert!(!settings.contains("extra"), "{settings}");
}

/// No year is calculated for days of this year, so only the changed list says that the card is old.
#[test]
fn days_added_on_another_computer_load_the_card_of_the_member_again() {
    let dir = old_folder();
    drop(started(dir.path()));
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    for app in [&mut here, &mut there] {
        for who in EVERYONE {
            calculate(app, who, &[2025]);
        }
    }
    here.page = Page::Team;
    here.window_id = Some(iced::window::Id::unique());
    let requests = |app: &EasyHarvest| app.team.last_card_request;
    let look = |app: &mut EasyHarvest| send(app, Message::TrayToggle);
    look(&mut here);
    let before = requests(&here);
    look(&mut here);
    assert_eq!(requests(&here), before, "nothing changed");
    give(&mut there, SAM);
    look(&mut here);
    assert_eq!(requests(&here), before + 1);
}

#[test]
fn days_added_on_another_computer_are_on_the_vacation_page_when_it_opens() {
    let dir = old_folder();
    drop(started(dir.path()));
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    give(&mut there, Person::Own);
    here.vacation.year = 2025;
    send(&mut here, Message::Nav(NavMsg::PageChanged(Page::Vacation)));
    let extra = here.vacation.summary.as_ref().unwrap().extra_days;
    assert_eq!(extra, 5.0);
}

// ── The form ─────────────────────────────────────────────────────────────────

pub(super) fn act(app: &mut EasyHarvest, msg: ExtraVacationMsg) -> Task<Message> {
    app.update(Message::ExtraVacation(msg))
}

/// Opens the form, fills it in and saves. Returns how many tasks that started.
fn enter(app: &mut EasyHarvest, who: Person, days: &str, note: &str) -> usize {
    drop(act(app, ExtraVacationMsg::Open(who)));
    fill_and_save(app, days, note)
}

pub(super) fn fill_and_save(app: &mut EasyHarvest, days: &str, note: &str) -> usize {
    drop(act(app, ExtraVacationMsg::DaysChanged(days.into())));
    drop(act(app, ExtraVacationMsg::NoteChanged(note.into())));
    act(app, ExtraVacationMsg::Save).units()
}

pub(super) fn error(app: &EasyHarvest, who: Person) -> Option<String> {
    app.extra_vacation_form(who)
        .expect("the form is open")
        .error
        .clone()
}

/// The user's vacation page of `year`.
fn page_of(dir: &Path, year: i32) -> EasyHarvest {
    let mut app = started(dir);
    app.page = Page::Vacation;
    app.vacation.year = year;
    app.recompute_vacation_summary();
    app
}

/// The entries of `who` for `year` in the file, as id, days and note.
pub(super) fn in_file(dir: &Path, who: Person, year: i32) -> Vec<(u64, f64, String)> {
    let file = easy_harvest_store::pensum_history::load(dir).0;
    let person = super::super::entry(&file, who);
    let entries = person.unwrap().extra_vacation.of_year(year);
    entries
        .iter()
        .map(|entry| (entry.id, entry.days, entry.note.clone()))
        .collect()
}

/// All days and the extra ones among them on the vacation page.
fn days_on_page(app: &EasyHarvest) -> (f64, f64) {
    let summary = app.vacation.summary.as_ref().unwrap();
    ((summary.total_days * 1e6).round() / 1e6, summary.extra_days)
}

#[test]
fn days_of_this_year_count_at_once_until_they_are_deleted() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    // From now on a job would take last year again.
    send(&mut app, Message::Settings(SettingsMsg::CarryoverReset));
    calculate(&mut app, Person::Own, &[2025]);
    assert_eq!(days_on_page(&app), (29.0, 0.0));
    let jobs = enter(&mut app, Person::Own, "5", " ten years of testing ");
    assert_eq!(jobs, 0);
    let entry = (0, 5.0, "ten years of testing".to_owned());
    assert_eq!(in_file(dir.path(), Person::Own, 2025), [entry]);
    assert!(app.extra_vacation_form(Person::Own).is_none(), "it closes");
    assert_eq!(days_on_page(&app), (34.0, 5.0));

    let job = act(&mut app, ExtraVacationMsg::Delete(Person::Own, 0));
    assert_eq!(in_file(dir.path(), Person::Own, 2025), []);
    assert_eq!(days_on_page(&app), (29.0, 0.0));
    assert_eq!(job.units(), 0);
    assert_eq!(app.error_banner, None);
}

#[test]
fn days_of_a_past_year_calculate_the_years_after_it() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2024);
    let jobs = enter(&mut app, Person::Own, "5", "ten years of testing");
    assert_eq!(jobs, 1);
    assert_eq!(in_file(dir.path(), Person::Own, 2024).len(), 1);
    assert!(app.is_carryover_updating(Person::Own));
    calculate(&mut app, Person::Own, &[2025]);
    assert!(!app.is_carryover_updating(Person::Own));

    drop(act(&mut app, ExtraVacationMsg::Delete(Person::Own, 0)));
    assert_eq!(in_file(dir.path(), Person::Own, 2024), []);
    assert!(app.is_carryover_updating(Person::Own));
}

/// A double click on the button, or Enter twice.
#[test]
fn saving_twice_adds_one_entry() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    enter(&mut app, Person::Own, "5", "ten years of testing");
    drop(act(&mut app, ExtraVacationMsg::Save));
    assert_eq!(in_file(dir.path(), Person::Own, 2025).len(), 1);
    assert!(app.extra_vacation_form(Person::Own).is_none());
}

/// On the page of a later year too.
#[test]
fn a_member_gets_days_for_this_year_in_their_own_list() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2027);
    enter(&mut app, SAM, "-2,5", "fell into the acid pool");
    let entry = (0, -2.5, "fell into the acid pool".to_owned());
    assert_eq!(in_file(dir.path(), SAM, 2025), [entry]);
    for year in [2025, 2027] {
        assert_eq!(in_file(dir.path(), Person::Own, year), [], "{year}");
    }
}

#[test]
fn a_wrong_input_is_told_until_something_is_typed() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    let before = state_of(dir.path());
    let days =
        "Enter a number of days other than 0 with at most two decimals, for example 5 or -2.5.";
    let note = "Enter a note, for example service anniversary.";
    drop(act(&mut app, ExtraVacationMsg::Open(Person::Own)));
    for (typed_days, typed_note, text) in [("many", "cake", days), ("5", " ", note)] {
        fill_and_save(&mut app, typed_days, typed_note);
        assert_eq!(error(&app, Person::Own).as_deref(), Some(text));
        for typed in [ExtraVacationMsg::DaysChanged, ExtraVacationMsg::NoteChanged] {
            drop(act(&mut app, ExtraVacationMsg::Save));
            assert_eq!(error(&app, Person::Own).as_deref(), Some(text));
            drop(act(&mut app, typed(typed_days.into())));
            assert_eq!(error(&app, Person::Own), None);
            fill_and_save(&mut app, typed_days, typed_note);
        }
    }
    assert_eq!(state_of(dir.path()), before);
}

#[test]
fn a_past_year_needs_the_first_work_day() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings.as_object_mut().unwrap().remove("first_work_day");
    });
    let mut app = page_of(dir.path(), 2024);
    enter(&mut app, Person::Own, "5", "cake");
    let text = "Enter the day under \u{201c}Counts from\u{201d} in the settings first. Without it nothing is carried over from a past year.";
    assert_eq!(error(&app, Person::Own).as_deref(), Some(text));
    assert_eq!(in_file(dir.path(), Person::Own, 2024), []);
    app.vacation.year = 2025;
    enter(&mut app, Person::Own, "5", "cake");
    assert_eq!(in_file(dir.path(), Person::Own, 2025).len(), 1);
}

#[test]
fn a_failed_save_changes_nothing_and_says_why() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    give(&mut app, Person::Own);
    app.recompute_vacation_summary();
    let list = app.extra_vacation(Person::Own).cloned();
    super::unusable::break_history(dir.path(), "unreadable");
    enter(&mut app, Person::Own, "3", "cake");
    let form = app.extra_vacation_form(Person::Own).unwrap();
    assert_eq!((&*form.days_input, &*form.note_input), ("3", "cake"));
    let error = form.error.clone().unwrap();
    assert!(error.starts_with("Save failed: "), "{error}");
    assert_eq!(app.extra_vacation(Person::Own).cloned(), list);

    app.error_banner = None;
    let job = act(&mut app, ExtraVacationMsg::Delete(Person::Own, 0));
    assert_eq!(job.units(), 0);
    assert_eq!(app.extra_vacation(Person::Own).cloned(), list);
    assert_eq!(days_on_page(&app), (35.0, 5.0));
    let banner = app.error_banner.unwrap();
    assert!(
        banner.starts_with("Failed to save the pensum history: "),
        "{banner}"
    );
}

#[test]
fn a_history_that_cannot_be_used_is_not_written() {
    for way in super::unusable::WAYS {
        let dir = super::unusable::folder(way);
        let mut app = page_of(dir.path(), 2025);
        let before = super::unusable::at_history(dir.path());
        for who in EVERYONE {
            enter(&mut app, who, "5", "cake");
            let expected = format!("Save failed: {}", super::unusable::notice(way));
            assert_eq!(error(&app, who), Some(expected), "{way}");
        }
        assert_eq!(super::unusable::at_history(dir.path()), before, "{way}");
    }
}

/// While the settings are defaults nothing is known of the user.
#[test]
fn without_a_profile_nothing_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = page_of(dir.path(), 2025);
    app.pensum.set_settings_known(false);
    enter(&mut app, Person::Own, "5", "cake");
    let text = "Save your work profile first.";
    assert_eq!(error(&app, Person::Own).as_deref(), Some(text));
}

#[test]
fn removing_a_member_closes_their_form_only() {
    let dir = old_folder();
    for (who, stays) in [(Person::Own, true), (SAM, false)] {
        let mut app = page_of(dir.path(), 2025);
        drop(act(&mut app, ExtraVacationMsg::Open(who)));
        assert!(app.extra_vacation_form(who).is_some(), "{who:?}");
        send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
        assert_eq!(app.extra_vacation_form(who).is_some(), stays, "{who:?}");
        std::fs::write(dir.path().join("team_settings.json"), TEAM).unwrap();
    }
}

#[test]
fn viewing_a_member_changes_no_day_of_the_user() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    give(&mut app, Person::Own);
    drop(act(&mut app, ExtraVacationMsg::Open(Person::Own)));
    let open = app.pensum.edit.clone();
    send(&mut app, Message::Team(TeamMsg::ImpersonationStart(9)));
    assert!(app.pensum.edit.is_none(), "it closes");
    let before = read(dir.path(), HISTORY);

    enter(&mut app, Person::Own, "5", "cake");
    assert!(app.pensum.edit.is_none(), "it does not open");
    app.pensum.edit = open;
    fill_and_save(&mut app, "5", "cake");
    drop(act(&mut app, ExtraVacationMsg::Delete(Person::Own, 0)));
    assert_eq!(read(dir.path(), HISTORY), before);
}

#[test]
fn a_member_removed_elsewhere_gets_no_days() {
    let gone = "Sam was removed on another computer, so nothing was changed for them.";
    let changes: [fn(&mut EasyHarvest); 3] = [
        // Nobody has to correct an input for them.
        |app| {
            fill_and_save(app, "many", "cake");
        },
        |app| {
            fill_and_save(app, "5", "cake");
        },
        |app| drop(act(app, ExtraVacationMsg::Delete(SAM, 0))),
    ];
    for change in changes {
        let dir = old_folder();
        drop(started(dir.path()));
        let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
        give(&mut here, SAM);
        drop(act(&mut here, ExtraVacationMsg::Open(SAM)));
        send(&mut there, Message::Team(TeamMsg::RemoveMember(9)));
        change(&mut here);
        assert!(here.pensum.edit.is_none());
        assert_eq!(here.error_banner.as_deref(), Some(gone));
        let history = json(dir.path(), HISTORY);
        assert_eq!(history["members"], serde_json::json!({}));
    }
}

/// How the form is left, and what the user does.
type Leave<'a> = (&'a str, Box<dyn Fn(&mut EasyHarvest) + 'a>);

#[test]
fn the_form_closes_when_its_page_or_year_is_left() {
    let other = tempfile::tempdir().unwrap();
    let leave: [Leave; 7] = [
        (
            "the year before",
            Box::new(|app| send(app, Message::Vacation(VacationMsg::YearPrev))),
        ),
        (
            "the next year",
            Box::new(|app| send(app, Message::Vacation(VacationMsg::YearNext))),
        ),
        (
            "another page",
            Box::new(|app| send(app, Message::Nav(NavMsg::PageChanged(Page::Stats)))),
        ),
        (
            "log out",
            Box::new(|app| send(app, Message::Settings(SettingsMsg::Disconnect))),
        ),
        (
            "another folder",
            Box::new(|app| super::folder::go(app, other.path())),
        ),
        (
            "another form",
            Box::new(|app| send(app, Message::Pensum(PensumMsg::AddOpen(Person::Own)))),
        ),
        (
            "cancel",
            Box::new(|app| drop(act(app, ExtraVacationMsg::Cancel))),
        ),
    ];
    for (how, leave) in leave {
        let dir = old_folder();
        let mut app = page_of(dir.path(), 2025);
        give(&mut app, Person::Own);
        drop(act(&mut app, ExtraVacationMsg::Open(Person::Own)));
        assert!(app.extra_vacation_form(Person::Own).is_some(), "{how}");
        assert_eq!(app.pensum_effect(), None, "{how}");
        let before = read(dir.path(), HISTORY);
        leave(&mut app);
        assert!(app.extra_vacation_form(Person::Own).is_none(), "{how}");
        assert_eq!(read(dir.path(), HISTORY), before, "{how}");
    }
}

// ── The section ──────────────────────────────────────────────────────────────

pub(super) fn count(texts: &[String], wanted: &str) -> usize {
    texts.iter().filter(|text| *text == wanted).count()
}

#[tokio::test]
async fn the_vacation_page_lists_the_days_of_its_year() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    let empty = "No extra vacation days for 2025.";
    let texts = shown(&app).await;
    for text in ["Extra vacation days 2025", "+ Add days", empty] {
        assert_eq!(count(&texts, text), 1, "{text}: {texts:?}");
    }

    enter(&mut app, Person::Own, "5", "ten years of testing");
    enter(&mut app, Person::Own, "-2.08", "cake eaten in advance");
    let texts = shown(&app).await;
    let all = [
        "+5.00 days",
        "ten years of testing",
        "-2.08 days",
        "cake eaten in advance",
    ];
    for text in all {
        assert_eq!(count(&texts, text), 1, "{text}: {texts:?}");
    }
    assert_eq!((count(&texts, "Delete"), count(&texts, empty)), (2, 0));

    // Far below the header of the page, on the page of another year too.
    app.vacation.year = 2026;
    drop(act(&mut app, ExtraVacationMsg::Open(Person::Own)));
    let texts = shown(&app).await;
    for text in [
        "Extra vacation days 2026",
        "Days in 2026 (negative to take away)",
        "No extra vacation days for 2026.",
    ] {
        assert_eq!(count(&texts, text), 1, "{text}: {texts:?}");
    }
    assert_eq!(count(&texts, all[1]), 0);
}

#[tokio::test]
async fn the_form_is_in_the_section_with_its_error() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    drop(act(&mut app, ExtraVacationMsg::Open(Person::Own)));
    fill_and_save(&mut app, "101", "cake");
    let texts = shown(&app).await;
    for text in [
        "Days in 2025 (negative to take away)",
        "Note",
        "Enter between -100 and 100 days.",
        "Cancel",
        "Add days",
    ] {
        assert_eq!(count(&texts, text), 1, "{text}: {texts:?}");
    }
    assert_eq!(count(&texts, "+ Add days"), 0);
}

/// The second click of a double click does not close what the first one opened.
#[tokio::test]
async fn where_the_button_was_that_opens_the_form_is_nothing_to_click() {
    for (page, label, open) in [
        (
            Page::Vacation,
            "+ Add days",
            Message::ExtraVacation(ExtraVacationMsg::Open(Person::Own)),
        ),
        (
            Page::Stats,
            "+ Add Adjustment",
            Message::Stats(StatsMsg::ShowAdjForm),
        ),
        (
            Page::Settings,
            "+ Add Adjustment",
            Message::Team(TeamMsg::AdjShowForm(9)),
        ),
    ] {
        let dir = old_folder();
        let mut app = page_of(dir.path(), 2025);
        app.page = page;
        let window = iced::window::Id::unique();
        let texts = texts_in(app.view(window), 520.0).await;
        let button = texts.iter().find(|(text, _)| text == label).unwrap().1;
        send(&mut app, open);
        let texts = texts_in(app.view(window), 520.0).await;
        assert!(texts.iter().any(|(text, _)| text == "Cancel"), "{label}");
        // The padding of the button is 12 and 8 px.
        let there = texts
            .iter()
            .find(|(_, text)| text.intersects(&button.expand([8.0, 12.0])));
        assert_eq!(there, None, "{label}");
    }
}

#[tokio::test]
async fn a_viewed_member_shows_their_days_without_buttons() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2025);
    enter(&mut app, Person::Own, "5", "ten years of testing");
    enter(&mut app, SAM, "2", "held the portal gun");
    app.impersonating = Some(9);
    app.recompute_vacation_summary();
    drop(act(&mut app, ExtraVacationMsg::Open(SAM)));
    let texts = shown(&app).await;
    for text in [
        "Extra vacation days 2025",
        "+2.00 days",
        "held the portal gun",
    ] {
        assert_eq!(count(&texts, text), 1, "{text}: {texts:?}");
    }
    for text in ["+5.00 days", "+ Add days", "Add days", "Cancel", "Delete"] {
        assert_eq!(count(&texts, text), 0, "{text}: {texts:?}");
    }
}

#[tokio::test]
async fn the_vacation_page_says_that_the_carryover_is_being_updated() {
    let dir = old_folder();
    let mut app = page_of(dir.path(), 2024);
    app.vacation.is_loaded = true;
    let note = "Carryover is being updated";
    assert_eq!(count(&shown(&app).await, note), 0);
    enter(&mut app, Person::Own, "5", "ten years of testing");
    let texts = shown(&app).await;
    let at = |wanted: &str| texts.iter().position(|text| text == wanted).unwrap();
    assert!(at(note) < at("Used"), "{texts:?}");
}

/// The list is in the same file, so a new one starts without it.
#[tokio::test]
async fn a_new_history_warns_of_the_days_that_are_lost() {
    let dir = super::unusable::folder("damaged");
    let mut app = started(dir.path());
    app.page = Page::Settings;
    let texts = shown(&app).await;
    let warning = "A new history starts with the current pensum for all days. Changes and extra vacation days entered before are lost.";
    assert_eq!(count(&texts, warning), 1, "{texts:?}");
}
