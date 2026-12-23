//! Years before the first booking, as a job and as an older version leave them.

use super::*;

const TEXT: &str = "Almost nothing is booked in Harvest in 2021 to 2022, so the app counts missing hours for these years.";

/// Everyone since 2021 who books from 2023 on.
fn booked_since_2023() -> (String, Log) {
    let full_time = Pensum::constant(pct(100.0));
    let years = (2023..=2025).map(|year| (year, entry_list(&worked(&full_time, year, 1.0, 25))));
    let answers: BTreeMap<_, _> = years.collect();
    let nothing = entry_list(&[]);
    stub(move |request, _| {
        let year = asked(request).1;
        answers.get(&year).unwrap_or(&nothing).clone()
    })
}

#[tokio::test]
async fn a_job_leaves_years_that_are_found_without_a_request_or_a_write() {
    let dir = tempfile::tempdir().unwrap();
    let (url, log) = booked_since_2023();
    let mut app = app(dir.path(), &url, 2021);
    for who in BOTH {
        assert_eq!(app.empty_years_text(who), None);
        // Extra days are vacation and no hours.
        change(&mut app, who, |person| {
            person.extra_vacation.add(2021, 5.0, "cake".into());
        });
        calculate(&mut app, who).await;
    }
    let requests = years_asked(&log, 0);
    let history = std::fs::read(dir.path().join("pensum_history.json")).unwrap();
    for who in BOTH {
        assert_eq!(app.empty_years_text(who).as_deref(), Some(TEXT), "{who:?}");
    }
    assert_eq!(years_asked(&log, 0), requests);
    let after = std::fs::read(dir.path().join("pensum_history.json")).unwrap();
    assert_eq!(after, history);
}

/// Nobody ever entered an adjustment, so there is no file with them, and for a week this version
/// does not know whether one is still on its way.
#[test]
fn figures_of_an_older_version_are_enough() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = app(dir.path(), NOBODY, 2021);
    let hours = app.work_hours(Person::Own);
    let expected = |year| {
        let (first, last) = Date::year_bounds(year).unwrap();
        hours.expected(first, last, &swiss_public_holidays(year))
    };
    let after_two = -expected(2021) - expected(2022);
    let old = [0.0, -expected(2021), after_two, after_two, after_two];
    let old = (2021..).zip(old).map(|(into, overtime_hours)| {
        let entry = YearCarryover {
            overtime_hours,
            ..Default::default()
        };
        (into, entry)
    });
    let old: BTreeMap<_, _> = old.collect();
    app.settings.carryover = old.clone();
    app.team_settings.members[0].carryover = old;
    app.change_history(|_| {}).unwrap();
    for who in BOTH {
        assert!(stored(&app, who).carryover[&2022].adopted);
        assert_eq!(app.empty_years_text(who).as_deref(), Some(TEXT), "{who:?}");
    }
}
