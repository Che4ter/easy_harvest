//! Every figure of the settings page and of a member's card.

use super::{differs, extra_days, open, send, template};
use crate::app::harvest_stub::{NOBODY, connected};
use crate::app::tests::team_member;
use crate::app::{EasyHarvest, Message, Page, PensumMsg, Person, SettingsMsg};
use easy_harvest_core::holidays::YearCarryover;
use easy_harvest_core::time::Date;

/// The public holidays on the settings page, with the hours each gives.
const HOLIDAYS_2025: &[&str] = &[
    " 1 Jan",
    "1 day  (8.20h)",
    "18 Apr",
    "1 day  (8.20h)",
    "21 Apr",
    "1 day  (8.20h)",
    " 1 May",
    "½ day  (4.10h)",
    "29 May",
    "1 day  (8.20h)",
    " 9 Jun",
    "1 day  (8.20h)",
    "19 Jun",
    "1 day  (8.20h)",
    " 1 Aug",
    "1 day  (8.20h)",
    "15 Aug",
    "1 day  (8.20h)",
    " 1 Nov",
    "1 day  (8.20h)",
    "24 Dec",
    "½ day  (4.10h)",
    "25 Dec",
    "1 day  (8.20h)",
    "26 Dec",
    "1 day  (8.20h)",
    "31 Dec",
    "½ day  (4.10h)",
];

/// The settings of a team lead with Wheatley, who has a figure everywhere.
fn settings_with_figures(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.total_weekly_hours = 41.0;
    app.settings.team_lead_mode = true;
    app.settings.total_holiday_days_per_year = 25;
    let mut member = team_member(9, "Wheatley");
    let carryover = YearCarryover {
        holiday_hours: 12.4,
        overtime_hours: 12.46,
        is_user_defined: true,
        ..Default::default()
    };
    member.carryover.insert(2025, carryover.clone());
    let day = Date::new(2025, 1, 2).unwrap();
    member
        .overtime_adjustments
        .add(day, -3.25, "Cake break".into());
    app.team_settings.members.push(member);
    app.settings.carryover.insert(2025, carryover);
    app.templates.entries = vec![template()];
    app.reload_history();
    open(&mut app, Page::Settings);
    app
}

pub(super) async fn settings_page(dir: &std::path::Path) -> Vec<String> {
    let mut app = settings_with_figures(dir);
    send(&mut app, extra_days(Person::Own, "2"));
    send(&mut app, extra_days(Person::Member(9), "-1.5"));
    let typed = [
        PensumMsg::AddOpen(Person::Own),
        PensumMsg::DateChanged("01.02.2025".into()),
        PensumMsg::PercentageChanged("75".into()),
    ];
    send(&mut app, typed.map(Message::Pensum));
    let edit = Message::Settings(SettingsMsg::CarryoverEdit(2025));
    send(&mut app, [edit]);
    differs(
        &app,
        "settings",
        &[
            &[
                "1 active projects loaded.",
                "h (100%)",
                "days (100%)",
                "The day you started, or 1 January of the year from which the app \
shall count. 1 January keeps what is carried into that year. You can change or \
delete it under Carryover below.",
                "8:12/day · 41:00/week · 28.51 vacation days",
                "100 %",
                "8.20 h/day",
                "From 1 February 2025 you work 6.15 h per day instead of 8.20 h. All \
other days stay as they are.",
                "2024 → 2025",
                "1.51d (12.40h)",
                "+12.46h",
                "2025",
            ],
            HOLIDAYS_2025,
            &[
                "Alpha › T1",
                "1:30h",
                "Wheatley  ·  #9",
                "100 %",
                "8.20 h/day",
                "2024 → 2025",
                "1.51d (12.40h) vac",
                "+12.46h OT",
                "Manual overtime adjustments (2025)",
                "02.01.2025",
                "-3.25h",
                "2025",
                "-1.50 days",
                "Connected · Account 1",
                "1. Open the Harvest page and log in.",
                "2. Create a personal access token there.",
                "3. Copy it now. Harvest shows it only once.",
                "4. Paste it here.",
                "field: 41",
                "field: 25",
                "field: 01.02.2025",
                "field: 75",
                "field: 2025",
                "field: 1.5122",
                "field: 12.46",
                "field: 100",
            ],
        ]
        .concat(),
    )
    .await
}

/// While the history cannot be used only the hours of a carryover are known.
pub(super) async fn settings_without_history(dir: &std::path::Path) -> Vec<String> {
    std::fs::write(dir.join("pensum_history.json"), "cake").unwrap();
    let app = settings_with_figures(dir);
    differs(
        &app,
        "settings without history",
        &[
            &[
                "1 active projects loaded.",
                "h (100%)",
                "days (100%)",
                "The day you started, or 1 January of the year from which the app \
shall count. 1 January keeps what is carried into that year. You can change or \
delete it under Carryover below.",
                "8:12/day · 41:00/week",
                "2024 → 2025",
                "12.40h",
                "+12.46h",
                "2025",
            ],
            HOLIDAYS_2025,
            &[
                "Alpha › T1",
                "1:30h",
                "Wheatley  ·  #9",
                "2024 → 2025",
                "12.40h vac",
                "+12.46h OT",
                "Manual overtime adjustments (2025)",
                "02.01.2025",
                "-3.25h",
                "Connected · Account 1",
                "1. Open the Harvest page and log in.",
                "2. Create a personal access token there.",
                "3. Copy it now. Harvest shows it only once.",
                "4. Paste it here.",
                "field: 41",
                "field: 25",
                "field: e.g. 3",
                "field: e.g. 12.5 or -4.5",
                "field: 100",
            ],
        ]
        .concat(),
    )
    .await
}
