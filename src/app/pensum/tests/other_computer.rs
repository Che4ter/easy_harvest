//! What another computer wrote into the history file while this one runs.

use super::form::{act, fill};
use super::*;
use crate::app::{AccountRequest, NavMsg, VacationForm};

const LOST: &str = "The file pensum_history.json cannot be read right now, so pensum changes of another computer do not arrive. The app goes on with what it knows and tries again when you open a page.";

/// Two computers that opened the same folder.
pub(super) fn two_computers() -> (tempfile::TempDir, EasyHarvest, EasyHarvest) {
    let dir = old_folder();
    drop(started(dir.path()));
    let [here, there] = [(); 2].map(|()| started(dir.path()));
    (dir, here, there)
}

/// Enters `percent` from `date` on for the user and saves it; no job answers.
fn enter(app: &mut EasyHarvest, date: &str, percent: &str) {
    act(app, PensumMsg::AddOpen(Person::Own));
    fill(app, date, percent);
    act(app, PensumMsg::Save);
    assert!(app.pensum.edit.is_none(), "saved");
}

fn open(app: &mut EasyHarvest, page: Page) {
    send(app, Message::Nav(NavMsg::PageChanged(page)));
}

/// Takes the user's carryover into 2025 out of the history file, so that it is calculated.
fn forget_last_year(dir: &Path) {
    edit(dir, HISTORY, |history| {
        let carryover = &mut history["own"]["carryover"];
        carryover.as_object_mut().unwrap().remove("2025").unwrap();
    });
}

/// A moment at which the history file is taken over.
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
    (app.cached_expected_hours * 100.0).round() / 100.0
}

/// The sequence of the final review: planned on one computer while the other one runs on.
#[test]
fn a_change_planned_there_holds_here_from_its_day_on() {
    let (dir, mut here, mut there) = two_computers();
    enter(&mut there, "20.01.2025", "60");
    for (day, share, hours) in [(16, 0.8, 6.56), (20, 0.6, 4.92), (27, 0.6, 4.92)] {
        read_clock_on(&mut here, d(2025, 1, day));
        assert_eq!(target(&here), hours, "{day} January");
        assert_eq!(here.settings.work_percentage, share, "{day} January");
        let in_file = &json(dir.path(), "settings.json")["work_percentage"];
        assert_eq!(in_file, share, "{day} January");
        assert_eq!(here.pensum_changed_outside(Person::Own), None);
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
        here.recompute_vacation_summary();
        follow(&mut here);
        assert_eq!(target(&here), 4.92, "{moment}");
        let vacation = here.vacation.summary.as_ref().unwrap();
        assert!((vacation.used_days - 1.0).abs() < 1e-9, "{moment}");
        assert_eq!(here.settings.work_percentage, 0.6, "{moment}");
        assert_eq!(here.pensum_changed_outside(Person::Own), None, "{moment}");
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
        assert_eq!(here.pensum_today(SAM).share(), 0.6, "{moment}");
        let sam = here.team_settings.member(9).unwrap();
        assert_eq!(sam.work_percentage, 0.6, "{moment}");
        assert_eq!(here.pensum_changed_outside(SAM), None, "{moment}");
        // Their first year is a past one, and nobody has calculated it yet.
        assert!(here.is_carryover_updating(SAM), "{moment}");
    }
}

/// Another computer moved the first work day, and the team file is half synced here.
#[test]
fn a_job_does_not_write_over_a_team_file_it_cannot_read() {
    let (dir, mut here, mut there) = two_computers();
    let moved = TeamMsg::FirstWorkDayInputChanged(9, "01.02.2024".into());
    send(&mut there, Message::Team(moved));
    send(&mut there, Message::Team(TeamMsg::FirstWorkDaySave(9)));
    calculate(&mut there, SAM, &[2025]);
    let file = dir.path().join("team_settings.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, half_of(&text)).unwrap();
    here.take_over_history().unwrap();
    drop(here.start_carryover_job(SAM));
    let left = std::fs::read_to_string(&file).unwrap();
    assert_eq!(left, half_of(&text));
}

#[test]
fn nothing_is_written_when_nothing_changed() {
    for (moment, follow) in MOMENTS {
        let (dir, mut here, _) = two_computers();
        let written = state_of(dir.path());
        follow(&mut here);
        assert_eq!(state_of(dir.path()), written, "{moment}");
        assert!(!here.is_carryover_updating(Person::Own), "{moment}");
    }
}

/// The start of the pensum was changed there. The history arrived, the settings did not yet.
#[test]
fn an_old_field_that_is_not_synced_yet_is_no_change_by_an_older_version() {
    let (dir, mut here, mut there) = two_computers();
    let settings = read(dir.path(), "settings.json");
    let row = PensumMsg::EditOpen(Person::Own, Row::Start);
    for msg in [
        row,
        PensumMsg::PercentageChanged("60".into()),
        PensumMsg::Save,
    ] {
        act(&mut there, msg);
    }
    std::fs::write(dir.path().join("settings.json"), settings).unwrap();
    open(&mut here, Page::Vacation);
    assert_eq!(target(&here), 4.92);
    assert_eq!(here.pensum_changed_outside(Person::Own), None);
    assert_eq!(here.settings.work_percentage, 0.6);
}

/// The other computer changed the past and was closed before its job ended.
#[test]
fn an_outdated_year_starts_the_job() {
    for (moment, follow) in MOMENTS {
        let (_dir, mut here, mut there) = two_computers();
        enter(&mut there, "01.07.2024", "60");
        follow(&mut here);
        assert!(here.is_carryover_updating(Person::Own), "{moment}");
        let number = here.carryover_jobs.last_number;
        open(&mut here, Page::Stats);
        let after = here.carryover_jobs.last_number;
        assert_eq!(after, number, "{moment}: the running job goes on");
    }
}

#[test]
fn a_missing_year_starts_the_job() {
    for (moment, follow) in MOMENTS {
        let (dir, mut here, _) = two_computers();
        forget_last_year(dir.path());
        let number = here.carryover_jobs.last_number;
        follow(&mut here);
        assert!(here.carryover_jobs.last_number > number, "{moment}");
    }
}

/// Opening a page after a failure must not ask Harvest again and again; another year is new.
#[test]
fn a_failed_job_waits_for_the_next_day_unless_an_earlier_year_is_outdated() {
    let dir = old_folder();
    edit(dir.path(), "settings.json", |settings| {
        settings["carryover"]["2024"]["is_user_defined"] = false.into();
    });
    let [mut here, mut there] = [(); 2].map(|()| started(dir.path()));
    enter(&mut there, "01.07.2024", "60");
    open(&mut here, Page::Vacation);
    let number = here.carryover_jobs.last_number;
    let failed = Message::CarryoverComputed(Person::Own, number, Err("offline".into()));
    send(&mut here, failed);
    open(&mut here, Page::Stats);
    assert_eq!(here.carryover_jobs.last_number, number);
    enter(&mut there, "01.07.2023", "50");
    open(&mut here, Page::Vacation);
    assert!(here.carryover_jobs.last_number > number);
}

#[test]
fn the_balance_on_screen_follows() {
    for (moment, follow) in MOMENTS {
        let (_dir, mut here, mut there) = two_computers();
        enter(&mut there, "10.01.2025", "60");
        here.page = Page::Stats;
        assert!(!here.is_running(AccountRequest::Overtime), "{moment}");
        follow(&mut here);
        let is_reloaded = here.is_running(AccountRequest::Overtime);
        // An opened page loads itself.
        assert_eq!(is_reloaded, here.page == Page::Stats, "{moment}");
    }
}

/// The answer of a job is saved, and that save already reads the change: the look at the file
/// finds nothing new afterwards.
#[test]
fn a_change_that_came_in_through_a_save_follows_too() {
    for (moment, follow) in MOMENTS {
        let (dir, mut here, mut there) = two_computers();
        forget_last_year(dir.path());
        open(&mut here, Page::Stats);
        enter(&mut there, "10.01.2025", "60");
        let answer = carryover_answer(&here, Person::Own, [(2025, COMPUTED)].into());
        send(&mut here, answer);
        assert_eq!(here.pensum_today(Person::Own).share(), 0.6, "{moment}");
        follow(&mut here);
        assert_eq!(target(&here), 4.92, "{moment}");
    }
}

/// That the years after a changed adjustment are stale is saved, which reads the change and counts no vacation.
#[test]
fn the_vacation_follows_a_change_that_came_in_through_a_save() {
    for (moment, follow) in MOMENTS {
        let (_dir, mut here, mut there) = two_computers();
        here.vacation.entries = vec![entry(1, "2025-01-10", 4.92, 99, false)];
        here.recompute_vacation_summary();
        let used = |app: &EasyHarvest| app.vacation.summary.as_ref().unwrap().used_days;
        enter(&mut there, "10.01.2025", "60");
        assert!(here.stale_adjusted_year(Person::Own, 2024).is_some());
        assert_eq!(here.pensum_today(Person::Own).share(), 0.6, "{moment}");
        assert!((used(&here) - 0.75).abs() < 1e-9, "{moment}: not yet");
        follow(&mut here);
        assert!(
            (used(&here) - 1.0).abs() < 1e-9,
            "{moment}: {}",
            used(&here)
        );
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
    assert_eq!(here.work_hours(Person::Own).pensum.changes.len(), 1);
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
            let file = dir.path().join(HISTORY);
            enter(&mut there, "10.01.2025", "60");
            let synced = std::fs::read_to_string(&file).unwrap();
            match damage(&synced) {
                Some(text) => std::fs::write(&file, text).unwrap(),
                None => std::fs::remove_file(&file).unwrap(),
            }
            let written = state_of(dir.path());
            let before = here.pensum.history.as_ref().unwrap().clone();
            follow(&mut here);
            assert_eq!(state_of(dir.path()), written, "{what}");
            assert_eq!(**here.pensum.history.as_ref().unwrap(), *before, "{what}");
            assert_eq!(target(&here), 6.56, "{what}");
            assert_eq!(here.notices.text().as_deref(), Some(LOST), "{what}");

            open(&mut here, Page::Stats);
            assert_eq!(here.notices.text(), None, "{what}: told once");
            follow(&mut here);
            assert_eq!(here.notices.text(), None, "{what}: told once");

            std::fs::write(&file, synced).unwrap();
            follow(&mut here);
            let share = here.pensum_today(Person::Own).share();
            assert_eq!(share, 0.6, "{what}");
        }
    }
}

/// The page change that is the first message after midnight clears the banner.
#[test]
fn a_page_opened_as_the_first_thing_of_a_day_tells_it_too() {
    let (dir, mut here, _) = two_computers();
    std::fs::write(dir.path().join(HISTORY), "damaged").unwrap();
    here.clock = Clock::Fixed(noon(d(2025, 1, 16)));
    open(&mut here, Page::Stats);
    assert_eq!(here.notices.text().as_deref(), Some(LOST));
}

#[test]
fn the_line_goes_when_the_file_can_be_read_again() {
    let (dir, mut here, _) = two_computers();
    let file = dir.path().join(HISTORY);
    let synced = std::fs::read(&file).unwrap();
    std::fs::write(&file, "damaged").unwrap();
    read_clock_on(&mut here, d(2025, 1, 16));
    assert_eq!(here.notices.text().as_deref(), Some(LOST));
    std::fs::write(&file, synced).unwrap();
    read_clock_on(&mut here, d(2025, 1, 17));
    assert_eq!(here.notices.text(), None);
}

/// A folder that never had a history file: there is nothing to miss.
#[test]
fn before_the_first_history_file_nothing_is_missed() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started(dir.path());
    assert!(!dir.path().join(HISTORY).exists());
    open(&mut app, Page::Vacation);
    assert_eq!(app.notices.text(), None);
}
