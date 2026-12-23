//! The overtime page.

use crate::app::drawn::shown;
use crate::app::{EasyHarvest, Page, YearBalance};
use easy_harvest_core::stats::{MonthSummary, PeriodStats};

/// The sum of no entries is -0.0.
#[tokio::test]
async fn a_year_without_entries_shows_nothing_with_a_minus() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = EasyHarvest::test_instance(dir.path());
    app.page = Page::Stats;
    let nothing: f64 = std::iter::empty::<f64>().sum();
    assert!(nothing.is_sign_negative());
    app.year_balance = Some(YearBalance {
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
    });
    app.month_summaries = Some(vec![MonthSummary {
        month: 1,
        total_hours: nothing,
        expected_hours: 8.2,
        balance_hours: -8.2,
    }]);
    let texts = shown(&app).await;
    assert!(!texts.iter().any(|text| text == "-0.00h"), "{texts:?}");
    let zeros = texts.iter().filter(|text| *text == "0.00h").count();
    assert_eq!(zeros, 6, "{texts:?}");
}
