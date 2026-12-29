//! What another computer wrote into the facts file while this one runs.

use super::form::{act, fill};
use super::*;
use crate::app::tests::known::facts_in;
use crate::app::{AccountRequest, NavMsg, VacationForm};

const LOST: &str = "The file employment.json cannot be read right now, so changes of another computer do not arrive. The app goes on with what it knows and tries again when you open a page.";

/// Two computers that opened the same folder.
pub(super) fn two_computers() -> (tempfile::TempDir, EasyHarvest, EasyHarvest) {
    let dir = old_folder();
    drop(started(dir.path()));
    let [here, there] = [(); 2].map(|()| started(dir.path()));
    (dir, here, there)
}

/// Enters `percent` from `date` on for the user and saves it.
fn enter(app: &mut EasyHarvest, date: &str, percent: &str) {
    act(app, PensumMsg::AddOpen(Person::Own));
    fill(app, date, percent);
    act(app, PensumMsg::Save);
    assert!(app.pensum.edit.is_none(), "saved");
}

fn open(app: &mut EasyHarvest, page: Page) {
    send(app, Message::Nav(NavMsg::PageChanged(page)));
}

/// A moment at which the facts file is taken over.
pub(super) type Moment = (&'static str, fn(&mut EasyHarvest));

pub(super) const MOMENTS: [Moment; 4] = [
    ("midnight", |app| {
        read_clock_on(app, app.now.date().add_days(1).unwrap());
    }),
    ("a page is opened", |app| open(app, Page::Vacation)),
    ("the closed window is opened", |app| {
        app.window_id = None;
        send(app, Message::TrayToggle);
    }),
    ("the window is brought to the front", |app| {
        app.window_id = Some(iced::window::Id::unique());
        send(app, Message::TrayToggle);
    }),
];

fn target(app: &EasyHarvest) -> f64 {
    (app.target() * 100.0).round() / 100.0
}

/// The sequence of the final review: planned on one computer while the other one runs on.
#[test]
fn a_change_planned_there_holds_here_from_its_day_on() {
    let (_dir, mut here, mut there) = two_computers();
    enter(&mut there, "20.01.2025", "60");
    for (day, share, hours) in [(16, 0.8, 6.56), (20, 0.6, 4.92), (27, 0.6, 4.92)] {
        read_clock_on(&mut here, d(2025, 1, day));
        assert_eq!(target(&here), hours, "{day} January");
        let today = here.known_pensum(Person::Own).share();
        assert_eq!(today, share, "{day} January");
        assert_eq!(here.notices.text(), None);
    }
    here.vacation.form = Some(VacationForm {
        from_input: "03.02.2025".into(),
        to_input: "07.02.2025".into(),
        ..VacationForm::default()
    });
    let planned = here.planned_vacation().unwrap().to_string();
    assert!(planned.contains("24.60h"), "{planned}");
}

#[test]
fn a_change_of_today_follows_at_each_moment_without_a_write() {
    for (moment, follow) in MOMENTS {
        let (dir, mut here, mut there) = two_computers();
        enter(&mut there, "10.01.2025", "60");
        let written = state_of(dir.path());
        here.vacation.entries = vec![entry(1, "2025-01-10", 4.92, 99, false)];
        follow(&mut here);
        assert_eq!(target(&here), 4.92, "{moment}");
        let vacation = shown_vacation(&here).unwrap();
        assert!((vacation.used_days - 1.0).abs() < 1e-9, "{moment}");
        assert_eq!(here.notices.text(), None, "{moment}");
        assert_eq!(state_of(dir.path()), written, "{moment}");
    }
}

#[test]
fn a_change_of_a_member_follows_too() {
    for (moment, follow) in MOMENTS {
        let (_dir, mut here, mut there) = two_computers();
        drop(set_in_force(&mut there, SAM, "60"));
        here.page = Page::Team;
        follow(&mut here);
        assert_eq!(here.known_pensum(SAM).share(), 0.6, "{moment}");
    }
}

#[test]
fn nothing_is_written_when_nothing_changed() {
    for (moment, follow) in MOMENTS {
        let (dir, mut here, _) = two_computers();
        let written = state_of(dir.path());
        follow(&mut here);
        assert_eq!(state_of(dir.path()), written, "{moment}");
    }
}

/// Nothing is read from Harvest again for it: the balance is calculated for each drawing.
#[test]
fn the_balance_follows_without_a_request() {
    for (moment, follow) in MOMENTS {
        let (_dir, mut here, mut there) = two_computers();
        (here.client, here.harvest_user_id) = (Some(client(NOBODY)), Some(1));
        drop(here.load_stats());
        overtime_arrives(&mut here, &[entry(1, "2025-01-10", 8.2, 1, false)]);
        let balance = |app: &EasyHarvest| shown_year(app).unwrap().balance.total_balance;
        let before = balance(&here);
        enter(&mut there, "10.01.2025", "60");
        assert_eq!(balance(&here), before, "{moment}");
        follow(&mut here);
        // Friday to Wednesday with 1.64 h less each. Thursday does not count after midnight: the
        // bookings are of Wednesday.
        let found = balance(&here) - before;
        assert!((found - 4.0 * 1.64).abs() < 1e-9, "{moment}: {found}");
        assert!(!here.is_running(AccountRequest::Overtime), "{moment}");
    }
}

/// Something else is saved, and that save already reads the change: the look at the file finds
/// nothing new afterwards.
#[test]
fn a_change_that_came_in_through_a_save_follows_too() {
    for (moment, follow) in MOMENTS {
        let (_dir, mut here, mut there) = two_computers();
        here.vacation.entries = vec![entry(1, "2025-01-10", 4.92, 99, false)];
        enter(&mut there, "10.01.2025", "60");
        assert!(here.change_facts_or_warn(SAM, |sam| {
            sam.extra_vacation.add(2025, 1.0, "cake".into());
        }));
        assert_eq!(here.known_pensum(Person::Own).share(), 0.6, "{moment}");
        let used = shown_vacation(&here).unwrap().used_days;
        assert!((used - 1.0).abs() < 1e-9, "{moment}: {used}");
        follow(&mut here);
        assert_eq!(target(&here), 4.92, "{moment}");
    }
}

/// The form was opened before the change arrived: it stays, and its check knows the change.
#[test]
fn an_open_form_meets_the_change() {
    let (_dir, mut here, mut there) = two_computers();
    enter(&mut there, "20.01.2025", "60");
    act(&mut here, PensumMsg::AddOpen(Person::Own));
    fill(&mut here, "20.01.2025", "70");
    read_clock_on(&mut here, d(2025, 1, 16));
    act(&mut here, PensumMsg::Save);
    let form = here.pensum_form(Person::Own).expect("still open");
    assert!(form.error.is_some());
    assert_eq!(here.known_hours(Person::Own).pensum.changes.len(), 1);
}

/// `damage` turns the text of the file, which has the change of the other computer, into what is
/// there at that moment; `None` for no file.
#[test]
fn an_unusable_file_changes_nothing_and_is_told_once() {
    type Damage = fn(&str) -> Option<String>;
    let damages: [(&str, Damage); 4] = [
        ("missing", |_| None),
        ("damaged", |_| Some("damaged".into())),
        ("empty", |_| Some(String::new())),
        ("half synced", |text| Some(half_of(text).into())),
    ];
    for (damaged, damage) in damages {
        for (moment, follow) in MOMENTS {
            let what = format!("{damaged}, {moment}");
            let (dir, mut here, mut there) = two_computers();
            let file = dir.path().join(FACTS);
            enter(&mut there, "10.01.2025", "60");
            let synced = std::fs::read_to_string(&file).unwrap();
            match damage(&synced) {
                Some(text) => std::fs::write(&file, text).unwrap(),
                None => std::fs::remove_file(&file).unwrap(),
            }
            let written = state_of(dir.path());
            let before = here.pensum.facts.as_ref().unwrap().clone();
            follow(&mut here);
            assert_eq!(state_of(dir.path()), written, "{what}");
            assert_eq!(**here.pensum.facts.as_ref().unwrap(), *before, "{what}");
            assert_eq!(target(&here), 6.56, "{what}");
            assert_eq!(here.notices.text().as_deref(), Some(LOST), "{what}");

            open(&mut here, Page::Stats);
            assert_eq!(here.notices.text(), None, "{what}: told once");
            follow(&mut here);
            assert_eq!(here.notices.text(), None, "{what}: told once");

            std::fs::write(&file, synced).unwrap();
            follow(&mut here);
            let share = here.known_pensum(Person::Own).share();
            assert_eq!(share, 0.6, "{what}");
        }
    }
}

/// The page change that is the first message after midnight clears the banner.
#[test]
fn a_page_opened_as_the_first_thing_of_a_day_tells_it_too() {
    let (dir, mut here, _) = two_computers();
    std::fs::write(dir.path().join(FACTS), "damaged").unwrap();
    here.clock = Clock::Fixed(noon(d(2025, 1, 16)));
    open(&mut here, Page::Stats);
    assert_eq!(here.notices.text().as_deref(), Some(LOST));
}

#[test]
fn the_line_goes_when_the_file_can_be_read_again() {
    let (dir, mut here, _) = two_computers();
    let file = dir.path().join(FACTS);
    let synced = std::fs::read(&file).unwrap();
    std::fs::write(&file, "damaged").unwrap();
    read_clock_on(&mut here, d(2025, 1, 16));
    assert_eq!(here.notices.text().as_deref(), Some(LOST));
    std::fs::write(&file, synced).unwrap();
    read_clock_on(&mut here, d(2025, 1, 17));
    assert_eq!(here.notices.text(), None);
}

/// The form is open while the other computer enters something about the same day or year.
#[test]
fn a_form_is_checked_against_what_the_other_computer_has_just_entered() {
    let (dir, mut here, mut there) = two_computers();
    act(&mut here, PensumMsg::AddOpen(Person::Own));
    fill(&mut here, "10.01.2025", "50");
    enter(&mut there, "10.01.2025", "60");
    let entered = read(dir.path(), FACTS);
    act(&mut here, PensumMsg::Save);
    let error = here.pensum_form(Person::Own).unwrap().error.clone();
    let expected = "There is already a change on this date. Edit that one.";
    assert_eq!(error.as_deref(), Some(expected));
    assert_eq!(read(dir.path(), FACTS), entered);
    act(&mut here, PensumMsg::Cancel);

    here.vacation.year = 2023;
    for msg in [
        ExtraVacationMsg::Open(Person::Own),
        ExtraVacationMsg::DaysChanged("2".into()),
        ExtraVacationMsg::NoteChanged("Cake".into()),
    ] {
        send(&mut here, Message::ExtraVacation(msg));
    }
    let started = there.change_facts(Person::Own, |own| {
        own.first_work_day = Some(d(2024, 2, 1));
    });
    started.unwrap();
    let entered = read(dir.path(), FACTS);
    send(&mut here, Message::ExtraVacation(ExtraVacationMsg::Save));
    let form = here.extra_vacation_form(Person::Own).unwrap();
    let error = form.error.as_deref().unwrap();
    assert!(error.starts_with("2023 is before the year"), "{error}");
    assert_eq!(read(dir.path(), FACTS), entered);
}

/// The form shows what was saved when this app looked last.
#[test]
fn a_field_that_nobody_typed_in_keeps_what_another_computer_has_entered() {
    let (dir, mut here, mut there) = two_computers();
    let save = |app: &mut EasyHarvest, typed| {
        send(app, Message::Settings(typed));
        send(app, Message::Settings(SettingsMsg::SaveProfile));
        assert_eq!(app.settings_form.profile_error, None);
    };
    save(&mut there, SettingsMsg::HolidaysChanged("27".into()));
    save(
        &mut there,
        SettingsMsg::FirstWorkDayChanged("01.04.2023".into()),
    );
    save(&mut here, SettingsMsg::WeeklyHoursChanged("42".into()));
    for app in [here, started(dir.path())] {
        let own = app.facts_of(Person::Own).unwrap();
        assert_eq!(own.vacation_days_per_year.of_year(2025), 27);
        assert_eq!(own.first_work_day, Some(d(2023, 4, 1)));
        assert_eq!(app.settings.total_weekly_hours, 42.0);
        assert_eq!(app.settings_form.holidays_input, "27");
    }
}

/// The figures of before stay in this app, which says once that they may be old.
#[test]
fn a_team_or_corrections_that_cannot_be_read_are_told_until_they_can() {
    let files = [
        ("team_settings.json", TEAM),
        (
            "overtime_adjustments.json",
            r#"{ "next_id": 1, "years": { "2025": [
                { "id": 0, "date": "2025-01-10", "hours": 2.0, "reason": "Cake" } ] } }"#,
        ),
    ];
    let cases = files.iter().flat_map(|&file| [(file, true), (file, false)]);
    for ((name, text), is_there) in cases {
        for (moment, follow) in MOMENTS {
            let what = format!("{name}, there: {is_there}, {moment}");
            let dir = old_folder();
            let file = dir.path().join(name);
            std::fs::write(&file, text).unwrap();
            let mut here = started(dir.path());
            here.reload_stores_from(dir.path());
            assert_eq!(here.notices.text(), None, "{what}");
            let figures = [Person::Own, SAM].map(|who| here.year_inputs(who, 2025));
            assert!(figures.iter().all(Option::is_some), "{what}");
            let synced = std::fs::read(&file).unwrap();
            if is_there {
                std::fs::write(&file, "damaged").unwrap();
            } else {
                std::fs::remove_file(&file).unwrap();
            }
            let left = std::fs::read(&file).ok();
            follow(&mut here);
            let line = LOST.replace(FACTS, name);
            assert_eq!(here.notices.text(), Some(line), "{what}");
            let now = [Person::Own, SAM].map(|who| here.year_inputs(who, 2025));
            assert_eq!(now, figures, "{what}");
            assert_eq!(std::fs::read(&file).ok(), left, "{what}");

            open(&mut here, Page::Stats);
            follow(&mut here);
            assert_eq!(here.notices.text(), None, "{what}: told once");
            here.pensum.tell_loss_again();
            follow(&mut here);
            assert!(here.notices.text().is_some(), "{what}: on a new day");
            std::fs::write(&file, synced).unwrap();
            here.follow_other_computers();
            assert_eq!(here.notices.text(), None, "{what}: it can be read");
        }
    }
}

/// Nothing is known of a file that was there at the start and could not be read. So the app cannot go
/// on without it when it goes missing; only a new start can.
#[test]
fn a_file_that_was_never_read_gives_no_balance_when_it_is_gone() {
    let corrections = r#"{ "next_id": 1, "years": { "2025": [
        { "id": 0, "date": "2025-01-10", "hours": 2.0, "reason": "Cake" } ] } }"#;
    let of_both = |app: &EasyHarvest| [Person::Own, SAM].map(|who| app.year_inputs(who, 2025));
    let mut moments = MOMENTS.to_vec();
    moments.push(("try again", |app| act(app, PensumMsg::TryAgain)));
    for (name, text) in [
        ("team_settings.json", TEAM),
        ("overtime_adjustments.json", corrections),
    ] {
        for (is_damaged, &(moment, follow)) in [false, true]
            .into_iter()
            .flat_map(|way| moments.iter().map(move |m| (way, m)))
        {
            let what = format!("{name}, damaged: {is_damaged}, {moment}");
            let dir = old_folder();
            let file = dir.path().join(name);
            std::fs::write(&file, text).unwrap();
            drop(started(dir.path()));
            let whole = std::fs::read(&file).unwrap();
            let known = of_both(&started(dir.path()));
            assert!(known.iter().all(Option::is_some), "{what}");

            std::fs::write(
                &file,
                if is_damaged {
                    "{"
                } else {
                    r#"{ "years": 1, "members": 1 }"#
                },
            )
            .unwrap();
            let mut here = started(dir.path());
            let why = here.pensum.usable().unwrap_err().to_string();
            assert_eq!(
                why.contains("or remove it and restart the app"),
                is_damaged,
                "{why}"
            );
            std::fs::remove_file(&file).unwrap();
            for _ in 0..2 {
                follow(&mut here);
                assert_eq!(of_both(&here), [None, None], "{what}");
                let told = here.notices.text().unwrap_or_default();
                assert!(
                    !told.contains("goes on with what it knows"),
                    "{what}: {told}"
                );
            }
            assert!(!file.exists(), "{what}");

            std::fs::write(&file, whole).unwrap();
            follow(&mut here);
            assert_eq!(of_both(&here), known, "{what}: it is whole again");

            std::fs::remove_file(&file).unwrap();
            let anew = started(dir.path());
            assert!(
                anew.year_inputs(Person::Own, 2025).is_some(),
                "{what}: a new start"
            );
        }
    }
}

/// "Try again" reads the facts anew and tells of the team; the line goes with its reason.
#[test]
fn a_line_told_by_try_again_goes_when_the_file_can_be_read() {
    let dir = super::unusable::folder("missing");
    let mut here = started(dir.path());
    let team = dir.path().join("team_settings.json");
    let synced = std::fs::read(&team).unwrap();
    std::fs::write(&team, "damaged").unwrap();
    act(&mut here, PensumMsg::TryAgain);
    let line = LOST.replace(FACTS, "team_settings.json");
    let is_told = |app: &EasyHarvest| app.notices.text().unwrap().contains(&line);
    assert!(is_told(&here));
    std::fs::write(&team, synced).unwrap();
    here.follow_other_computers();
    assert!(!is_told(&here), "{:?}", here.notices.text());
}

/// A folder that never had a file with facts: there is nothing to miss.
#[test]
fn before_the_first_facts_file_nothing_is_missed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started(dir.path());
    assert!(!dir.path().join(FACTS).exists());
    open(&mut app, Page::Vacation);
    assert_eq!(app.notices.text(), None);
}

/// The field of Sam still shows the day from before, and nobody has typed there.
#[test]
fn save_beside_an_untouched_start_day_keeps_the_one_of_another_computer() {
    let (dir, mut here, mut there) = two_computers();
    let typed = TeamMsg::FirstWorkDayInputChanged(9, "01.03.2024".into());
    for msg in [typed, TeamMsg::FirstWorkDaySave(9)] {
        send(&mut there, Message::Team(msg));
    }
    let entered = Some(d(2024, 3, 1));
    assert_eq!(facts_in(dir.path()).members[&9].first_work_day, entered);
    assert_ne!(here.first_work_day(SAM), entered, "not read yet");

    send(&mut here, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    assert_eq!(facts_in(dir.path()).members[&9].first_work_day, entered);
    assert_eq!(here.first_work_day(SAM), entered);
}
