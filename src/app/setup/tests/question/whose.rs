//! Whose figures the fields hold after somebody has connected: the app knows it, or it says where
//! they are from.

use super::*;
use easy_harvest_core::carryover::Origin;
use easy_harvest_core::pensum::PensumChange;

const FIGURES: [&str; 2] = ["17.6", "10"];

/// A colleague of Chell in the same account.
fn doug() -> Reply {
    let user =
        r#"{"id":8,"first_name":"Doug","last_name":"Rattmann","email":"doug@aperture.example"}"#;
    (200, user.into())
}

fn is_now(computer: &Computer, user: Reply) {
    *computer.user.lock().unwrap() = user;
}

/// The fields of the page with the start day, and which of its two sentences is there.
#[derive(Debug, PartialEq)]
struct Shown {
    fields: [String; 2],
    says_used: bool,
    says_folder: bool,
}

const fn says(says_used: bool, says_folder: bool) -> [bool; 2] {
    [says_used, says_folder]
}

async fn assert_fields(app: &EasyHarvest, fields: [&str; 2], [used, folder]: [bool; 2]) {
    let texts = page(app).await;
    let shown = Shown {
        fields: typed(app).map(str::to_owned),
        says_used: has(&texts, USED),
        says_folder: has(&texts, FOLDER),
    };
    let expected = Shown {
        fields: fields.map(str::to_owned),
        says_used: used,
        says_folder: folder,
    };
    assert_eq!(shown, expected, "{texts:?}");
}

/// Enters a token in the settings, where the setup shows its pages.
async fn enter_token(app: &mut EasyHarvest) {
    run(app, Message::Nav(NavMsg::PageChanged(Page::Settings))).await;
    connect_with(app).await;
    assert_eq!(app.connect.error, None);
}

/// From the page with the pensum to the one with the start day.
async fn go_to_fields(app: &mut EasyHarvest) {
    assert_eq!(app.setup.step, Some(SetupStep::Work));
    for msg in [SetupMsg::FitsMe, SetupMsg::Since(Since::Before)] {
        send(app, msg).await;
    }
}

/// The same from the bar.
async fn open_bar(app: &mut EasyHarvest) {
    assert_eq!(app.setup.step, None);
    for msg in [SetupMsg::AnswerStart, SetupMsg::Since(Since::Before)] {
        send(app, msg).await;
    }
}

/// Everybody in a company has the same account, so the user counts too.
#[tokio::test]
async fn a_colleague_finds_empty_fields_and_whoever_comes_back_the_figures() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    for _ in 0..2 {
        is_now(&computer, doug());
        enter_token(&mut app).await;
        go_to_fields(&mut app).await;
        assert_fields(&app, ["", ""], says(false, false)).await;
        say_before(&mut app, "4", "2").await;
        let texts = page(&app).await;
        assert!(
            !texts.iter().any(|text| text.contains("ntil now")),
            "{texts:?}"
        );

        is_now(&computer, chell());
        enter_token(&mut app).await;
        go_to_fields(&mut app).await;
        assert_fields(&app, FIGURES, says(true, false)).await;
    }
}

#[tokio::test]
async fn whoever_comes_back_to_the_first_account_finds_the_figures() {
    let mut computer = Computer::with(
        vec![accounts(&[MESA]), accounts(&[SCIENCE])],
        vec![tasks(&[(1, "Testing"), (7, "Vacation")])],
    )
    .connected();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    for (account, fields, used) in [("10255", ["", ""], false), ("10254", FIGURES, true)] {
        enter_token(&mut app).await;
        assert_eq!(app.account_id_in_use(), account);
        go_to_fields(&mut app).await;
        assert_fields(&app, fields, says(used, false)).await;
    }
}

/// A log out forgets who it was, so the page says where the figures are from.
#[tokio::test]
async fn after_a_log_out_the_page_says_where_the_figures_are_from() {
    for is_restarted in [false, true] {
        for (carryover, fields, says_folder) in
            [(CALCULATED, FIGURES, true), ("", ["0", "0"], false)]
        {
            let mut computer = computer_with_bookings();
            let dir = computer.root.path().join("Portal");
            write_old_folder(&dir, 0.8, carryover);
            let mut app = on(&mut computer, &dir, CHRISTMAS).await;
            run(&mut app, Message::Settings(SettingsMsg::Disconnect)).await;
            if is_restarted {
                app = computer.begin(&dir, true);
            }
            connect(&mut app).await;
            go_to_fields(&mut app).await;
            assert_fields(&app, fields, says(false, says_folder)).await;
            // The token is entered once more: that tells nothing new.
            enter_token(&mut app).await;
            assert_fields(&app, fields, says(false, says_folder)).await;
            send(&mut app, SetupMsg::Next).await;
            let texts = page(&app).await;
            assert!(
                texts.iter().any(|text| text.contains("until now")),
                "{texts:?}"
            );
        }
    }
}

/// What is known of the person before stays known when a colleague logs out.
#[tokio::test]
async fn a_log_out_of_a_colleague_makes_the_figures_not_theirs() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    is_now(&computer, doug());
    enter_token(&mut app).await;
    for (user, fields, used) in [(doug(), ["", ""], false), (chell(), FIGURES, true)] {
        run(&mut app, Message::Settings(SettingsMsg::Disconnect)).await;
        is_now(&computer, user);
        connect(&mut app).await;
        go_to_fields(&mut app).await;
        assert_fields(&app, fields, says(used, false)).await;
    }
}

/// Without a token only the projects in the cache tell who used the app.
#[tokio::test]
async fn without_a_token_the_cache_tells_whose_figures_they_are() {
    for (cached, fields, texts) in [
        (Some(chell()), FIGURES, says(true, false)),
        (Some(doug()), ["", ""], says(false, false)),
        (None, FIGURES, says(false, true)),
    ] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        if let Some(user) = cached {
            is_now(&computer, user);
            drop(on(&mut computer, &dir, CHRISTMAS).await);
            is_now(&computer, chell());
        }
        computer.store = MemoryStore::default();
        let mut app = computer.begin(&dir, true);
        connect(&mut app).await;
        if app.setup.step.is_none() {
            open_bar(&mut app).await;
        } else {
            go_to_fields(&mut app).await;
        }
        assert_fields(&app, fields, texts).await;
    }
}

/// Another account than the one of the folder: the last page of the setup says it, so the bar
/// knows it too.
#[tokio::test]
async fn on_a_second_computer_another_account_finds_empty_fields() {
    for (account, fields, used) in [(MESA, ["", ""], false), (SCIENCE, FIGURES, true)] {
        let first = tempfile::tempdir().unwrap();
        write_old_folder(first.path(), 0.8, CALCULATED);
        let computer = Computer::with(vec![accounts(&[account])], vec![nothing()]);
        let mut app = computer
            .start(&computer.root.path().join("default"), false)
            .await;
        choose(&mut app, first.path()).await;
        connect(&mut app).await;
        send(&mut app, SetupMsg::Next).await;
        open_bar(&mut app).await;
        assert_fields(&app, fields, says(used, false)).await;
    }
}

/// The settings of another folder are those of the account they name.
#[tokio::test]
async fn another_folder_has_figures_of_its_own() {
    let mut computer = computer_with_bookings();
    let dir = computer.root.path().join("Portal");
    write_old_folder(&dir, 0.8, CALCULATED);
    let other = computer.root.path().join("Companion");
    write_old_folder(&other, 0.8, &CALCULATED.replace("17.6", "3.5"));
    let mut app = on(&mut computer, &dir, CHRISTMAS).await;
    is_now(&computer, doug());
    enter_token(&mut app).await;
    send(&mut app, SetupMsg::FitsMe).await;
    app.setup.step = None;
    for msg in [
        SettingsMsg::DataDirChanged(other.display().to_string()),
        SettingsMsg::SaveDataDir,
    ] {
        run(&mut app, Message::Settings(msg)).await;
    }
    assert_eq!(app.settings.data_dir, other);
    open_bar(&mut app).await;
    assert_fields(&app, ["3.5", "10"], says(true, false)).await;
}

/// The other way to answer: a colleague leaves the pages and types 1 January in the settings.
#[tokio::test]
async fn the_first_of_january_brings_a_colleague_no_figures_of_somebody_else() {
    for (user, carried, keeps) in [(doug(), [0.0, 0.0], false), (chell(), [17.6, 10.0], true)] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        is_now(&computer, user);
        enter_token(&mut app).await;
        for page in [Page::Day, Page::Settings] {
            run(&mut app, Message::Nav(NavMsg::PageChanged(page))).await;
        }
        let texts = crate::app::drawn::shown(&app).await;
        let is_said = texts.iter().any(|text| text.contains("1 January keeps"));
        assert_eq!(is_said, keeps, "{texts:?}");
        for msg in [
            SettingsMsg::FirstWorkDayChanged("01.01.2026".into()),
            SettingsMsg::SaveProfile,
        ] {
            run(&mut app, Message::Settings(msg)).await;
        }
        assert_eq!(app.first_work_day(Person::Own), Some(d(2026, 1, 1)));
        let found = app.year_inputs(Person::Own, 2026).unwrap().start;
        let found = [found.overtime_hours, found.vacation_days];
        for (found, carried) in found.into_iter().zip(carried) {
            assert!((found - carried).abs() < 1e-9, "{found} {carried}");
        }
        assert_eq!(app.typed_before(2026).is_some(), keeps);
    }
}

/// The pensum is the one the page has shown.
#[tokio::test]
async fn a_colleague_gets_no_facts_of_the_person_before() {
    for (user, is_kept) in [(doug(), false), (chell(), true)] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        let half = Percentage::new(0.5).unwrap();
        let entered = app.change_facts(Person::Own, |own| {
            let change = PensumChange { percentage: half };
            own.pensum.changes.insert(d(2026, 7, 1), change);
            own.extra_vacation.add(2026, 2.0, "Cake".into());
            own.vacation_days_per_year.enter(2026, 27, Some(2023));
        });
        entered.unwrap();
        is_now(&computer, user);
        enter_token(&mut app).await;
        for msg in [
            Message::Nav(NavMsg::PageChanged(Page::Settings)),
            Message::Settings(SettingsMsg::FirstWorkDayChanged("01.07.2025".into())),
            Message::Settings(SettingsMsg::SaveProfile),
        ] {
            run(&mut app, msg).await;
        }
        for app in [&app, &on(&mut computer, &dir, CHRISTMAS).await] {
            let own = app.facts_of(Person::Own).unwrap();
            let days = [2025, 2026].map(|year| own.vacation_days_per_year.of_year(year));
            assert_eq!(days[1], 27, "what the form shows");
            assert_eq!(days[0] != 27, is_kept);
            assert_eq!(own.extra_vacation.years.contains_key(&2026), is_kept);
            assert_eq!(own.pensum.at(d(2026, 12, 1)), half);
            assert_eq!(own.pensum == Pensum::constant(half), !is_kept);
        }
    }
}

/// Not only the figure into the year of the start day belongs to somebody else.
#[tokio::test]
async fn an_earlier_start_day_of_a_colleague_removes_the_figures_after_it_too() {
    for (user, is_kept) in [(doug(), false), (chell(), true)] {
        let mut computer = computer_with_bookings();
        let dir = computer.root.path().join("Portal");
        write_old_folder(&dir, 0.8, CALCULATED);
        let mut app = on(&mut computer, &dir, CHRISTMAS).await;
        is_now(&computer, user);
        enter_token(&mut app).await;
        for msg in [
            Message::Nav(NavMsg::PageChanged(Page::Settings)),
            Message::Settings(SettingsMsg::FirstWorkDayChanged("01.07.2025".into())),
            Message::Settings(SettingsMsg::SaveProfile),
        ] {
            run(&mut app, msg).await;
        }
        assert_eq!(app.first_work_day(Person::Own), Some(d(2025, 7, 1)));
        for app in [&app, &on(&mut computer, &dir, CHRISTMAS).await] {
            let known = app.facts_of(Person::Own).unwrap().clone();
            assert_eq!(known.figures.contains_key(&2026), is_kept);
            let start = app.start_into(Person::Own, 2026).unwrap();
            assert_eq!(start.origin == Origin::Imported, is_kept, "{start:?}");
        }
    }
}
