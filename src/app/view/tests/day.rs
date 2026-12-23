//! The line above the entries of a day: how much is booked, as a text and as a bar.

use iced::{Color, Rectangle, window};

use crate::app::EasyHarvest;
use crate::app::drawn::drawn_in;
use crate::app::harvest_stub::entry;
use crate::ui::{DANGER, SUCCESS, WARNING};
use easy_harvest_core::time::{Date, Time};

const WORK: i64 = 17;
const VACATION: i64 = 99;

/// A day with entries of (task, hours), on which `worked` whole hours and minutes are recorded.
fn day(
    dir: &std::path::Path,
    date: &str,
    worked: Option<(u32, u32)>,
    entries: &[(i64, f64)],
) -> EasyHarvest {
    let mut app = EasyHarvest::test_instance(dir);
    app.settings.holiday_task_ids = vec![VACATION];
    app.current_date = Date::parse_iso(date).unwrap();
    app.recompute_expected_hours();
    let entries = (1..).zip(entries);
    let entries = entries.map(|(id, &(task, hours))| entry(id, date, hours, task, false));
    app.entries = entries.collect();
    if let Some((hours, minutes)) = worked {
        let mut day = app.work_day_store.get_or_default(app.current_date);
        day.start_time = Time::new(0, 0, 0);
        day.end_time = Time::new(hours, minutes, 0);
        app.work_day_store.set(day);
    }
    app
}

/// The text beside the work time, whether it has `color`, and the share of the bar that has it.
async fn booked(app: &EasyHarvest, color: Color) -> (String, bool, f64) {
    let (texts, picture) = drawn_in(app.view(window::Id::unique()), 520.0).await;
    let is_work_time = |text: &str| text == "Not started" || text.ends_with(" worked");
    let at = texts.iter().position(|(text, _)| is_work_time(text));
    let [(_, work_time), (text, bounds)] = &texts[at.unwrap()..][..2] else {
        panic!("{texts:?}");
    };
    let [r, g, b, _] = color.into_rgba8();
    let colored = |row: &Vec<[u8; 3]>| row.iter().filter(|pixel| **pixel == [r, g, b]).count();
    let first_row = |bounds: &Rectangle| usize::try_from(bounds.snap().unwrap().y).unwrap();
    let text_rows = &picture[first_row(bounds)..][..12];
    let is_colored = text_rows.iter().any(|row| colored(row) > 0);
    // The work time is 17 px high, 6 px below it is the bar, 12 px from both edges.
    let bar = colored(&picture[first_row(work_time) + 17 + 9]);
    let share = f64::from(u32::try_from(bar).unwrap()) / f64::from(520 - 2 * 12);
    (text.clone(), is_colored, (share * 20.0).round() / 20.0)
}

/// Nothing recorded, nothing to compare with: what is booked is no warning.
#[tokio::test]
async fn a_day_without_work_time_shows_what_is_booked() {
    for (case, date, entries, text, share) in [
        (
            "booked",
            "2025-01-14",
            &[(WORK, 8.2)][..],
            "8:12 booked",
            1.0,
        ),
        ("in part", "2025-01-15", &[(WORK, 4.1)], "4:06 booked", 0.5),
        (
            "vacation",
            "2025-01-14",
            &[(VACATION, 8.2)],
            "8:12 booked",
            1.0,
        ),
        (
            "future vacation",
            "2025-06-16",
            &[(VACATION, 8.2)],
            "8:12 booked",
            1.0,
        ),
        ("Saturday", "2025-01-11", &[(WORK, 2.0)], "2:00 booked", 1.0),
        (
            "half holiday",
            "2025-12-24",
            &[(VACATION, 4.1)],
            "4:06 booked",
            1.0,
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let app = day(dir.path(), date, None, entries);
        let shown = booked(&app, SUCCESS).await;
        assert_eq!(shown, (text.to_owned(), true, share), "{case}");
    }
}

/// Half a day of vacation and half a day of work: only the work is compared with the work time.
#[tokio::test]
async fn vacation_is_not_compared_with_the_work_time() {
    for (worked, text, color, share, to_fill) in [
        ((4, 6), "All hours booked", SUCCESS, 1.0, 0.0),
        ((5, 6), "1:00 to book", DANGER, 0.9, 1.0),
        ((3, 6), "1:00 overbooked", WARNING, 1.0, 0.0),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let entries = [(VACATION, 4.1), (WORK, 4.1)];
        let app = day(dir.path(), "2025-01-14", Some(worked), &entries);
        let shown = booked(&app, color).await;
        assert_eq!(shown, (text.to_owned(), true, share), "{worked:?}");
        let fill = app.hours_to_fill();
        assert!((fill - to_fill).abs() < 1e-9, "{worked:?}: {fill}");
    }
}
