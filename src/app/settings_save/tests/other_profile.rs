//! Another computer saves its profile while something is typed in the form of this one.

use super::*;
use crate::app::tests::known::own_in;
use crate::app::{NavMsg, Page};
use easy_harvest_core::state::employment::DaysPerYear;

const START: &str = "01.02.2024";

/// The settings page with a profile of 41 hours, 25 days and 1 February 2024.
fn opened(dir: &Path) -> EasyHarvest {
    let mut first = Settings::new(dir.to_path_buf());
    first.total_weekly_hours = 41.0;
    first.old_vacation_days_per_year = 25;
    first.old_first_work_day = easy_harvest_core::time::Date::new(2024, 2, 1);
    easy_harvest_store::settings::save(&first).unwrap();
    let mut app = started(dir);
    app.reload_facts();
    drop(app.update(Message::Nav(NavMsg::PageChanged(Page::Settings))));
    assert_eq!(fields(&app), ["41", "25", START]);
    app
}

fn fields(app: &EasyHarvest) -> [&str; 3] {
    let form = &app.settings_form;
    [
        form.weekly_hours_input.as_str(),
        &form.holidays_input,
        &form.first_work_day_input,
    ]
}

fn elsewhere(dir: &Path, change: impl FnOnce(&mut Settings)) {
    let mut theirs = easy_harvest_store::settings::load(dir).0;
    change(&mut theirs);
    easy_harvest_store::settings::save(&theirs).unwrap();
}

/// Another computer enters these vacation days per year.
fn days_elsewhere(dir: &Path, days: u32) {
    let mut theirs = easy_harvest_store::employment::load(dir).0;
    let own = theirs.own.as_mut().unwrap();
    own.vacation_days_per_year = DaysPerYear::constant(days);
    theirs.save(dir).unwrap();
}

/// What makes this computer read the file while the page stays: a save, and a look at the folder.
fn looks() -> [Message; 2] {
    [
        Message::Settings(SettingsMsg::TeamLeadModeToggle),
        Message::TrayToggle,
    ]
}

/// The hours and days that are saved in the end.
fn saved(dir: &Path) -> (f64, u32) {
    let saved = easy_harvest_store::settings::load(dir).0;
    let days = own_in(dir).vacation_days_per_year.of_year(2025);
    (saved.total_weekly_hours, days)
}

#[test]
fn a_typed_field_stays_and_the_others_follow() {
    for look in looks() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path());
        send(&mut app, SettingsMsg::HolidaysChanged("27".into()));
        for hours in [38.0, 36.0] {
            elsewhere(dir.path(), |theirs| theirs.total_weekly_hours = hours);
            days_elsewhere(dir.path(), 30);
            drop(app.update(look.clone()));
            let shown = hours.to_string();
            assert_eq!(fields(&app), [shown.as_str(), "27", START], "{look:?}");
        }
        send(&mut app, SettingsMsg::SaveProfile);
        assert_eq!(app.settings_form.profile_error, None);
        assert_eq!(saved(dir.path()), (36.0, 27), "{look:?}");
    }
}

/// The save itself is the first to find what the other computer wrote.
#[test]
fn a_save_does_not_bring_an_old_value_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path());
    send(&mut app, SettingsMsg::HolidaysChanged("27".into()));
    elsewhere(dir.path(), |theirs| theirs.total_weekly_hours = 38.0);
    send(&mut app, SettingsMsg::SaveProfile);
    assert_eq!(saved(dir.path()), (38.0, 27));
    assert_eq!(fields(&app), ["38", "27", START]);
}

#[test]
fn a_start_day_that_is_being_typed_stays() {
    for look in looks() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path());
        send(&mut app, SettingsMsg::FirstWorkDayChanged("01.03.".into()));
        elsewhere(dir.path(), |theirs| theirs.total_weekly_hours = 38.0);
        drop(app.update(look));
        assert_eq!(fields(&app), ["38", "25", "01.03."]);
    }
}

/// The field shows a saved value in the words of the user: nothing is typed any more.
#[test]
fn a_field_that_was_saved_as_typed_follows() {
    for look in looks() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path());
        send(&mut app, SettingsMsg::WeeklyHoursChanged("38,5".into()));
        send(&mut app, SettingsMsg::SaveProfile);
        assert_eq!(saved(dir.path()), (38.5, 25));
        elsewhere(dir.path(), |theirs| theirs.total_weekly_hours = 36.0);
        drop(app.update(look));
        assert_eq!(fields(&app), ["36", "25", START]);
        send(&mut app, SettingsMsg::HolidaysChanged("27".into()));
        send(&mut app, SettingsMsg::SaveProfile);
        assert_eq!(saved(dir.path()), (36.0, 27));
    }
}

/// On the way to 41.5 the text means 41 for a moment.
#[test]
fn a_field_that_nobody_else_changed_is_not_rewritten() {
    for look in looks() {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path());
        send(&mut app, SettingsMsg::WeeklyHoursChanged("41.".into()));
        drop(app.update(look));
        assert_eq!(fields(&app), ["41.", "25", START]);
    }
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path());
    send(&mut app, SettingsMsg::WeeklyHoursChanged("41.".into()));
    days_elsewhere(dir.path(), 30);
    drop(app.update(Message::TrayToggle));
    assert_eq!(fields(&app), ["41.", "30", START]);
}
