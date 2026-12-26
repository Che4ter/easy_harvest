//! What another computer changed counts here once its files are read, without a write.

use super::adjusted::push_adjustment;
use super::extra_vacation::give;
use super::*;
use crate::app::pensum::PensumMsg;

/// The files of the folder, each with its bytes.
pub(super) fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let entries = std::fs::read_dir(dir).unwrap().map(Result::unwrap);
    let files = entries.filter(|entry| entry.file_type().unwrap().is_file());
    files
        .map(|entry| {
            let name = entry.file_name().into_string().unwrap();
            (name, std::fs::read(entry.path()).unwrap())
        })
        .collect()
}

/// A second app on the folder of `app`, as after its start.
pub(super) async fn another(app: &EasyHarvest) -> EasyHarvest {
    let mut other = EasyHarvest::test_instance(&app.settings.data_dir);
    other.client = app.client.clone();
    other.harvest_user_id = app.harvest_user_id;
    other.settings = app.settings.clone();
    other.settings_seen = app.settings_seen.clone();
    other.clock = app.clock.clone();
    other.reload_facts();
    load_years(&mut other).await;
    other
}

/// Two computers with the same folder. Everyone since 2021 with 25 days a year.
pub(super) async fn two_computers(dir: &Path, url: &str) -> [EasyHarvest; 2] {
    let mut first = app(dir, url, 2021);
    first.write_facts();
    assert!(first.save_team_or_warn() && first.save_settings_or_warn());
    load_years(&mut first).await;
    let second = another(&first).await;
    [first, second]
}

/// 80 % from July of `year` on.
pub(super) fn reduce(person: &mut Employment, year: i32) {
    let percentage = pct(80.0);
    let change = PensumChange { percentage };
    person.pensum.changes.insert(d(year, 7, 1), change);
}

const NOTHING_LEFT: [(f64, f64); 4] = [(0.0, 1.0), (0.0, 2.0), (0.0, 3.0), (0.0, 4.0)];

const WITH_200_HOURS: [(f64, f64); 4] = [(0.0, 1.0), (0.0, 202.0), (0.0, 203.0), (0.0, 204.0)];

/// They were entered before New Year and synced after it.
#[tokio::test]
async fn days_of_last_year_that_arrive_late_are_carried_over_at_the_next_look() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, mut there] = two_computers(dir.path(), &one_hour_more(25).0).await;
    for who in BOTH {
        give(&mut there, who, 2024, 5.0);
        assert_carried_into_all(&here, who, NOTHING_LEFT);
        look(&mut here).await;
        let mut expected = NOTHING_LEFT;
        expected[3].0 = 5.0;
        assert_carried_into_all(&here, who, expected);
    }
}

/// Also when a save of something else brings it in.
#[tokio::test]
async fn a_pensum_of_last_year_that_arrives_late_counts_at_the_next_look() {
    for (who, other) in [(Person::Own, SAM), (SAM, Person::Own)] {
        for is_saved_before in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let [mut here, mut there] = two_computers(dir.path(), &one_hour_more(25).0).await;
            change(&mut there, who, |person| reduce(person, 2024));
            if is_saved_before {
                give(&mut here, other, 2025, 1.0);
            } else {
                look(&mut here).await;
            }
            let found = carried(&here, who);
            assert!(found[3].1 > 150.0, "{who:?}: {found:?}");
            assert_eq!(found, carried(&there, who), "{who:?}");
        }
    }
}

#[tokio::test]
async fn a_typed_carryover_deleted_there_is_calculated_here() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, _] = two_computers(dir.path(), &one_hour_more(25).0).await;
        type_for_both(&mut here, 2024, &typed_entry(0.0, 9.0));
        assert!(here.save_team_or_warn() && here.save_settings_or_warn());
        let mut there = another(&here).await;
        give(&mut here, who, 2022, 5.0);
        look(&mut there).await;
        assert_carried(&there, who, 2025, 0.0, 10.0);
        there.on_carryover_delete(who, 2024);
        look(&mut here).await;
        let right = [(0.0, 1.0), (5.0, 2.0), (5.0, 3.0), (5.0, 4.0)];
        for app in [&here, &there] {
            assert_carried_into_all(app, who, right);
        }
    }
}

/// Also from v1.13.0, at the next look and at the start.
#[tokio::test]
async fn an_adjustment_counts_when_its_file_arrives() {
    for who in BOTH {
        let dir = tempfile::tempdir().unwrap();
        let [mut here, mut there] = two_computers(dir.path(), &one_hour_more(25).0).await;
        push_adjustment(&mut there, dir.path(), who, 2022);
        let before = files(dir.path());
        look(&mut here).await;
        for app in [&here, &another(&here).await] {
            assert_carried_into_all(app, who, WITH_200_HOURS);
        }
        assert_eq!(files(dir.path()), before, "nothing is written");
    }
}

/// [`two_computers`], both with 200 hours entered for 2022.
async fn both_with_200_hours(dir: &Path) -> [EasyHarvest; 2] {
    let [mut here, mut there] = two_computers(dir, &one_hour_more(25).0).await;
    push_adjustment(&mut here, dir, Person::Own, 2022);
    look(&mut there).await;
    for app in [&here, &there] {
        assert_carried_into_all(app, Person::Own, WITH_200_HOURS);
    }
    [here, there]
}

const FILE: &str = "overtime_adjustments.json";

/// What an app says that goes on with corrections whose file is gone.
fn lost() -> String {
    format!(
        "The file {FILE} cannot be read right now, so changes of another computer do not arrive. The app goes on with what it knows and tries again when you open a page."
    )
}

/// The other computer has not seen the deletion when the file goes away, so it keeps the 200 hours
/// until the file is back.
#[tokio::test]
async fn hours_deleted_on_the_other_computer_do_not_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, there] = both_with_200_hours(dir.path()).await;
    show_overtime_of(&mut here, 2022);
    let id = here.overtime_adjustments.adjustments_for(2022)[0].id;
    let delete = Message::Adjustment(Person::Own, AdjustmentMsg::Delete(id));
    drop(here.update(delete));
    assert_carried_into_all(&here, Person::Own, NOTHING_LEFT);
    assert_carried_into_all(&there, Person::Own, WITH_200_HOURS);
    let file = dir.path().join(FILE);
    let bytes = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();

    let mut apps = [here, there];
    for n in [1, 0, 1, 0] {
        let expected = [NOTHING_LEFT, WITH_200_HOURS][n];
        look(&mut apps[n]).await;
        assert_carried_into_all(&apps[n], Person::Own, expected);
        assert_eq!(apps[n].notices.text(), Some(lost()));
    }
    std::fs::write(&file, bytes).unwrap();
    for app in &mut apps {
        // Something else is entered, and only that is new.
        show_overtime_of(app, 2023);
        type_adjustment(app, Person::Own, ["31.12.2023", "1", "Cake"]);
        drop(app.update(Message::Adjustment(Person::Own, AdjustmentMsg::Save)));
        assert_eq!(app.overtime_adjustments.adjustments_total(2022), 0.0);
    }
    assert_eq!(apps[1].overtime_adjustments.adjustments_total(2023), 2.0);
}

/// The file may come back, so the save waits, also without a look in between.
#[tokio::test]
async fn a_new_correction_waits_for_the_file_of_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = both_with_200_hours(dir.path()).await;
    std::fs::remove_file(dir.path().join(FILE)).unwrap();
    show_overtime_of(&mut here, 2023);
    type_adjustment(&mut here, Person::Own, ["31.12.2023", "1", "Cake"]);
    drop(here.update(Message::Adjustment(Person::Own, AdjustmentMsg::Save)));
    let told = here.notices.text().unwrap();
    assert!(told.starts_with("Failed to save adjustments"), "{told}");
    assert_carried_into_all(&here, Person::Own, WITH_200_HOURS);
}

#[tokio::test]
async fn a_correction_whose_file_is_gone_is_not_deleted_and_the_banner_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = both_with_200_hours(dir.path()).await;
    let year = 2022;
    show_overtime_of(&mut here, year);
    let id = here.overtime_adjustments.adjustments_for(year)[0].id;
    let ask = PensumMsg::DeleteAsk(Person::Own, ListEntry::Adjustment(id));
    drop(here.update(Message::Pensum(ask)));
    let file = dir.path().join(FILE);
    std::fs::remove_file(&file).unwrap();
    drop(here.update(Message::Adjustment(Person::Own, AdjustmentMsg::Delete(id))));
    assert_eq!(here.pensum.question, None);
    let told = here.notices.text().unwrap();
    assert!(told.starts_with("Failed to save adjustments"), "{told}");
    assert!(!file.exists());
    assert_carried_into_all(&here, Person::Own, WITH_200_HOURS);
}

/// Only a start without the file counts none. They are back when it arrives.
#[tokio::test]
async fn hours_stay_in_a_running_app_when_their_file_goes() {
    let dir = tempfile::tempdir().unwrap();
    let mut apps = both_with_200_hours(dir.path()).await;
    let file = dir.path().join(FILE);
    let bytes = std::fs::read(&file).unwrap();
    std::fs::remove_file(&file).unwrap();
    for app in &mut apps {
        for _ in 0..2 {
            look(app).await;
            assert_carried_into_all(app, Person::Own, WITH_200_HOURS);
            assert_eq!(app.notices.text(), Some(lost()));
        }
    }
    let mut started = another(&apps[0]).await;
    look(&mut started).await;
    assert_carried_into_all(&started, Person::Own, NOTHING_LEFT);
    assert_eq!(started.notices.text(), None);

    std::fs::write(&file, bytes).unwrap();
    for app in apps.iter_mut().chain([&mut started]) {
        look(app).await;
        assert_carried_into_all(app, Person::Own, WITH_200_HOURS);
        assert_eq!(app.notices.text(), None);
    }
}

/// It is there, so nobody knows that there are none. A drive that is not connected says nothing
/// about the files on it either.
#[tokio::test]
async fn hours_stay_while_their_file_cannot_be_read_and_while_the_folder_is_away() {
    let dir = tempfile::tempdir().unwrap();
    let [mut here, _] = both_with_200_hours(dir.path()).await;
    let before = carried(&here, Person::Own);
    let file = dir.path().join(FILE);
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() / 2]).unwrap();
    look(&mut here).await;
    assert_carried_into_all(&here, Person::Own, WITH_200_HOURS);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    look(&mut here).await;
    assert_carried_into_all(&here, Person::Own, WITH_200_HOURS);

    let away = dir.path().with_extension("away");
    std::fs::rename(dir.path(), &away).unwrap();
    look(&mut here).await;
    let found = carried(&here, Person::Own);
    std::fs::rename(&away, dir.path()).unwrap();
    assert_eq!(found, before);
}
