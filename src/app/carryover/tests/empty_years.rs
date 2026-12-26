//! Years before the first booking.

use super::*;

const TEXT: &str = "Almost nothing is booked in Harvest in 2021 to 2022, so the app counts missing hours for these years.";

/// Everyone since 2021 who books from 2023 on.
#[tokio::test]
async fn they_are_found_from_the_bookings_without_a_request_or_a_write() {
    let dir = tempfile::tempdir().unwrap();
    let full_time = Pensum::constant(pct(100.0));
    let (url, log) = stub(move |request, _| {
        by_year(request, |year| match year {
            2021 | 2022 => Vec::new(),
            year => worked(&full_time, year, 1.0, 25),
        })
    });
    let mut app = app(dir.path(), &url, 2021);
    for who in BOTH {
        assert_eq!(app.empty_years_text(who), None);
        // Extra days are vacation and no hours.
        change(&mut app, who, |person| {
            person.extra_vacation.add(2021, 5.0, "cake".into());
        });
    }
    load_years(&mut app).await;
    let requests = log.all().len();
    let history = std::fs::read(dir.path().join("pensum_history.json")).unwrap();
    for who in BOTH {
        assert_eq!(app.empty_years_text(who).as_deref(), Some(TEXT), "{who:?}");
    }
    assert_eq!(log.all().len(), requests);
    let after = std::fs::read(dir.path().join("pensum_history.json")).unwrap();
    assert_eq!(after, history);
}
