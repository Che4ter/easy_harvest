//! The overtime page.

use super::not_loaded::opened;
use crate::app::drawn::shown;
use crate::app::harvest_stub::overtime_arrives;
use crate::app::{Page, YearBalance};
use easy_harvest_core::stats::{MonthSummary, PeriodStats, YearOverview};

/// The sum of no entries is -0.0.
#[tokio::test]
async fn a_year_without_entries_shows_nothing_with_a_minus() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = opened(dir.path(), &Page::Stats);
    let nothing: f64 = std::iter::empty::<f64>().sum();
    assert!(nothing.is_sign_negative());
    let balance = YearBalance {
        period: PeriodStats {
            total_hours: nothing,
            expected_hours: nothing,
            balance_hours: nothing,
            working_days_expected: 0,
            days_with_entries: 0,
        },
        carryover_hours: nothing,
        manual_adjustments_hours: nothing,
        total_balance: nothing,
    };
    let january = MonthSummary {
        month: 1,
        total_hours: nothing,
        expected_hours: 8.2,
        balance_hours: -8.2,
    };
    let months = vec![january];
    overtime_arrives(&mut app, YearOverview { balance, months });
    let texts = shown(&app).await;
    assert!(!texts.iter().any(|text| text == "-0.00h"), "{texts:?}");
    let zeros = texts.iter().filter(|text| *text == "0.00h").count();
    assert_eq!(zeros, 6, "{texts:?}");
}
