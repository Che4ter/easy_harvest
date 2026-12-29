use super::*;
use crate::app::tests::team_member;
use crate::app::{Clock, TeamMsg, WorkDayMsg};
use easy_harvest_core::state::work_day::WorkPhase;
use easy_harvest_core::time::{Time, UtcOffset};
use std::path::Path;

/// 2025-01-14 21:00 UTC.
const JAN14_2100: i64 = 1_736_888_400;
/// 2025-01-15 00:30 UTC.
const JAN15_0030: i64 = 1_736_901_000;
/// 2025-01-15 01:30 UTC.
const JAN15_0130: i64 = 1_736_904_600;

fn d(y: i32, m: u32, day: u32) -> Date {
    Date::new(y, m, day).unwrap()
}

fn t(h: u32, m: u32) -> Time {
    Time::new(h, m, 0).unwrap()
}

fn fixed(seconds: i64) -> Clock {
    Clock::Fixed(Timestamp::from_unix_seconds(seconds).unwrap())
}

fn instant_utc(date: Date, h: u32, m: u32) -> Timestamp {
    Zone::utc().instant(date, t(h, m), None).unwrap()
}

fn at_utc(date: Date, h: u32, m: u32) -> Clock {
    Clock::Fixed(instant_utc(date, h, m))
}

fn utc0() -> UtcOffset {
    UtcOffset::from_seconds(0).unwrap()
}

fn open_at(date: Date, h: u32, m: u32) -> WorkDay {
    let mut day = WorkDay::new(date);
    day.start(t(h, m), utc0());
    day
}

fn ended(date: Date, from: (u32, u32), to: (u32, u32)) -> WorkDay {
    let mut day = open_at(date, from.0, from.1);
    day.end(t(to.0, to.1), utc0());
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

fn send(app: &mut EasyHarvest, msg: WorkDayMsg) {
    drop(app.update(Message::WorkDay(msg)));
}

fn tick(app: &mut EasyHarvest) {
    send(app, WorkDayMsg::Tick);
}

/// The app with a work day started at 21:00 on 14 Jan, shown on 14 Jan.
fn started_jan14(dir: &Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.clock = fixed(JAN14_2100);
    app.current_date = d(2025, 1, 14);
    send(&mut app, WorkDayMsg::Start);
    app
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

fn banner(app: &EasyHarvest) -> String {
    app.notices.text().unwrap_or_default()
}

#[test]
fn tick_after_midnight_splits_the_running_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    app.clock = fixed(JAN15_0130);
    send(&mut app, WorkDayMsg::End);

    let now = app.now_stamp;
    let store = disk(dir.path(), d(2025, 1, 1));
    let jan14 = store.get(d(2025, 1, 14)).unwrap();
    assert_eq!(hh_mm(jan14), span("21:00", "24:00"));
    assert_eq!(jan14.worked_hours(now, &app.zone), 3.0);
    let jan15 = store.get(d(2025, 1, 15)).unwrap();
    assert_eq!(hh_mm(jan15), span("00:00", "01:30"));
    assert_eq!(jan15.worked_hours(now, &app.zone), 1.5);
    assert_eq!(app.notices.text(), None);
}

#[test]
fn startup_split_fills_every_missed_midnight() {
    let dir = tempfile::tempdir().unwrap();
    let friday = d(2025, 1, 10);
    write(dir.path(), open_at(friday, 22, 0));
    let settings = Settings {
        data_dir: dir.path().to_path_buf(),
        midnight_split_since: Some(d(2025, 1, 1)),
        ..Default::default()
    };
    let mut store = disk(dir.path(), friday);
    let monday = d(2025, 1, 13);
    let (banner, state) = split_at_startup(
        &settings,
        &mut store,
        instant_utc(monday, 8, 0),
        &Zone::utc(),
        &mut Vec::new(),
    );
    assert_eq!(
        banner.text().as_deref(),
        Some(
            "The work day of 10.01.2025 was still open, so it was ended at midnight. If you ended it on another computer, wait for the sync; otherwise correct it in edit mode."
        )
    );
    assert_eq!(state.split_days.len(), 4);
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

/// The start-up stores of `dir` at 2025-01-13 08:00 UTC.
fn startup_at_jan13(dir: &Path) -> super::super::StartupStores {
    let bootstrap = easy_harvest_store::bootstrap::BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    let now = instant_utc(d(2025, 1, 13), 8, 0);
    super::super::load_startup_stores(&bootstrap, None, (now, &Zone::utc()), false)
}

#[test]
fn first_split_records_when_splitting_began() {
    let dir = tempfile::tempdir().unwrap();
    easy_harvest_store::settings::save(&Settings::new(dir.path().to_path_buf())).unwrap();
    let stores = startup_at_jan13(dir.path());
    assert_eq!(stores.notices.text(), None);
    assert_eq!(stores.settings.midnight_split_since, Some(d(2025, 1, 13)));
    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert_eq!(saved.midnight_split_since, Some(d(2025, 1, 13)));
}

#[test]
fn startup_without_a_settings_file_writes_none() {
    let dir = tempfile::tempdir().unwrap();
    let stores = startup_at_jan13(dir.path());
    assert_eq!(stores.settings.midnight_split_since, Some(d(2025, 1, 13)));
    assert!(!dir.path().join("settings.json").exists());
    assert_eq!(stores.notices.text(), None);
}

#[test]
fn the_setup_save_after_a_missing_settings_file_stores_the_split_date() {
    let dir = tempfile::tempdir().unwrap();
    let stores = startup_at_jan13(dir.path());
    assert!(!dir.path().join("settings.json").exists());
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings = stores.settings;
    drop(app.update(crate::app::connect::tests::accepted(&app, 1)));
    let saved = easy_harvest_store::settings::load(dir.path()).0;
    assert_eq!(saved.midnight_split_since, Some(d(2025, 1, 13)));
}

#[test]
fn startup_never_writes_a_corrupt_settings_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, b"not json").unwrap();
    let stores = startup_at_jan13(dir.path());
    assert_eq!(stores.settings.midnight_split_since, Some(d(2025, 1, 13)));
    assert_eq!(std::fs::read(&file).unwrap(), b"not json");
}

/// Bytes that are not text cannot be read, for root either.
#[test]
fn startup_never_writes_an_unreadable_settings_file() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, [0xff, 0xfe]).unwrap();
    let stores = startup_at_jan13(dir.path());

    assert_eq!(std::fs::read(&file).unwrap(), [0xff, 0xfe]);
    assert_eq!(stores.settings.midnight_split_since, Some(d(2025, 1, 13)));
    let text = stores.notices.text().unwrap_or_default();
    assert!(text.starts_with("Failed to read settings: "), "{text}");
}

/// The file can be read but nothing can be created beside it. Root is not
/// bound by the mode, so there is nothing to test then.
#[test]
#[cfg(unix)]
fn startup_reports_a_failed_settings_save() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let mode = |mode| {
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(mode)).unwrap();
    };
    easy_harvest_store::settings::save(&Settings::new(dir.path().to_path_buf())).unwrap();
    mode(0o500);
    if std::fs::write(dir.path().join("probe"), "x").is_ok() {
        eprintln!("skipped: this user can write to a read-only folder (root)");
        return;
    }
    let stores = startup_at_jan13(dir.path());
    mode(0o700);
    let text = stores.notices.text().unwrap_or_default();
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.starts_with("Failed to save settings: "), "{text}");
    assert!(text.contains("Permission denied"), "{text}");
}

#[test]
fn a_split_never_writes_settings() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    app.start_with_loaded_facts();
    app.settings.midnight_split_since = None;
    app.save_settings().unwrap();
    let before = std::fs::read(dir.path().join("settings.json")).unwrap();
    app.work_day_edit.edit_mode = true;
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    app.work_day_edit.edit_mode = false;
    tick(&mut app);
    send(&mut app, WorkDayMsg::End);
    assert_eq!(app.settings.midnight_split_since, None);
    let after = std::fs::read(dir.path().join("settings.json")).unwrap();
    assert_eq!(after, before);
}

#[test]
fn backward_date_change_neither_splits_nor_records_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let jan13 = d(2025, 1, 13);
    write(dir.path(), open_at(jan13, 21, 0));
    let mut app = EasyHarvest::test_instance(dir.path());
    send(&mut app, WorkDayMsg::Start);
    app.clock = at_utc(d(2025, 1, 14), 23, 0);
    tick(&mut app);

    let store = disk(dir.path(), jan13);
    assert_eq!(store.get(jan13).unwrap().day_end(), None);
    assert!(store.get(d(2025, 1, 14)).is_none());
    let jan15 = store.get(d(2025, 1, 15)).unwrap();
    assert_eq!(hh_mm(jan15), (Some("12:00".to_owned()), None));

    // The backward change moved the last-seen date: the next forward change splits.
    app.clock = at_utc(d(2025, 1, 15), 13, 0);
    tick(&mut app);
    let store = disk(dir.path(), jan13);
    assert_eq!(store.get(jan13).unwrap().day_end(), Some(DayEnd::Midnight));
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 14)).unwrap()),
        span("00:00", "24:00")
    );
}

#[test]
fn split_waits_for_an_edit_of_an_affected_date() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    send(&mut app, WorkDayMsg::EditStart);
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    let store = disk(dir.path(), d(2025, 1, 14));
    assert_eq!(store.get(d(2025, 1, 14)).unwrap().day_end(), None);
    assert!(store.get(d(2025, 1, 15)).is_none());

    send(&mut app, WorkDayMsg::EditCancel);
    tick(&mut app);
    let store = disk(dir.path(), d(2025, 1, 14));
    assert_eq!(
        store.get(d(2025, 1, 14)).unwrap().day_end(),
        Some(DayEnd::Midnight)
    );
    assert_eq!(
        store.get(d(2025, 1, 15)).unwrap().phase(),
        WorkPhase::Working
    );
}

#[test]
fn edit_of_an_unaffected_date_does_not_delay_the_split() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    app.current_date = d(2025, 1, 10);
    send(&mut app, WorkDayMsg::EditStart);
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    assert!(app.work_day_edit.edit_mode);
    let store = disk(dir.path(), d(2025, 1, 14));
    assert_eq!(
        store.get(d(2025, 1, 14)).unwrap().day_end(),
        Some(DayEnd::Midnight)
    );
    assert_eq!(
        store.get(d(2025, 1, 15)).unwrap().phase(),
        WorkPhase::Working
    );
}

#[test]
fn a_failed_edit_save_keeps_the_split_banner_of_the_same_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    app.settings.midnight_split_since = Some(d(2025, 1, 15));
    // The edited month is not one the split reads; a folder in place of its
    // file cannot be read or replaced.
    app.current_date = d(2024, 11, 10);
    app.work_day_store = disk(dir.path(), app.current_date);
    send(&mut app, WorkDayMsg::EditStart);
    std::fs::create_dir(dir.path().join("work_days").join("2024-11.json")).unwrap();
    app.clock = fixed(JAN15_0030);
    send(&mut app, WorkDayMsg::EditSave);

    let text = banner(&app);
    assert!(text.contains("14.01.2025 was never ended"), "{text}");
    assert!(text.contains("Failed to save work day: "), "{text}");
}

/// Another page and the day of a member empty the banner, but nobody has seen this line yet.
#[test]
fn what_the_split_says_stays_when_the_first_click_after_midnight_empties_the_banner() {
    let open = |page| Message::Nav(NavMsg::PageChanged(page));
    let view = Message::Team(TeamMsg::ImpersonationStart(9));
    for first_click in [open(Page::Vacation), view] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = started_jan14(dir.path());
        app.settings.midnight_split_since = Some(d(2025, 1, 15));
        app.team_settings.members = vec![team_member(9, "Wheatley")];
        app.clock = fixed(JAN15_0030);
        drop(app.update(first_click));
        let text = banner(&app);
        assert!(text.contains("14.01.2025 was never ended"), "{text}");

        drop(app.update(open(Page::Day)));
        assert_eq!(app.notices.text(), None, "seen by then");
    }
}

#[test]
fn ending_yesterday_in_edit_leaves_nothing_to_split() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    send(&mut app, WorkDayMsg::EditStart);
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    send(&mut app, WorkDayMsg::EndInputChanged("23:00".into()));
    send(&mut app, WorkDayMsg::EditSave);
    tick(&mut app);

    let store = disk(dir.path(), d(2025, 1, 14));
    let jan14 = store.get(d(2025, 1, 14)).unwrap();
    assert_eq!(jan14.day_end(), Some(DayEnd::At(t(23, 0))));
    assert!(!jan14.ends_at_midnight);
    assert!(store.get(d(2025, 1, 15)).is_none());
    assert!(app.work_day_store.get(d(2025, 1, 15)).is_none());
}

#[test]
fn tray_transition_while_pending_discards_the_edit_then_ends_today() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    send(&mut app, WorkDayMsg::EditStart);
    send(&mut app, WorkDayMsg::StartInputChanged("20:00".into()));
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    app.clock = fixed(JAN15_0130);
    send(&mut app, WorkDayMsg::End);

    assert!(!app.work_day_edit.edit_mode);
    assert!(banner(&app).contains("discarded"), "{}", banner(&app));
    let store = disk(dir.path(), d(2025, 1, 14));
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 14)).unwrap()),
        span("21:00", "24:00")
    );
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 15)).unwrap()),
        span("00:00", "01:30")
    );
}

#[test]
fn tray_phase_follows_the_split() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    app.clock = at_utc(d(2025, 1, 14), 23, 30);
    send(&mut app, WorkDayMsg::StartBreak);
    app.tray.as_ref().unwrap().show(Some(WorkPhase::NotStarted));
    app.clock = fixed(JAN15_0030);
    // Any message reads the clock; this one does not sync the tray itself.
    drop(app.update(Message::TabPressed { shift: false }));
    assert_eq!(app.tray.as_ref().unwrap().phase(), Some(WorkPhase::OnBreak));
}

#[test]
fn an_existing_later_record_stops_the_continuation() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), open_at(d(2025, 1, 12), 21, 0));
    write(dir.path(), ended(d(2025, 1, 14), (8, 0), (17, 0)));
    let mut app = EasyHarvest::test_instance(dir.path());
    app.midnight = MidnightState::new(d(2025, 1, 14));
    app.clock = at_utc(d(2025, 1, 15), 10, 0);
    tick(&mut app);

    let store = disk(dir.path(), d(2025, 1, 12));
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 12)).unwrap()),
        span("21:00", "24:00")
    );
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 13)).unwrap()),
        span("00:00", "24:00")
    );
    let jan14 = store.get(d(2025, 1, 14)).unwrap();
    assert_eq!(hh_mm(jan14), span("08:00", "17:00"));
    assert!(!jan14.ends_at_midnight);
    assert!(store.get(d(2025, 1, 15)).is_none());
    let text = banner(&app);
    assert!(
        text.contains("12.01.2025") && text.contains("ended at midnight"),
        "{text}"
    );
}

#[test]
fn a_later_record_without_a_start_does_not_stop_the_continuation() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), open_at(d(2025, 1, 12), 21, 0));
    write(dir.path(), WorkDay::new(d(2025, 1, 13)));
    let mut app = EasyHarvest::test_instance(dir.path());
    app.midnight = MidnightState::new(d(2025, 1, 14));
    tick(&mut app);

    let store = disk(dir.path(), d(2025, 1, 12));
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 13)).unwrap()),
        span("00:00", "24:00")
    );
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 14)).unwrap()),
        span("00:00", "24:00")
    );
    assert_eq!(
        store.get(d(2025, 1, 15)).unwrap().phase(),
        WorkPhase::Working
    );
    assert_eq!(app.notices.text(), None);
}

#[test]
fn open_day_before_split_since_gets_the_correction_banner() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), open_at(d(2025, 1, 13), 21, 0));
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.midnight_split_since = Some(d(2025, 1, 14));
    app.midnight = MidnightState::new(d(2025, 1, 14));
    tick(&mut app);

    let store = disk(dir.path(), d(2025, 1, 13));
    assert_eq!(store.get(d(2025, 1, 13)).unwrap().day_end(), None);
    assert!(store.get(d(2025, 1, 14)).is_none());
    let text = banner(&app);
    assert!(
        text.contains("13.01.2025") && text.contains("never ended"),
        "{text}"
    );
}

#[test]
fn split_reads_month_files_fresh_and_is_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    // Another machine ended the day and synced the file.
    write(dir.path(), ended(d(2025, 1, 14), (21, 0), (23, 0)));
    app.clock = fixed(JAN15_0030);
    tick(&mut app);

    let file = dir.path().join("work_days/2025-01.json");
    let store = disk(dir.path(), d(2025, 1, 14));
    assert_eq!(
        hh_mm(store.get(d(2025, 1, 14)).unwrap()),
        span("21:00", "23:00")
    );
    assert!(store.get(d(2025, 1, 15)).is_none());
    assert!(app.work_day_store.get(d(2025, 1, 15)).is_none());

    let before = file_state(&file);
    app.clock = at_utc(d(2025, 1, 16), 0, 30);
    tick(&mut app);
    assert_eq!(file_state(&file), before);
    assert_eq!(app.notices.text(), None);
}

#[test]
fn a_transition_after_a_fresh_read_keeps_the_other_machines_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    // Another machine ended the day and synced the file.
    write(dir.path(), ended(d(2025, 1, 14), (21, 0), (23, 0)));
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    assert_eq!(
        hh_mm(app.work_day_store.get(d(2025, 1, 14)).unwrap()),
        span("21:00", "23:00")
    );
    send(&mut app, WorkDayMsg::End);

    let jan14 = disk(dir.path(), d(2025, 1, 14));
    assert_eq!(
        hh_mm(jan14.get(d(2025, 1, 14)).unwrap()),
        span("21:00", "23:00")
    );
}

/// A shown month whose file `damage` removes or corrupts after startup keeps
/// every other day through a clock read with nothing to split and a transition.
fn month_file_lost_then_transition(damage: impl FnOnce(&Path)) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    app.work_day_store
        .set(ended(d(2025, 1, 10), (8, 0), (17, 0)));
    app.work_day_store.save(dir.path()).unwrap();
    damage(&dir.path().join("work_days/2025-01.json"));
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    send(&mut app, WorkDayMsg::Start);
    // A missing file is written anew only after a minute.
    app.clock = fixed(JAN15_0130);
    send(&mut app, WorkDayMsg::Start);

    let store = disk(dir.path(), d(2025, 1, 1));
    assert!(store.get(d(2025, 1, 10)).is_some());
    assert!(store.get(d(2025, 1, 14)).is_some());
    assert!(store.get(d(2025, 1, 15)).is_some());
}

#[test]
fn a_missing_month_file_does_not_truncate_the_month_at_a_transition() {
    month_file_lost_then_transition(|file| std::fs::remove_file(file).unwrap());
}

#[test]
fn a_corrupt_month_file_does_not_truncate_the_month_at_a_transition() {
    month_file_lost_then_transition(|file| std::fs::write(file, b"not json").unwrap());
}

/// The bytes of `path` and, on Unix, its inode: an atomic rewrite with the
/// same bytes still changes the inode.
fn file_state(path: &Path) -> (Vec<u8>, Option<u64>) {
    #[cfg(unix)]
    let id = {
        use std::os::unix::fs::MetadataExt;
        Some(std::fs::metadata(path).unwrap().ino())
    };
    #[cfg(not(unix))]
    let id = None;
    (std::fs::read(path).unwrap(), id)
}

#[test]
fn a_second_forward_change_after_a_split_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    app.clock = fixed(JAN15_0030);
    tick(&mut app);
    let file = dir.path().join("work_days/2025-01.json");
    let before = file_state(&file);
    // Not a forward change by itself: pretend another date was seen in between.
    app.midnight = MidnightState::new(d(2025, 1, 14));
    tick(&mut app);
    assert_eq!(file_state(&file), before);
}

#[test]
fn unreadable_month_file_blocks_the_split() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_jan14(dir.path());
    let work_days = dir.path().join("work_days");
    std::fs::remove_file(work_days.join("2025-01.json")).unwrap();
    std::fs::create_dir(work_days.join("2025-01.json")).unwrap();
    app.clock = fixed(JAN15_0030);
    tick(&mut app);

    assert!(
        banner(&app).contains("Failed to save work day"),
        "{}",
        banner(&app)
    );
    let names: Vec<_> = std::fs::read_dir(&work_days)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["2025-01.json"]);
}

#[test]
fn unreadable_receiving_month_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let dec31 = d(2024, 12, 31);
    let mut app = EasyHarvest::test_instance(dir.path());
    app.settings.midnight_split_since = Some(d(2024, 12, 1));
    app.clock = at_utc(dec31, 21, 0);
    app.current_date = d(2024, 12, 15);
    app.maybe_reload_work_day_store();
    send(&mut app, WorkDayMsg::Start);
    let december = dir.path().join("work_days/2024-12.json");
    let before = file_state(&december);
    std::fs::create_dir(dir.path().join("work_days/2025-01.json")).unwrap();
    app.clock = at_utc(d(2025, 1, 1), 0, 30);
    tick(&mut app);

    assert_eq!(file_state(&december), before);
    assert!(
        banner(&app).contains("Failed to save work day"),
        "{}",
        banner(&app)
    );
}

#[test]
fn split_across_month_and_year_boundaries_writes_both_files() {
    for (open, today) in [
        (d(2026, 11, 30), d(2026, 12, 1)),
        (d(2026, 12, 31), d(2027, 1, 1)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = EasyHarvest::test_instance(dir.path());
        app.clock = at_utc(open, 21, 0);
        app.current_date = d(open.year(), open.month(), 15);
        app.maybe_reload_work_day_store();
        send(&mut app, WorkDayMsg::Start);
        app.clock = at_utc(today, 0, 30);
        tick(&mut app);

        assert_eq!(
            app.work_day_store.get(open).unwrap().day_end(),
            Some(DayEnd::Midnight)
        );
        let today_record = disk(dir.path(), today);
        let day = today_record.get(today).unwrap();
        assert_eq!(day.start_time, Some(t(0, 0)));
        assert_eq!(day.phase(), WorkPhase::Working);
        assert_eq!(
            disk(dir.path(), open).get(open).unwrap().day_end(),
            Some(DayEnd::Midnight)
        );
    }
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
    let banner = stores.notices.text().unwrap();
    assert!(banner.contains("14.01.2025"), "{banner}");
    assert_eq!(stores.midnight.split_days.len(), 2);
}

/// The app after a start-up at 08:00 on `today` with a work day running
/// since 22:00 on `open` and no file for today's month yet; the tray phase
/// is synced as at start-up.
fn started_after_gap(dir: &Path, open: Date, today: Date) -> EasyHarvest {
    let settings = Settings {
        data_dir: dir.to_path_buf(),
        midnight_split_since: Some(open),
        ..Default::default()
    };
    easy_harvest_store::settings::save(&settings).unwrap();
    write(dir, open_at(open, 22, 0));
    let bootstrap = easy_harvest_store::bootstrap::BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    let now = instant_utc(today, 8, 0);
    let stores = super::super::load_startup_stores(&bootstrap, None, (now, &Zone::utc()), false);
    let mut app = EasyHarvest::test_instance(dir);
    app.clock = at_utc(today, 8, 0);
    app.current_date = today;
    app.midnight = stores.midnight;
    app.work_day_store = stores.work_day_store;
    (app.now_stamp, app.zone, app.now) = app.clock.read();
    app.sync_tray_phase();
    app
}

/// A start-up after `open`'s month ended keeps every day the split created
/// through the first transition.
fn startup_across_months_keeps_the_split_days(open: Date, today: Date) {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_after_gap(dir.path(), open, today);
    let day = app.work_day_store.get(today).unwrap();
    assert_eq!(day.start_time, Some(t(0, 0)));
    assert_eq!(app.tray.as_ref().unwrap().phase(), Some(WorkPhase::Working));
    send(&mut app, WorkDayMsg::End);

    let store = disk(dir.path(), today);
    let mut date = d(today.year(), today.month(), 1);
    while date < today {
        let day = store.get(date).unwrap();
        assert_eq!(hh_mm(day), span("00:00", "24:00"));
        date = date.add_days(1).unwrap();
    }
    assert_eq!(hh_mm(store.get(today).unwrap()), span("00:00", "08:00"));
    let open_day = disk(dir.path(), open);
    assert_eq!(hh_mm(open_day.get(open).unwrap()), span("22:00", "24:00"));
}

#[test]
fn startup_across_month_boundary_keeps_the_continuation() {
    startup_across_months_keeps_the_split_days(d(2025, 1, 31), d(2025, 2, 3));
}

#[test]
fn startup_across_year_boundary_keeps_the_continuation() {
    startup_across_months_keeps_the_split_days(d(2026, 12, 31), d(2027, 1, 2));
}

#[test]
fn a_shown_next_month_the_split_creates_is_adopted() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.clock = at_utc(d(2025, 1, 31), 21, 0);
    app.current_date = d(2025, 1, 31);
    send(&mut app, WorkDayMsg::Start);
    let feb10 = d(2025, 2, 10);
    app.current_date = feb10;
    app.maybe_reload_work_day_store();
    app.clock = at_utc(d(2025, 2, 1), 0, 30);
    tick(&mut app);
    assert_eq!(app.current_date, feb10);
    app.clock = at_utc(d(2025, 2, 1), 1, 30);
    send(&mut app, WorkDayMsg::End);

    let feb1 = disk(dir.path(), feb10);
    assert_eq!(
        hh_mm(feb1.get(d(2025, 2, 1)).unwrap()),
        span("00:00", "01:30")
    );
}

/// The app on `shown`, its clock at `before`, after one tick there.
fn shown_on(dir: &Path, shown: Date, before: Clock) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.current_date = shown;
    app.clock = before;
    app.work_day_store = WorkDayStore::load(dir, shown.year(), shown.month()).0;
    tick(&mut app);
    app
}

#[test]
fn view_follow_loads_the_new_month() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = shown_on(dir.path(), d(2025, 1, 31), at_utc(d(2025, 1, 31), 23, 0));
    app.clock = at_utc(d(2025, 2, 1), 0, 30);
    tick(&mut app);
    assert_eq!(app.current_date, d(2025, 2, 1));
    assert_eq!(app.work_day_store.month, 2);
}

#[test]
fn view_stays_when_showing_another_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = shown_on(dir.path(), d(2025, 1, 10), at_utc(d(2025, 1, 14), 23, 0));
    app.clock = at_utc(d(2025, 1, 15), 0, 30);
    tick(&mut app);
    assert_eq!(app.current_date, d(2025, 1, 10));
}

#[test]
fn view_stays_while_an_edit_or_entry_form_is_open() {
    let jan14 = d(2025, 1, 14);
    for edit in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = shown_on(dir.path(), jan14, at_utc(jan14, 23, 0));
        if edit {
            app.work_day_edit.edit_mode = true;
        } else {
            app.entry_form = Some(crate::app::EntryForm::new());
        }
        app.clock = at_utc(d(2025, 1, 15), 0, 30);
        tick(&mut app);
        assert_eq!(app.current_date, jan14);
        app.work_day_edit.edit_mode = false;
        app.entry_form = None;
        app.clock = at_utc(d(2025, 1, 15), 0, 40);
        tick(&mut app);
        assert_eq!(app.current_date, jan14);
    }
}

#[test]
fn backward_date_change_does_not_move_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = shown_on(dir.path(), d(2025, 1, 15), at_utc(d(2025, 1, 15), 1, 0));
    app.clock = at_utc(d(2025, 1, 14), 23, 0);
    tick(&mut app);
    assert_eq!(app.current_date, d(2025, 1, 15));
}

#[test]
fn edit_save_in_the_missing_hour_shows_the_dst_banner() {
    let dir = tempfile::tempdir().unwrap();
    let mar29 = d(2026, 3, 29);
    let zone = Zone::named("Europe/Zurich").unwrap();
    let at = zone.instant(mar29, t(10, 0), None).unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.clock = Clock::FixedIn(at, zone);
    app.current_date = mar29;
    send(&mut app, WorkDayMsg::EditStart);
    send(&mut app, WorkDayMsg::StartInputChanged("02:30".into()));
    send(&mut app, WorkDayMsg::EditSave);
    assert!(banner(&app).contains("daylight saving"), "{}", banner(&app));
    assert!(app.work_day_edit.edit_mode);
    assert_eq!(app.work_day_store.get_or_default(mar29).start_time, None);
    assert_eq!(
        disk(dir.path(), mar29).get_or_default(mar29).start_time,
        None
    );
}

/// The view idly shows 14 January; the laptop sleeps and wakes on 15 January 08:00, so the
/// next message is the first one of the new day.
fn asleep_over_midnight(dir: &Path) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.clock = at_utc(d(2025, 1, 14), 21, 0);
    app.current_date = d(2025, 1, 14);
    tick(&mut app);
    app.clock = at_utc(d(2025, 1, 15), 8, 0);
    app
}

fn entry_click(msg: crate::app::EntryMsg) -> Message {
    Message::Entry(Box::new(msg))
}

#[test]
fn a_form_opened_by_the_first_click_after_midnight_books_on_the_shown_day() {
    use crate::app::EntryMsg;
    let dir = tempfile::tempdir().unwrap();
    let mut app = asleep_over_midnight(dir.path());
    drop(app.update(entry_click(EntryMsg::ShowForm)));
    assert!(app.entry_form.is_some());
    assert_eq!(app.current_date, d(2025, 1, 14));
    tick(&mut app);
    assert_eq!(app.current_date, d(2025, 1, 14), "the open form keeps it");
}

#[test]
fn a_delete_question_after_midnight_stays_on_the_shown_day() {
    use crate::app::harvest_stub::entry;
    use crate::app::{ListEntry, PensumMsg, Person};
    let dir = tempfile::tempdir().unwrap();
    let mut app = asleep_over_midnight(dir.path());
    let question = ListEntry::DayEntry(5);
    app.entries = vec![entry(5, "2025-01-14", 1.0, 1, false)];
    drop(app.update(Message::Pensum(PensumMsg::DeleteAsk(Person::Own, question))));
    assert!(app.is_asking_to_delete(Person::Own, question));
    assert_eq!(app.current_date, d(2025, 1, 14));
}

#[test]
fn a_date_chosen_after_midnight_counts_from_the_shown_day() {
    for (msg, want) in [
        (NavMsg::DatePrev, d(2025, 1, 13)),
        (NavMsg::DateNext, d(2025, 1, 15)),
        (NavMsg::DateToday, d(2025, 1, 15)),
        (NavMsg::DatePickerSelect(d(2025, 1, 14)), d(2025, 1, 14)),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = asleep_over_midnight(dir.path());
        let name = format!("{msg:?}");
        drop(app.update(Message::Nav(msg)));
        assert_eq!(app.current_date, want, "{name}");
    }
}

#[test]
fn a_finished_edit_after_midnight_saves_the_shown_day() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.clock = at_utc(d(2025, 1, 14), 21, 0);
    app.current_date = d(2025, 1, 14);
    send(&mut app, WorkDayMsg::EditStart);
    send(&mut app, WorkDayMsg::StartInputChanged("08:00".into()));
    send(&mut app, WorkDayMsg::EndInputChanged("17:00".into()));
    app.clock = at_utc(d(2025, 1, 15), 8, 0);
    send(&mut app, WorkDayMsg::EditSave);
    let saved = disk(dir.path(), d(2025, 1, 14)).get_or_default(d(2025, 1, 14));
    assert_eq!(hh_mm(&saved), span("08:00", "17:00"));
}

#[test]
fn a_hidden_window_still_reads_the_clock() {
    use crate::app::subscription::tick_period;
    assert!(tick_period(false) <= std::time::Duration::from_secs(60));
    let dir = tempfile::tempdir().unwrap();
    let mut app = asleep_over_midnight(dir.path());
    app.window.visible = false;
    app.own_mut().first_work_day = Some(d(2024, 1, 1));
    tick(&mut app);
    assert_eq!(app.current_date, d(2025, 1, 15));
    assert_eq!(
        app.unsubmitted_checked_at, None,
        "no Harvest check in the tray"
    );
}

/// The tray menu still offers yesterday's "Resume Day" when the first click after midnight
/// arrives.
#[test]
fn resume_on_a_day_that_was_not_started_starts_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.current_date = d(2025, 1, 14);
    app.clock = at_utc(d(2025, 1, 14), 21, 0);
    app.work_day_store
        .set(ended(d(2025, 1, 14), (8, 0), (17, 0)));
    tick(&mut app);
    app.clock = at_utc(d(2025, 1, 15), 8, 0);
    send(&mut app, WorkDayMsg::Resume);
    let today = disk(dir.path(), d(2025, 1, 15)).get_or_default(d(2025, 1, 15));
    assert_eq!(today.phase(), WorkPhase::Working);
    assert_eq!(hh_mm(&today).0.as_deref(), Some("08:00"));
}

/// The app after a start on 15 Jan at 08:00 whose split ended the open 14 Jan
/// at midnight, while the other computer had ended it at 18:00.
fn started_before_the_sync(dir: &Path) -> EasyHarvest {
    started_after_gap(dir, d(2025, 1, 14), d(2025, 1, 15))
}

#[test]
fn an_end_that_arrives_after_the_startup_split_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_before_the_sync(dir.path());
    let (jan14, jan15) = (d(2025, 1, 14), d(2025, 1, 15));
    assert!(app.work_day_store.get(jan15).is_some());
    tick(&mut app);
    assert_eq!(app.notices.text(), None);

    // The sync puts the other computer's end into the file; the invented
    // continuation is still in it.
    write(dir.path(), ended(jan14, (22, 0), (23, 0)));
    tick(&mut app);
    let store = disk(dir.path(), jan14);
    assert_eq!(hh_mm(store.get(jan14).unwrap()), span("22:00", "23:00"));
    assert!(store.get(jan15).is_none());
    assert_eq!(app.work_day_store.get(jan14), store.get(jan14));
    assert!(app.work_day_store.get(jan15).is_none());
    assert_eq!(
        banner(&app),
        "The work day of 14.01.2025 was ended on another computer; that end is used instead of midnight. Check the days after it."
    );

    // Said once, and a start is a normal start again.
    app.notices.clear();
    send(&mut app, WorkDayMsg::Start);
    assert_eq!(app.notices.text(), None);
    let store = disk(dir.path(), jan15);
    assert_eq!(store.get(jan15).unwrap().start_time, Some(t(8, 0)));
}

#[test]
fn a_continued_day_the_user_changed_stays_when_the_end_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_before_the_sync(dir.path());
    let jan15 = d(2025, 1, 15);
    send(&mut app, WorkDayMsg::End);
    write(dir.path(), ended(d(2025, 1, 14), (22, 0), (23, 0)));
    tick(&mut app);
    let store = disk(dir.path(), jan15);
    assert_eq!(hh_mm(store.get(jan15).unwrap()), span("00:00", "08:00"));
    assert!(banner(&app).contains("14.01.2025"));
}

/// The removed continuation was running; ending it must not leave an end without a start.
#[test]
fn an_end_pressed_as_the_other_end_arrives_ends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = started_before_the_sync(dir.path());
    let jan15 = d(2025, 1, 15);
    write(dir.path(), ended(d(2025, 1, 14), (22, 0), (23, 0)));
    send(&mut app, WorkDayMsg::End);
    assert!(disk(dir.path(), jan15).get(jan15).is_none());
    assert!(app.work_day_store.get(jan15).is_none());
    assert!(banner(&app).starts_with("The work day of 14.01.2025 was ended on another computer"));
}

#[test]
fn an_end_that_arrives_removes_the_continuation_in_the_next_month() {
    let dir = tempfile::tempdir().unwrap();
    let (jan31, feb1) = (d(2025, 1, 31), d(2025, 2, 1));
    let mut app = started_after_gap(dir.path(), jan31, feb1);
    assert!(disk(dir.path(), feb1).get(feb1).is_some());
    write(dir.path(), ended(jan31, (22, 0), (23, 0)));
    tick(&mut app);
    assert!(disk(dir.path(), feb1).get(feb1).is_none());
    assert!(app.work_day_store.get(feb1).is_none());
}

mod day_question;
mod month_files;
mod new_day;
mod new_year;
