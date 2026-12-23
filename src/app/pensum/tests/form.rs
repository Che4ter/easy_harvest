//! Saving and deleting in the pensum list, and when its form closes.

use super::super::super::{CurrentUserInfo, NavMsg};
use super::folder::go;
use super::*;

pub(super) fn act(app: &mut EasyHarvest, msg: PensumMsg) {
    send(app, Message::Pensum(msg));
}

pub(super) fn fill(app: &mut EasyHarvest, date: &str, percent: &str) {
    act(app, PensumMsg::DateChanged(date.into()));
    act(app, PensumMsg::PercentageChanged(percent.into()));
}

pub(super) fn add(app: &mut EasyHarvest, who: Person, date: &str, percent: &str) {
    act(app, PensumMsg::AddOpen(who));
    fill(app, date, percent);
    act(app, PensumMsg::Save);
}

pub(super) fn error(app: &EasyHarvest, who: Person) -> Option<String> {
    app.pensum_form(who)
        .expect("the form is open")
        .error
        .clone()
}

/// The changes of `who` in the file as date and percentage.
fn changes(dir: &Path, who: Person) -> Vec<(String, f64)> {
    let history = json(dir, HISTORY);
    let person = match who {
        Person::Own => &history["own"],
        Person::Member(id) => &history["members"][id.to_string()],
    };
    let changes = person["changes"].as_object().unwrap().iter();
    let mut changes: Vec<_> = changes
        .map(|(date, change)| (date.clone(), change["percentage"].as_f64().unwrap()))
        .collect();
    // A merge leaves the dates in any order.
    changes.sort_by(|a, b| a.0.cmp(&b.0));
    changes
}

fn mark(app: &EasyHarvest, who: Person) -> Option<i32> {
    app.person_pensum(who).unwrap().recalculate_from
}

// ── Saving ───────────────────────────────────────────────────────────────────

#[test]
fn a_new_change_is_saved_marked_and_calculated() {
    for who in [Person::Own, SAM] {
        let dir = old_folder();
        let mut app = started(dir.path());
        // Vacation until then is at the old pensum, the day target of today at the new one.
        add(&mut app, who, " 1.8.2024 ", "62,5");
        assert!(app.pensum_form(who).is_none(), "the form closes");
        assert_eq!(app.error_banner, None);
        assert_eq!(changes(dir.path(), who), [("2024-08-01".into(), 0.625)]);
        assert_eq!(mark(&app, who), Some(2024));
        assert!(app.is_carryover_updating(who));
        let old = match who {
            Person::Own => json(dir.path(), "settings.json"),
            Person::Member(_) => json(dir.path(), "team_settings.json")["members"][0].clone(),
        };
        assert_eq!(old["work_percentage"], 0.625);
        app.impersonating = match who {
            Person::Own => None,
            Person::Member(id) => Some(id),
        };
        app.recompute_expected_hours();
        assert!((app.cached_expected_hours - 5.125).abs() < 1e-9);
    }
}

#[test]
fn the_day_target_and_the_vacation_follow_a_save() {
    let dir = old_folder();
    let mut app = started(dir.path());
    app.vacation.entries = vec![entry(1, "2025-01-10", 4.1, 99, false)];
    app.recompute_vacation_summary();
    add(&mut app, Person::Own, "02.01.2025", "50");
    assert!((app.cached_expected_hours - 4.1).abs() < 1e-9);
    let used = app.vacation.summary.as_ref().unwrap().used_days;
    assert!((used - 1.0).abs() < 1e-9, "{used}");
}

#[test]
fn moving_a_change_removes_the_old_date_and_adds_the_new_one() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2024, 7, 1), 60.0);
    calculate(&mut app, Person::Own, &[2025]);
    act(
        &mut app,
        PensumMsg::EditOpen(Person::Own, Row::From(d(2024, 7, 1))),
    );
    let form = app.pensum_form(Person::Own).unwrap();
    assert_eq!(
        (form.date_input.as_str(), form.percentage_input.as_str()),
        ("01.07.2024", "60")
    );
    act(&mut app, PensumMsg::DateChanged("01.02.2025".into()));
    act(&mut app, PensumMsg::Save);
    assert_eq!(
        changes(dir.path(), Person::Own),
        [("2025-02-01".into(), 0.6)]
    );
    // The days since July 2024 are at the old pensum again.
    assert_eq!(mark(&app, Person::Own), Some(2024));
    assert_eq!(app.pensum_today(Person::Own), pct(80.0));
}

#[test]
fn the_start_is_edited_without_a_date() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, SAM, d(2024, 9, 1), 60.0);
    act(&mut app, PensumMsg::EditOpen(SAM, Row::Start));
    act(&mut app, PensumMsg::PercentageChanged("100".into()));
    act(&mut app, PensumMsg::Save);
    let sam = &json(dir.path(), HISTORY)["members"]["9"];
    assert_eq!(sam["initial"], 1.0);
    assert_eq!(changes(dir.path(), SAM), [("2024-09-01".into(), 0.6)]);
    assert_eq!(mark(&app, SAM), Some(2024), "from the first known year on");
}

#[test]
fn a_change_is_deleted_after_a_question() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let date = d(2024, 7, 1);
    plan(&mut app, Person::Own, date, 60.0);
    let entry = ListEntry::PensumChange(date);
    act(
        &mut app,
        PensumMsg::DeleteAsk(Person::Own, ListEntry::PensumChange(date)),
    );
    assert!(app.is_asking_to_delete(Person::Own, entry));
    assert!(!app.is_asking_to_delete(SAM, entry));
    act(&mut app, PensumMsg::Cancel);
    assert!(!app.is_asking_to_delete(Person::Own, entry));
    assert_eq!(changes(dir.path(), Person::Own).len(), 1);

    act(
        &mut app,
        PensumMsg::DeleteAsk(Person::Own, ListEntry::PensumChange(date)),
    );
    act(&mut app, PensumMsg::Delete(Person::Own, date));
    assert!(!app.is_asking_to_delete(Person::Own, entry));
    assert!(changes(dir.path(), Person::Own).is_empty());
    assert_eq!(mark(&app, Person::Own), Some(2024));
    assert!(app.is_carryover_updating(Person::Own));
    assert_eq!(json(dir.path(), "settings.json")["work_percentage"], 0.8);
}

#[test]
fn nothing_changed_closes_the_form_without_a_write_a_mark_or_a_job() {
    let dir = old_folder();
    let mut app = started(dir.path());
    app.change_history(|history| {
        let own = &mut history.own.as_mut().unwrap().pensum;
        own.initial = Percentage::new(1.0 / 3.0).unwrap();
    })
    .unwrap();
    plan(&mut app, Person::Own, d(2024, 7, 1), 60.0);
    calculate(&mut app, Person::Own, &[2025]);
    let before = state_of(dir.path());
    let number = app.carryover_jobs.last_number;
    for row in [Row::Start, Row::From(d(2024, 7, 1))] {
        act(&mut app, PensumMsg::EditOpen(Person::Own, row));
        assert_eq!(app.update(Message::Pensum(PensumMsg::Save)).units(), 0);
        assert!(app.pensum_form(Person::Own).is_none(), "{row}");
    }
    assert_eq!(state_of(dir.path()), before);
    assert_eq!(mark(&app, Person::Own), None);
    assert_eq!(app.carryover_jobs.last_number, number);
}

#[test]
fn a_change_to_the_same_pensum_is_listed_and_changes_no_year() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let before = figures(&app, Person::Own, 2025);
    add(&mut app, Person::Own, "01.07.2024", "80");
    assert_eq!(
        changes(dir.path(), Person::Own),
        [("2024-07-01".into(), 0.8)]
    );
    assert_eq!(mark(&app, Person::Own), None);
    assert_eq!(figures(&app, Person::Own, 2025), before);
}

/// The first work day moved later: the row stays and can be corrected where it is.
#[test]
fn a_change_before_the_first_work_day_can_be_edited_but_not_moved_there() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2023, 6, 1), 60.0);
    app.settings.first_work_day = Some(d(2024, 1, 1));
    let row = Row::From(d(2023, 6, 1));
    act(&mut app, PensumMsg::EditOpen(Person::Own, row));
    act(&mut app, PensumMsg::DateChanged("01.07.2023".into()));
    act(&mut app, PensumMsg::Save);
    assert!(error(&app, Person::Own).unwrap().contains("first work day"));
    fill(&mut app, "01.06.2023", "70");
    act(&mut app, PensumMsg::Save);
    assert_eq!(
        changes(dir.path(), Person::Own),
        [("2023-06-01".into(), 0.7)]
    );
}

#[test]
fn a_failed_save_keeps_the_form_and_the_history() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2024, 7, 1), 60.0);
    let history = app.person_pensum(Person::Own).cloned();
    std::fs::remove_file(dir.path().join(HISTORY)).unwrap();
    std::fs::create_dir(dir.path().join(HISTORY)).unwrap();
    let before = state_of(dir.path());
    let number = app.carryover_jobs.last_number;

    add(&mut app, Person::Own, "01.08.2024", "70");
    let failed = error(&app, Person::Own).unwrap();
    assert!(failed.starts_with("Save failed: "), "{failed}");
    let form = app.pensum_form(Person::Own).unwrap();
    assert_eq!(
        (form.date_input.as_str(), form.percentage_input.as_str()),
        ("01.08.2024", "70")
    );

    let date = d(2024, 7, 1);
    act(
        &mut app,
        PensumMsg::DeleteAsk(Person::Own, ListEntry::PensumChange(date)),
    );
    act(&mut app, PensumMsg::Delete(Person::Own, date));
    assert!(app.error_banner.unwrap().contains("pensum history"));
    assert_eq!(state_of(dir.path()), before);
    assert_eq!(app.settings.work_percentage, 0.6);
    let own = app.pensum.history.as_ref().unwrap().own.clone();
    assert_eq!(own, history);
    assert_eq!(app.carryover_jobs.last_number, number);
}

#[test]
fn without_real_settings_the_form_asks_for_the_profile_first() {
    let dir = old_folder();
    std::fs::write(dir.path().join("settings.json"), "{").unwrap();
    let mut app = started(dir.path());
    for who in [Person::Own, SAM] {
        act(&mut app, PensumMsg::EditOpen(who, Row::Start));
        act(&mut app, PensumMsg::PercentageChanged("70".into()));
        act(&mut app, PensumMsg::Save);
        let error = error(&app, who).unwrap();
        assert_eq!(error, "Save your work profile first.");
        assert_eq!(app.pensum_form(who).unwrap().percentage_input, "70");
    }
}

// ── The other computer ───────────────────────────────────────────────────────

/// Whether something changes is decided by what holds now, as the text of the form says it.
#[test]
fn a_save_writes_what_the_form_shows_although_the_row_changed_while_it_was_open() {
    let dir = old_folder();
    let mut app = started(dir.path());
    let date = d(2024, 7, 1);
    plan(&mut app, Person::Own, date, 60.0);
    for (typed, elsewhere) in [("60", 70.0), ("50", 50.0)] {
        act(&mut app, PensumMsg::EditOpen(Person::Own, Row::From(date)));
        act(&mut app, PensumMsg::PercentageChanged(typed.into()));
        plan(&mut app, Person::Own, date, elsewhere);
        let is_same = typed == "50";
        let text = app.pensum_effect().unwrap().text;
        assert_eq!(text == "No work day changes.", is_same, "{text}");
        let before = state_of(dir.path());
        act(&mut app, PensumMsg::Save);
        assert!(app.pensum_form(Person::Own).is_none());
        let share = typed.parse::<f64>().unwrap() / 100.0;
        assert_eq!(
            changes(dir.path(), Person::Own),
            [("2024-07-01".into(), share)]
        );
        assert_eq!(state_of(dir.path()) == before, is_same, "{typed}");
    }
}

#[test]
fn a_row_changed_or_deleted_on_another_computer_is_saved_by_its_date() {
    let july = d(2024, 7, 1);
    let row = Row::From(july);
    for is_deleted in [false, true] {
        let dir = old_folder();
        plan(&mut started(dir.path()), Person::Own, july, 60.0);
        let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
        act(&mut here, PensumMsg::EditOpen(Person::Own, row));
        if is_deleted {
            act(&mut there, PensumMsg::Delete(Person::Own, july));
        } else {
            act(&mut there, PensumMsg::EditOpen(Person::Own, row));
            act(&mut there, PensumMsg::PercentageChanged("90".into()));
            act(&mut there, PensumMsg::Save);
        }
        add(&mut there, Person::Own, "01.09.2024", "100");
        act(&mut here, PensumMsg::PercentageChanged("70".into()));
        act(&mut here, PensumMsg::Save);
        let both = [("2024-07-01".into(), 0.7), ("2024-09-01".into(), 1.0)];
        assert_eq!(changes(dir.path(), Person::Own), both, "{is_deleted}");
        assert_eq!(here.pensum_rows(Person::Own).len(), 3, "the merged list");
    }
}

// ── Open and closed ──────────────────────────────────────────────────────────

#[test]
fn one_form_is_open_at_a_time() {
    let dir = old_folder();
    let mut app = started(dir.path());
    act(&mut app, PensumMsg::AddOpen(Person::Own));
    act(&mut app, PensumMsg::EditOpen(SAM, Row::Start));
    assert!(app.pensum_form(Person::Own).is_none());
    assert_eq!(app.pensum_form(SAM).unwrap().percentage_input, "50");
    plan(&mut app, SAM, d(2025, 6, 1), 60.0);
    act(
        &mut app,
        PensumMsg::DeleteAsk(SAM, ListEntry::PensumChange(d(2025, 6, 1))),
    );
    assert!(app.pensum_form(SAM).is_none());
    // A row that is gone cannot be edited.
    act(
        &mut app,
        PensumMsg::EditOpen(Person::Own, Row::From(d(2025, 6, 1))),
    );
    assert!(app.pensum_form(Person::Own).is_none());
}

/// What a way to leave is called, and the way.
type Leave<'a> = (&'static str, Box<dyn Fn(&mut EasyHarvest) + 'a>);

#[test]
fn leaving_closes_the_form() {
    let other = old_folder();
    let leave: [Leave; 7] = [
        (
            "another page",
            Box::new(|app| {
                send(app, Message::Nav(NavMsg::PageChanged(Page::Vacation)));
            }),
        ),
        (
            "log out",
            Box::new(|app| {
                send(app, Message::Settings(SettingsMsg::Disconnect));
            }),
        ),
        ("another folder", Box::new(|app| go(app, other.path()))),
        (
            "the member is removed",
            Box::new(|app| {
                send(app, Message::Team(TeamMsg::RemoveMember(9)));
            }),
        ),
        (
            "the member is viewed",
            Box::new(|app| {
                send(app, Message::Team(TeamMsg::ImpersonationStart(9)));
            }),
        ),
        (
            "the wizard ends",
            Box::new(|app| {
                app.wizard_step = 2;
                send(app, Message::Settings(SettingsMsg::WizardBack));
            }),
        ),
        (
            "the history is unusable",
            Box::new(|app| {
                std::fs::write(app.settings.data_dir.join(HISTORY), "{").unwrap();
                send(app, Message::Pensum(PensumMsg::TryAgain));
                assert!(!app.has_usable_history());
            }),
        ),
    ];
    for (how, leave) in leave {
        let dir = old_folder();
        let mut app = started(dir.path());
        app.page = Page::Settings;
        act(&mut app, PensumMsg::AddOpen(SAM));
        assert!(app.pensum_form(SAM).is_some(), "{how}");
        leave(&mut app);
        assert!(app.pensum_form(SAM).is_none(), "{how}");
    }
}

#[test]
fn removing_a_member_keeps_the_form_of_somebody_else() {
    let dir = old_folder();
    let mut app = started(dir.path());
    act(&mut app, PensumMsg::AddOpen(Person::Own));
    send(&mut app, Message::Team(TeamMsg::RemoveMember(9)));
    assert!(app.pensum_form(Person::Own).is_some());
}

// ── Whose pensum ─────────────────────────────────────────────────────────────

/// The settings stay open while a member is viewed; each list keeps to its person.
#[test]
fn a_change_made_while_viewing_a_member_never_reaches_the_other_history() {
    for (who, other) in [(Person::Own, SAM), (SAM, Person::Own)] {
        let dir = old_folder();
        let mut app = started(dir.path());
        send(&mut app, Message::Team(TeamMsg::ImpersonationStart(9)));
        let untouched = app.person_pensum(other).cloned();
        add(&mut app, who, "01.08.2024", "70");
        assert_eq!(changes(dir.path(), who), [("2024-08-01".into(), 0.7)]);
        assert_eq!(app.person_pensum(other).cloned(), untouched, "{who:?}");
    }
}

#[test]
fn saving_the_profile_leaves_the_pensum_alone() {
    let dir = old_folder();
    let mut app = started(dir.path());
    plan(&mut app, Person::Own, d(2025, 1, 10), 60.0);
    // The clock went back over the change: 80 % is in force again.
    app.clock = Clock::Fixed(noon(d(2025, 1, 5)));
    app.fill_profile_form();
    app.settings_form.percentage_input = "10".into();
    app.settings_form.weekly_hours_input = "42".into();
    send(&mut app, Message::Settings(SettingsMsg::SaveProfile));
    assert_eq!(app.settings_form.profile_error, None);
    assert_eq!(json(dir.path(), HISTORY)["own"]["initial"], 0.8);
    assert_eq!(
        changes(dir.path(), Person::Own),
        [("2025-01-10".into(), 0.6)]
    );
    assert_eq!(app.settings.total_weekly_hours, 42.0);
}

// ── The wizard ───────────────────────────────────────────────────────────────

/// The app on the profile step, as a connection leaves it.
fn on_the_profile_step(dir: &Path) -> EasyHarvest {
    let mut app = started(dir);
    app.settings_form.token_input = easy_harvest_core::secret::ApiToken::new("t");
    app.settings_form.account_input = "1".into();
    let connected = SettingsMsg::Connected(Ok("Ann".into()));
    send(&mut app, Message::Settings(connected));
    let user = CurrentUserInfo {
        id: 1,
        is_admin: false,
    };
    send(&mut app, Message::CurrentUserLoaded(Ok(user)));
    assert_eq!(app.wizard_step, 2);
    app
}

fn continue_wizard(app: &mut EasyHarvest) {
    send(app, Message::Settings(SettingsMsg::WizardProfileContinue));
}

#[test]
fn the_wizard_sets_the_start_only_without_a_history() {
    let fresh = tempfile::tempdir().unwrap();
    let mut app = on_the_profile_step(fresh.path());
    assert!(app.wizard_asks_for_pensum());
    let typed = SettingsMsg::WizardPensumChanged("80".into());
    send(&mut app, Message::Settings(typed));
    assert_eq!(app.settings_form.weekly_hours_input, "32.8");
    continue_wizard(&mut app);
    assert_eq!(app.settings_form.profile_error, None);
    let own = json(fresh.path(), HISTORY)["own"].clone();
    assert_eq!(
        (&own["initial"], &own["mirrored"]),
        (&0.8.into(), &0.8.into())
    );
    assert_eq!(app.settings.total_weekly_hours, 41.0);

    let dir = old_folder();
    plan(&mut started(dir.path()), Person::Own, d(2025, 1, 10), 60.0);
    let before = changes(dir.path(), Person::Own);
    let mut app = on_the_profile_step(dir.path());
    assert!(!app.wizard_asks_for_pensum());
    assert_eq!(app.settings_form.weekly_hours_input, "24.6");
    // What an input left behind does not count.
    app.settings_form.percentage_input = "10".into();
    assert_eq!(app.wizard_full_time_week(), Some(41.0));
    continue_wizard(&mut app);
    assert_eq!(app.settings_form.profile_error, None);
    assert_eq!(json(dir.path(), HISTORY)["own"]["initial"], 0.8);
    assert_eq!(changes(dir.path(), Person::Own), before);
    assert_eq!(app.settings.total_weekly_hours, 41.0);
    assert_eq!(app.settings_form.weekly_hours_input, "41");
}

#[test]
fn the_wizard_refuses_a_pensum_out_of_range() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = on_the_profile_step(dir.path());
    for typed in ["", "0.5", "101"] {
        app.settings_form.percentage_input = typed.into();
        continue_wizard(&mut app);
        assert_eq!(
            app.settings_form.profile_error.as_deref(),
            Some("Invalid pensum (1\u{2013}100)."),
            "{typed}"
        );
        assert_eq!(app.wizard_step, 2);
    }
}

/// The wizard shows the hours of the part-time week; the buttons of the notice and the button
/// of the page fill its form again.
#[test]
fn the_wizard_keeps_the_full_time_week_when_its_form_is_filled_again() {
    let dir = old_folder();
    drop(started(dir.path()));
    let history = read(dir.path(), HISTORY);
    let try_again = Message::Pensum(PensumMsg::TryAgain);
    let start_new = Message::Pensum(PensumMsg::StartNew);
    let open_page = Message::Nav(NavMsg::PageChanged(Page::Settings));
    for (way_out, is_repaired) in [(try_again, true), (start_new, false), (open_page, true)] {
        std::fs::write(dir.path().join(HISTORY), "{").unwrap();
        let mut app = on_the_profile_step(dir.path());
        assert!(!app.has_usable_history());
        assert!(
            !app.wizard_asks_for_pensum(),
            "it is not known if there is one"
        );
        if is_repaired {
            std::fs::write(dir.path().join(HISTORY), &history).unwrap();
        }
        let name = format!("{way_out:?}");
        send(&mut app, way_out);
        assert_eq!(app.wizard_step, 2, "{name}");
        assert_eq!(app.settings_form.weekly_hours_input, "32.8", "{name}");
        continue_wizard(&mut app);
        assert_eq!(app.settings_form.profile_error, None, "{name}");
        assert_eq!(app.settings.total_weekly_hours, 41.0, "{name}");
    }
}

#[test]
fn a_change_at_midnight_does_not_move_the_full_time_week_of_the_wizard() {
    let dir = old_folder();
    plan(&mut started(dir.path()), Person::Own, d(2025, 1, 16), 50.0);
    let mut app = on_the_profile_step(dir.path());
    read_clock_on(&mut app, d(2025, 1, 16));
    assert_eq!(app.settings_form.weekly_hours_input, "20.5");
    continue_wizard(&mut app);
    assert_eq!(app.settings.total_weekly_hours, 41.0);
}
