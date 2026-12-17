use super::*;
use easy_harvest_core::state::work_day::{DayEnd, WorkPhase};
use easy_harvest_core::time::{Time, UtcOffset};
use std::path::Path;

fn d(y: i32, m: u32, day: u32) -> Date {
    Date::new(y, m, day).unwrap()
}

fn t(h: u32, m: u32) -> Time {
    Time::new(h, m, 0).unwrap()
}

fn instant_utc(date: Date, h: u32, m: u32) -> Timestamp {
    Zone::utc().instant(date, t(h, m), None).unwrap()
}

fn open_at(date: Date, h: u32, m: u32) -> WorkDay {
    let mut day = WorkDay::new(date);
    day.start(t(h, m), UtcOffset::from_seconds(0).unwrap());
    day
}

fn disk(dir: &Path, date: Date) -> WorkDayStore {
    WorkDayStore::load(dir, date.year(), date.month()).0
}

fn write(dir: &Path, day: WorkDay) {
    let mut store = disk(dir, day.date);
    store.set(day);
    store.save(dir).unwrap();
}

fn hh_mm(day: &WorkDay) -> (Option<String>, Option<String>) {
    (
        day.start_time.map(Time::hh_mm),
        day.day_end().map(DayEnd::hh_mm),
    )
}

fn span(from: &str, to: &str) -> (Option<String>, Option<String>) {
    (Some(from.to_owned()), Some(to.to_owned()))
}

#[test]
fn startup_split_fills_every_missed_midnight() {
    let dir = tempfile::tempdir().unwrap();
    let friday = d(2025, 1, 10);
    write(dir.path(), open_at(friday, 22, 0));
    let mut settings = Settings {
        data_dir: dir.path().to_path_buf(),
        midnight_split_since: Some(d(2025, 1, 1)),
        ..Default::default()
    };
    let mut store = disk(dir.path(), friday);
    let monday = d(2025, 1, 13);
    let banner = split_at_startup(
        &mut settings,
        &mut store,
        instant_utc(monday, 8, 0),
        &Zone::utc(),
        &mut Vec::new(),
    );
    assert_eq!(banner, None);
    for store in [&store, &disk(dir.path(), friday)] {
        assert_eq!(hh_mm(store.get(friday).unwrap()), span("22:00", "24:00"));
        for weekend in [d(2025, 1, 11), d(2025, 1, 12)] {
            assert_eq!(hh_mm(store.get(weekend).unwrap()), span("00:00", "24:00"));
        }
        let mon = store.get(monday).unwrap();
        assert_eq!(mon.start_time, Some(t(0, 0)));
        assert_eq!(mon.phase(), WorkPhase::Working);
    }
}

#[test]
fn first_split_records_when_splitting_began() {
    let dir = tempfile::tempdir().unwrap();
    let mut settings = Settings {
        data_dir: dir.path().to_path_buf(),
        ..Default::default()
    };
    let mut store = disk(dir.path(), d(2025, 1, 1));
    let banner = split_at_startup(
        &mut settings,
        &mut store,
        instant_utc(d(2025, 1, 13), 8, 0),
        &Zone::utc(),
        &mut Vec::new(),
    );
    assert_eq!(banner, None);
    assert_eq!(settings.midnight_split_since, Some(d(2025, 1, 13)));
    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert_eq!(saved.midnight_split_since, Some(d(2025, 1, 13)));
}

#[test]
fn startup_stores_are_split_before_the_first_frame() {
    let dir = tempfile::tempdir().unwrap();
    let settings = Settings {
        data_dir: dir.path().to_path_buf(),
        midnight_split_since: Some(d(2025, 1, 1)),
        ..Default::default()
    };
    easy_harvest_store::settings::save(&settings).unwrap();
    write(dir.path(), open_at(d(2025, 1, 14), 21, 0));
    let bootstrap = easy_harvest_store::bootstrap::BootstrapConfig {
        data_dir: dir.path().to_path_buf(),
    };
    let now = instant_utc(d(2025, 1, 15), 8, 0);
    let stores = super::super::load_startup_stores(&bootstrap, None, (now, &Zone::utc()), false);
    let jan15 = stores.work_day_store.get(d(2025, 1, 15)).unwrap();
    assert_eq!(jan15.start_time, Some(t(0, 0)));
    assert_eq!(stores.banner, None);
}
