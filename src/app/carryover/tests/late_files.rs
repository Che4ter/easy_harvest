//! The files of a folder that is still syncing arrive one after the other, and the app starts or
//! looks in between. Once they are all there every figure is what it was.

use super::adjusted::push_adjustment;
use super::*;
use crate::app::{BootstrapConfig, MidnightState, load_startup_stores};
use easy_harvest_store::Tracked;

const SETTINGS: &str = "settings.json";
const TEAM: &str = "team_settings.json";
const ADJUSTMENTS: &str = "overtime_adjustments.json";
const FACTS: &str = "employment.json";

/// The app as a real start on `date` leaves it, with the past years loaded.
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
    app.start_with_loaded_facts();
    load_years(&mut app).await;
    app
}

/// 100 % until 2022 and 80 % since, with one hour too much each year.
pub(super) fn harvest() -> String {
    let mut pensum = Pensum::constant(pct(100.0));
    let percentage = pct(80.0);
    let change = PensumChange { percentage };
    pensum.changes.insert(d(2023, 1, 1), change);
    let years = (2021..=2025).map(|year| (year, worked(&pensum, year, 1.0, 20)));
    let years: BTreeMap<_, _> = years.collect();
    stub(move |request, _| {
        by_year(request, |year| {
            years.get(&year).cloned().unwrap_or_default()
        })
    })
    .0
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
    app.settings.old_first_work_day = d(2021, 1, 1).into();
    app.settings.old_carryover = carryover.clone();
    app.settings.old_work_percentage = 0.8;
    let sam = &mut app.team_settings.members[0];
    sam.old_carryover = carryover;
    sam.old_work_percentage = 0.8;
    for who in BOTH {
        push_adjustment(&mut app, dir.path(), who, 2021);
    }
    easy_harvest_store::settings::save(&app.settings).unwrap();
    assert!(!dir.path().join(FACTS).exists());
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
    BOTH.map(|who| carried(app, who).map(|(days, hours)| (hundredths(days), hundredths(hours))))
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
            }
        }
    }
}

const KEPT: Figures = [[(300, 2200), (300, 2300), (300, 2400), (300, 2500)]; 2];

#[tokio::test]
async fn figures_of_v1_13_0_stay_in_whatever_order_its_files_arrive() {
    let url = harvest();
    let folder = async || (old_folder(&url), KEPT);
    in_every_order(folder, &[SETTINGS, TEAM, ADJUSTMENTS], 4, &url).await;
}

/// The vacation tasks that count for Sam come with another file than Sam.
#[tokio::test]
async fn figures_of_v1_13_0_stay_for_a_member_without_own_tasks() {
    let url = harvest();
    let folder = async || (old_folder_without_tasks_of_sam(&url), KEPT);
    in_every_order(folder, &[SETTINGS, TEAM, ADJUSTMENTS], 4, &url).await;
}

/// Everything in `dir` calculated by this version.
async fn calculated(dir: tempfile::TempDir, url: &str) -> (tempfile::TempDir, Figures) {
    let mut app = started(dir.path(), url, d(2025, 1, 14)).await;
    for who in BOTH {
        app.on_carryover_reset(who);
    }
    let calculated = figures(&app);
    assert!(calculated[0][0].1 > 20_000, "{calculated:?}");
    (dir, calculated)
}

#[tokio::test]
async fn figures_of_this_version_come_back_in_whatever_order_its_files_arrive() {
    let url = harvest();
    let folder = async || calculated(old_folder(&url), &url).await;
    let files = [SETTINGS, TEAM, ADJUSTMENTS, FACTS];
    Box::pin(in_every_order(folder, &files, 1, &url)).await;
}

/// The usual start on a second computer.
#[tokio::test]
async fn figures_of_this_version_come_back_when_the_settings_come_first() {
    let url = harvest();
    let folder = async || calculated(old_folder(&url), &url).await;
    let files = [TEAM, ADJUSTMENTS, FACTS];
    Box::pin(in_every_order(folder, &files, 4, &url)).await;
}

#[tokio::test]
async fn figures_of_this_version_come_back_for_a_member_without_own_tasks() {
    let url = harvest();
    let folder = async || calculated(old_folder_without_tasks_of_sam(&url), &url).await;
    let files = [SETTINGS, TEAM, ADJUSTMENTS, FACTS];
    Box::pin(in_every_order(folder, &files, 1, &url)).await;
}
