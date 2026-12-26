//! The files of a folder that is still syncing arrive one after the other, and the app starts or
//! looks in between. Nothing about the past changed, so every figure stays.

use super::two_computers::{push_adjustment, reduce};
use super::*;
use crate::app::{BootstrapConfig, MidnightState, load_startup_stores};

const SETTINGS: &str = "settings.json";
const TEAM: &str = "team_settings.json";
pub(super) const ADJUSTMENTS: &str = "overtime_adjustments.json";
const HISTORY: &str = "pensum_history.json";

/// The app as a real start on `date` leaves it, with its jobs done.
pub(super) async fn started(dir: &Path, url: &str, date: Date) -> EasyHarvest {
    let bootstrap = BootstrapConfig {
        data_dir: dir.to_path_buf(),
    };
    let (noon, zone) = (Time::new(12, 0, 0).unwrap(), Zone::utc());
    let at = zone.instant(date, noon, None).unwrap();
    let stores = load_startup_stores(&bootstrap, None, (at, &zone), false);
    let mut app = connected(dir, url);
    app.clock = Clock::Fixed(at);
    app.now = zone.local(at);
    app.current_date = date;
    app.midnight = MidnightState::new(date);
    app.settings = stores.settings;
    app.settings_seen = stores.settings_seen;
    app.settings_writes = stores.settings_writes;
    app.team_settings = stores.team_settings;
    app.overtime_adjustments = stores.overtime_adjustments;
    app.pensum = stores.pensum;
    app.start_with_loaded_history();
    let jobs = app.start_carryover_jobs();
    finish(&mut app, jobs).await;
    app
}

pub(super) async fn look(app: &mut EasyHarvest) {
    let look = app.follow_other_computers_on_page();
    finish(app, look).await;
}

/// 100 % until 2022 and 80 % since, with one hour too much each year.
pub(super) fn harvest() -> String {
    let mut pensum = Pensum::constant(pct(100.0));
    let percentage = pct(80.0);
    let change = PensumChange { percentage };
    pensum.changes.insert(d(2023, 1, 1), change);
    stub(move |request, _| entry_list(&worked(&pensum, asked(request).1, 1.0, 20))).0
}

/// A folder of v1.13.0: everyone since 2021, 80 % now, the balance kept by hand with adjustments
/// of 200 hours in 2021. What this version would calculate from it is something else.
pub(super) fn old_folder(url: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), url, 2021);
    let years = 2022..=2025;
    let kept = |year| YearCarryover {
        holiday_hours: 6.56 * 3.0,
        overtime_hours: f64::from(year - 2000),
        ..Default::default()
    };
    let carryover: BTreeMap<_, _> = years.map(|year| (year, kept(year))).collect();
    app.settings.carryover = carryover.clone();
    app.settings.work_percentage = 0.8;
    let sam = &mut app.team_settings.members[0];
    sam.carryover = carryover;
    sam.work_percentage = 0.8;
    for who in BOTH {
        push_adjustment(&mut app, dir.path(), who, 2021);
    }
    easy_harvest_store::settings::save(&app.settings).unwrap();
    assert!(!dir.path().join(HISTORY).exists());
    dir
}

/// [`old_folder`] in which Sam has no vacation tasks, so those of the user count.
pub(super) fn old_folder_without_tasks_of_sam(url: &str) -> tempfile::TempDir {
    let dir = old_folder(url);
    let mut team = Tracked::<easy_harvest_core::state::team::TeamSettings>::load(dir.path()).0;
    team.member_mut(9).unwrap().holiday_task_ids.clear();
    team.save(dir.path()).unwrap();
    dir
}

pub(super) type Figures = [[(i64, i64); 4]; 2];

/// Days and hours carried into 2022 to 2025, in hundredths.
pub(super) fn figures(app: &EasyHarvest) -> Figures {
    let hundredths = |value: f64| format!("{:.0}", value * 100.0).parse().unwrap();
    BOTH.map(|who| {
        [2022, 2023, 2024, 2025].map(|year| {
            let carried = app.year_inputs(who, year).unwrap().carried;
            let (days, hours) = (carried.vacation_days, carried.overtime_hours);
            (hundredths(days), hundredths(hours))
        })
    })
}

fn orders(files: &[&'static str]) -> Vec<Vec<&'static str>> {
    if files.is_empty() {
        return vec![Vec::new()];
    }
    let mut all = Vec::new();
    for (n, &first) in files.iter().enumerate() {
        let mut rest = files.to_vec();
        rest.remove(n);
        all.extend(orders(&rest).into_iter().map(|mut order| {
            order.insert(0, first);
            order
        }));
    }
    all
}

/// How the files are late, and whether the app starts again after each one or only looks.
const WAYS: [(bool, bool); 4] = [(false, true), (true, true), (false, false), (true, false)];

/// Takes `files` away or leaves the first half of each, and brings them back in every order, each
/// in the next `ways` of [`WAYS`].
async fn in_every_order(
    folder: impl AsyncFn() -> (tempfile::TempDir, Figures),
    files: &[&'static str],
    ways: usize,
    url: &str,
) {
    let mut next_ways = WAYS.into_iter().cycle();
    for order in orders(files) {
        for (is_half_synced, is_restarted) in next_ways.by_ref().take(ways) {
            let what = format!("{order:?}, half: {is_half_synced}, restarts: {is_restarted}");
            let (dir, expected) = folder().await;
            let read = |file: &&str| std::fs::read(dir.path().join(file)).unwrap();
            let synced: Vec<_> = order.iter().map(read).collect();
            for (file, bytes) in order.iter().zip(&synced) {
                let path = dir.path().join(file);
                if is_half_synced {
                    std::fs::write(path, &bytes[..bytes.len() / 2]).unwrap();
                } else {
                    std::fs::remove_file(path).unwrap();
                }
            }
            let mut day = d(2025, 1, 15);
            let mut app = started(dir.path(), url, day).await;
            for (file, bytes) in order.iter().zip(&synced) {
                std::fs::write(dir.path().join(file), bytes).unwrap();
                if is_restarted {
                    app = started(dir.path(), url, day).await;
                }
                look(&mut app).await;
            }
            assert_eq!(figures(&app), expected, "{what}, before the next start");
            for _ in 0..2 {
                day = day.add_days(1).unwrap();
                app = started(dir.path(), url, day).await;
                look(&mut app).await;
                assert_eq!(figures(&app), expected, "{what}");
                for who in BOTH {
                    assert_eq!(app.carryover_note(who), None, "{what} {who:?}");
                }
            }
        }
    }
}

#[tokio::test]
async fn figures_of_v1_13_0_stay_in_whatever_order_its_files_arrive() {
    let url = harvest();
    let folder = async || {
        let kept = [2200, 2300, 2400, 2500].map(|hours| (300, hours));
        (old_folder(&url), [kept; 2])
    };
    in_every_order(folder, &[SETTINGS, TEAM, ADJUSTMENTS], 4, &url).await;
}

/// The vacation tasks that count for Sam come with another file than Sam.
#[tokio::test]
async fn figures_of_v1_13_0_stay_for_a_member_without_own_tasks() {
    let url = harvest();
    let folder = async || {
        let kept = [2200, 2300, 2400, 2500].map(|hours| (300, hours));
        (old_folder_without_tasks_of_sam(&url), [kept; 2])
    };
    in_every_order(folder, &[SETTINGS, TEAM, ADJUSTMENTS], 4, &url).await;
}

/// Has everything calculated by this version.
pub(super) async fn calculate_all(app: &mut EasyHarvest) -> Figures {
    for who in BOTH {
        let reset = app.on_carryover_reset(who);
        finish(app, reset).await;
    }
    let calculated = figures(app);
    assert!(calculated[0][0].1 > 20_000, "{calculated:?}");
    calculated
}

/// Everything in `dir` calculated by this version.
async fn calculated(dir: tempfile::TempDir, url: &str) -> (tempfile::TempDir, Figures) {
    let mut app = started(dir.path(), url, d(2025, 1, 14)).await;
    let calculated = calculate_all(&mut app).await;
    (dir, calculated)
}

#[tokio::test]
async fn figures_of_this_version_stay_in_whatever_order_its_files_arrive() {
    let url = harvest();
    let folder = async || calculated(old_folder(&url), &url).await;
    let files = [SETTINGS, TEAM, ADJUSTMENTS, HISTORY];
    Box::pin(in_every_order(folder, &files, 1, &url)).await;
}

/// The usual start on a second computer.
#[tokio::test]
async fn figures_of_this_version_stay_when_the_settings_come_first() {
    let url = harvest();
    let folder = async || calculated(old_folder(&url), &url).await;
    let files = [TEAM, ADJUSTMENTS, HISTORY];
    Box::pin(in_every_order(folder, &files, 4, &url)).await;
}

#[tokio::test]
async fn figures_of_this_version_stay_for_a_member_without_own_tasks() {
    let url = harvest();
    let folder = async || calculated(old_folder_without_tasks_of_sam(&url), &url).await;
    let files = [SETTINGS, TEAM, ADJUSTMENTS, HISTORY];
    Box::pin(in_every_order(folder, &files, 1, &url)).await;
}

/// A file that never was looks like one that is late. After a week it is taken for the first.
#[tokio::test]
async fn an_adjustment_is_found_after_a_week_without_its_file() {
    let url = harvest();
    for (day, is_calculated) in [(15, false), (21, false), (22, true)] {
        let dir = old_folder(&url);
        std::fs::remove_file(dir.path().join(ADJUSTMENTS)).unwrap();
        drop(started(dir.path(), &url, d(2025, 1, 15)).await);
        let mut app = started(dir.path(), &url, d(2025, 1, day)).await;
        assert_eq!(figures(&app)[0][1], (300, 2300), "{day} January");
        // As v1.13.0 enters it.
        let mut there = EasyHarvest::test_instance(dir.path());
        push_adjustment(&mut there, dir.path(), Person::Own, 2022);
        look(&mut app).await;
        let hours = figures(&app)[0][1].1;
        assert_eq!(hours != 2300, is_calculated, "{day} January: {hours}");
    }
}

/// What makes the app look at the folder.
fn looks() -> [(&'static str, Message); 3] {
    [
        ("page", Message::Nav(NavMsg::PageChanged(Page::Settings))),
        ("tray", Message::TrayToggle),
        ("new day", Message::WorkDay(WorkDayMsg::Tick)),
    ]
}

/// A booking of last year grew from 5 to 15 hours after the other computer had calculated.
#[tokio::test]
async fn a_late_history_calculates_last_year_again_as_a_start_does() {
    for (name, message) in looks() {
        let is_changed = Arc::new(AtomicBool::new(false));
        let changed = Arc::clone(&is_changed);
        let (url, _) = stub(move |request, _| {
            // A new day also asks for its entries and the weeks that are not submitted.
            if !request.path.contains("from=202") || request.path.contains("from=2025") {
                return entry_list(&[]);
            }
            let hours = if changed.load(Ordering::SeqCst) {
                15.0
            } else {
                5.0
            };
            let day = format!("{}-06-04", asked(request).1);
            entry_list(&[entry_json(1, &day, hours, 1, false)])
        });
        let dir = tempfile::tempdir().unwrap();
        let mut other = app(dir.path(), &url, 2023);
        for who in BOTH {
            calculate(&mut other, who).await;
        }
        assert!(other.save_team_or_warn());
        other.settings.pensum_history_since = Some(d(2025, 1, 1));
        other.settings.zero_carryovers_checked = None;
        other.save_settings().unwrap();
        let carried =
            |app: &EasyHarvest| BOTH.map(|who| app.year_inputs(who, 2025).unwrap().carried);
        let before = carried(&other);

        let history = std::fs::read(dir.path().join(HISTORY)).unwrap();
        std::fs::remove_file(dir.path().join(HISTORY)).unwrap();
        is_changed.store(true, Ordering::SeqCst);
        let mut late = started(dir.path(), &url, d(2025, 1, 15)).await;
        assert!(!late.has_usable_history(), "{name}");
        std::fs::write(dir.path().join(HISTORY), &history).unwrap();
        if name == "new day" {
            let (noon, zone) = (Time::new(12, 0, 0).unwrap(), Zone::utc());
            late.clock = Clock::Fixed(zone.instant(d(2025, 1, 16), noon, None).unwrap());
        }
        run(&mut late, message).await;
        for (now, before) in carried(&late).iter().zip(&before) {
            let more = now.overtime_hours - before.overtime_hours;
            assert!((more - 10.0).abs() < 1e-6, "{name}: {more}");
        }
        assert!(late.settings.zero_carryovers_checked.is_some(), "{name}");

        std::fs::write(dir.path().join(HISTORY), history).unwrap();
        let start = started(dir.path(), &url, d(2025, 1, 15)).await;
        assert_eq!(carried(&late), carried(&start), "{name}");
    }
}

/// After another pensum the fields v1.13.0 reads hold what this version calculated.
async fn assert_old_fields_follow(dir: &Path, url: &str) {
    let mut app = started(dir, url, d(2025, 1, 30)).await;
    change(&mut app, Person::Own, |own| reduce(own, 2023));
    calculate(&mut app, Person::Own).await;
    let into_2025 = stored(&app, Person::Own).carryover[&2025].overtime_hours;
    // Calculated anew, and without the 200 hours, whose file is gone.
    assert_eq!((into_2025 * 100.0).round(), 61_818.0);
    let old = old_field(&app, Person::Own)[&2025].overtime_hours;
    assert!(is_same(old, into_2025), "{old} instead of {into_2025}");
}

/// Everything is calculated with 200 hours of an adjustment, and its file does not come back.
#[tokio::test]
async fn older_versions_get_new_figures_also_when_the_adjustments_are_gone_for_good() {
    let url = super::two_computers::harvest();
    let dir = tempfile::tempdir().unwrap();
    let mut before = app(dir.path(), &url, 2021);
    push_adjustment(&mut before, dir.path(), Person::Own, 2021);
    calculate(&mut before, Person::Own).await;
    before.settings.pensum_history_since = Some(d(2025, 1, 1));
    assert!(before.save_team_or_warn() && before.save_settings_or_warn());
    std::fs::remove_file(dir.path().join(ADJUSTMENTS)).unwrap();
    assert_old_fields_follow(dir.path(), &url).await;
}

/// The user's entry goes into another folder, and the file with the adjustments does not.
#[tokio::test]
async fn older_versions_get_new_figures_in_a_folder_that_never_had_adjustments() {
    let url = super::two_computers::harvest();
    let (from, to) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut app = app(from.path(), &url, 2021);
    push_adjustment(&mut app, from.path(), Person::Own, 2021);
    calculate(&mut app, Person::Own).await;
    app.settings.pensum_history_since = Some(d(2025, 1, 1));
    assert!(app.save_team_or_warn() && app.save_settings_or_warn());
    app.settings.data_dir = to.path().to_path_buf();
    // Nothing was read from there.
    app.settings_seen = easy_harvest_store::settings::seen(&app.settings);
    app.team_settings = Tracked::from((*app.team_settings).clone());
    app.reload_history_for_kept_settings();
    let jobs = app.start_carryover_jobs();
    finish(&mut app, jobs).await;
    assert!(!to.path().join(ADJUSTMENTS).exists());
    assert!(app.save_team_or_warn() && app.save_settings_or_warn());
    assert_old_fields_follow(to.path(), &url).await;
}
