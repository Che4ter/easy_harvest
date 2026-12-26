#![cfg(test)]
//! Files of the data folder that a later version of the app wrote in a way this one does not
//! understand: they are whole, so they are neither damaged nor replaced.

use std::path::Path;

use easy_harvest_core::state::project_budgets::ProjectBudgetStore;
use easy_harvest_core::state::project_tracking_layout::ProjectTrackingLayout;
use easy_harvest_core::state::work_day::WorkDay;
use easy_harvest_core::time::Date;
use easy_harvest_store::employment::{self, EmploymentFile};
use easy_harvest_store::io::{LoadProblem, problem_banner};
use easy_harvest_store::persistence::WorkDayStore;
use easy_harvest_store::settings::{self, SettingsFile};
use easy_harvest_store::tracked::Stored;
use easy_harvest_store::{NotTakenOver, StoreError, Tracked};

const ADVICE: &str =
    "a newer version of Easy Harvest wrote it, or it was changed by hand. Update the app";

/// A folder with `text` in its file `name`.
fn folder(name: &str, text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join(name);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
    dir
}

/// `name` still holds `text`, and there is no backup beside it.
fn assert_untouched(dir: &Path, name: &str, text: &str) {
    let file = dir.join(name);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "{name}");
    let files = std::fs::read_dir(file.parent().unwrap()).unwrap().count();
    assert_eq!(files, 1, "{name}");
}

fn a_store_is_left_alone<T: Stored>(text: &str, change: impl FnOnce(&mut T)) {
    let dir = folder(T::FILE_NAME, text);
    let (mut store, problem) = Tracked::<T>::load(dir.path());
    let problem = problem.unwrap();
    assert!(matches!(problem, LoadProblem::Unreadable(_)), "{problem:?}");
    let banner = problem_banner(&[problem]).unwrap();
    assert!(
        banner.contains(T::FILE_NAME) && banner.contains(ADVICE),
        "{banner}"
    );

    change(&mut store);
    let refused = store.save(dir.path()).unwrap_err();
    assert!(refused.to_string().contains(ADVICE), "{refused}");
    let refused = store.take_over(dir.path()).unwrap_err();
    assert!(
        matches!(refused, NotTakenOver::Unreadable(_)),
        "{refused:?}"
    );
    assert_untouched(dir.path(), T::FILE_NAME, text);
}

#[test]
fn a_budget_of_an_unknown_scope_is_left_alone() {
    let text = r#"{"next_id":2,"years":{"2026":[{"id":1,"name":"Portal gun","budget_hours":10.0,"project_ids":[1],"scope":"Client"}]}}"#;
    a_store_is_left_alone::<ProjectBudgetStore>(text, |store| store.next_id = 9);
}

#[test]
fn a_layout_with_an_unknown_card_is_left_alone() {
    let text = r#"{"order":[{"kind":"Chamber","id":17}],"hidden":[]}"#;
    a_store_is_left_alone::<ProjectTrackingLayout>(text, |layout| layout.order.clear());
}

#[test]
fn a_month_with_an_unknown_time_is_left_alone() {
    let name = "work_days/2026-04.json";
    let text = r#"{"2026-04-07":{"date":"2026-04-07","start_time":{"at":"08:00"},"breaks":[],"end_time":null}}"#;
    let dir = folder(name, text);
    let (mut month, problem) = WorkDayStore::load(dir.path(), 2026, 4);
    assert!(
        matches!(problem, Some(LoadProblem::Unreadable(_))),
        "{problem:?}"
    );
    assert!(!month.is_loaded() && !month.was_read());
    month.set(WorkDay::new(Date::new(2026, 4, 8).unwrap()));
    let refused = month.save(dir.path()).unwrap_err().to_string();
    assert_eq!(refused, format!("not saving 2026-04: {ADVICE}"));
    assert_untouched(dir.path(), name, text);
}

#[test]
fn settings_with_an_unknown_value_are_left_alone() {
    let text = r#"{"account_id":{"id":10254}}"#;
    let dir = folder("settings.json", text);
    let (mut found, file) = settings::load_checked(dir.path());
    assert!(matches!(file, SettingsFile::Unreadable(_)), "{file:?}");
    let refused = settings::read(dir.path()).unwrap_err();
    assert!(
        matches!(refused, NotTakenOver::Unreadable(_)),
        "{refused:?}"
    );
    let mut seen = settings::seen(&found);
    found.account_id = "1".into();
    settings::save_changes(&mut found, &mut seen).unwrap_err();
    assert_untouched(dir.path(), "settings.json", text);
}

#[test]
fn facts_with_an_unknown_value_are_left_alone() {
    let text = r#"{"own":"full time","members":{}}"#;
    let dir = folder("employment.json", text);
    let (_, file) = employment::load(dir.path());
    let EmploymentFile::Unusable(LoadProblem::Unreadable(_)) = file else {
        panic!("{file:?}");
    };
    assert_untouched(dir.path(), "employment.json", text);
}

/// The first value it does not know can come before the place where the file breaks off.
#[test]
fn a_file_of_a_newer_version_that_breaks_off_is_damaged() {
    let text = r#"{"order":[{"kind":"Chamber","id":17}],"hid"#;
    let dir = folder(ProjectTrackingLayout::FILE_NAME, text);
    let (_, problem) = Tracked::<ProjectTrackingLayout>::load(dir.path());
    assert!(
        matches!(problem, Some(LoadProblem::Corrupt(_))),
        "{problem:?}"
    );
}

/// The error of the parser can quote what is in the file, and errors go to the log.
#[test]
fn the_reason_does_not_quote_the_file() {
    let dir = folder(
        ProjectTrackingLayout::FILE_NAME,
        r#"{"order":[{"kind":"Secret of Caroline","id":1}]}"#,
    );
    let error = Tracked::<ProjectTrackingLayout>::default()
        .save(dir.path())
        .unwrap_err();
    assert!(error.path().is_some());
    let mut next: Option<&dyn std::error::Error> = Some(&error);
    while let Some(cause) = next {
        let said = format!("{cause} {cause:?}");
        assert!(!said.contains("Caroline"), "{said}");
        next = cause.source();
    }
    assert!(!matches!(error, StoreError::Read { .. }));
}
