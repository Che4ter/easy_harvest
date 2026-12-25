//! What stands beside each other in a row is equally high, on every page with its forms open.

use iced::{Size, window};

use super::member_card::with_wheatley;
use super::not_loaded::{self, opened};
use super::projects::{manual_budget, projects_page};
use crate::app::drawn::draw;
use crate::app::harvest_stub::{NOBODY, answer_to, assignment, connected};
use crate::app::setup::SetupReason;
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, BookingsMsg, EasyHarvest, EntryMsg, ExtraVacationMsg, Message, Page, PensumMsg,
    Period, Person, ProjectTrackingMsg, SettingsMsg, SetupMsg, SetupStep, StatsMsg, TeamMsg,
    VacationMsg, WorkDayMsg,
};
use easy_harvest_core::state::templates::EntryTemplate;
use easy_harvest_harvest::accounts::HarvestAccount;

/// Boxes around one text that are no control: the chips of a budget typed by hand and of the pensum
/// that counts today, and the handle that a card is dragged by.
const NOT_CONTROLS: [&str; 3] = [
    "Manual",
    "now",
    "\u{2022}\u{2022}\n\u{2022}\u{2022}\n\u{2022}\u{2022}",
];
/// The tabs and the button of a banner, above the pages.
const ABOVE_THE_PAGE: [&str; 2] = ["Day, Vacation", "Answer, \u{d7}"];

/// The rows of the page, each as the names of its controls from the left. A row whose controls are
/// not equally high starts with "!" and ends with their heights.
async fn rows(app: &EasyHarvest) -> Vec<String> {
    let drawn = draw(app.view(window::Id::unique()), Size::new(520.0, 8000.0)).await;
    let mut rows = Vec::new();
    for mut row in drawn.control_rows() {
        row.retain(|(name, _)| !NOT_CONTROLS.contains(name));
        if row.len() < 2 {
            continue;
        }
        let names: Vec<_> = row.iter().map(|(name, _)| *name).collect();
        let names = names.join(", ");
        let heights = || row.iter().map(|(_, at)| at.height);
        let is_level = heights().fold(0.0, f32::max) - heights().fold(f32::MAX, f32::min) < 0.5;
        if !is_level {
            let heights: Vec<_> = heights().map(|height| format!("{height:.1}")).collect();
            rows.push(format!("!{names} ({})", heights.join(", ")));
        } else if !ABOVE_THE_PAGE.iter().any(|above| names.starts_with(above)) {
            rows.push(names);
        }
    }
    rows
}

fn after(mut app: EasyHarvest, messages: impl IntoIterator<Item = Message>) -> EasyHarvest {
    for message in messages {
        drop(app.update(message));
    }
    app
}

fn settings(dir: &std::path::Path) -> EasyHarvest {
    let mut app = super::settings_page(dir);
    app.settings.team_lead_mode = true;
    app.harvest_user_is_admin = true;
    app.settings.holiday_task_ids = vec![1, 2];
    let task = |id, name: &str| (id, name.into(), "Aperture Science".into());
    app.settings_form.cached_task_list = vec![task(1, "Vacation"), task(2, "Cake")];
    let open = [
        Message::Pensum(PensumMsg::AddOpen(Person::Own)),
        Message::Settings(SettingsMsg::TemplateAddOpen),
    ];
    app = after(app, open);
    let users = Message::Team(TeamMsg::DirectoryLoaded(Ok(Vec::new())));
    let answer = answer_to(&app, AccountRequest::Directory, users);
    after(app, [answer])
}

/// The card of a member with these forms open.
fn member(dir: &std::path::Path, open: impl IntoIterator<Item = Message>) -> EasyHarvest {
    let mut app = with_wheatley(dir);
    app.reload_history();
    after(app, open)
}

/// Both forms open, the one for vacation with two tasks to choose from.
pub(super) fn vacation(dir: &std::path::Path) -> EasyHarvest {
    let mut app = opened(dir, &Page::Vacation);
    app.settings.holiday_task_ids = vec![1, 2];
    app.assignments = vec![assignment(10, "Alpha", 1), assignment(20, "Off", 2)];
    let loaded = not_loaded::vacation(&app, Ok(Vec::new()));
    let open = [
        loaded,
        Message::Vacation(VacationMsg::ShowForm),
        Message::ExtraVacation(ExtraVacationMsg::Open(Person::Own)),
    ];
    app = after(app, open);
    app
}

fn overtime(dir: &std::path::Path) -> EasyHarvest {
    let app = opened(dir, &Page::Stats);
    let loaded = not_loaded::overtime(&app);
    after(app, [loaded, Message::Stats(StatsMsg::ShowAdjForm)])
}

/// With a manual budget, and as a lead who can count the team in.
fn projects(dir: &std::path::Path) -> EasyHarvest {
    let mut app = projects_page(dir, Vec::new());
    app.settings.team_lead_mode = true;
    app.team_settings.members = vec![team_member(9, "Wheatley")];
    manual_budget(&mut app);
    app
}

/// The times of the day with a break, and the form of an entry.
fn day(dir: &std::path::Path) -> EasyHarvest {
    let work = [
        WorkDayMsg::Start,
        WorkDayMsg::StartBreak,
        WorkDayMsg::EndBreak,
        WorkDayMsg::End,
        WorkDayMsg::EditStart,
    ];
    let form = Message::Entry(Box::new(EntryMsg::ShowForm));
    let open = work.map(Message::WorkDay).into_iter().chain([form]);
    let mut app = opened(dir, &Page::Day);
    // More than the 8 chips there are, so "More" is there too; iced reports nothing of that list.
    let template = EntryTemplate {
        label: "Turret QA".into(),
        project_id: 10,
        task_id: 1,
        hours: "1:30".into(),
        notes: String::new(),
    };
    app.templates.entries = vec![template; 10];
    after(app, open)
}

/// The settings with the question which of two accounts to use.
fn account_choice(dir: &std::path::Path) -> EasyHarvest {
    let mut app = super::settings_page(dir);
    let account = |id, name: &str| HarvestAccount {
        id,
        name: name.into(),
    };
    app.connect.choices = vec![account(1, "Aperture Science"), account(2, "Black Mesa")];
    app
}

fn setup(dir: &std::path::Path, step: SetupStep) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.page = Page::Settings;
    app.setup.reason = SetupReason::First;
    app.setup.step = Some(step);
    if step == SetupStep::Work {
        drop(app.update(Message::Setup(SetupMsg::Change)));
    }
    app
}

type Open = fn(&std::path::Path) -> EasyHarvest;

/// Each page with its rows. Those that are not level are how the app looks today; a change of the
/// look takes the "!" away.
const PAGES: [(&str, Open, &[&str]); 16] = [
    (
        "account choice",
        account_choice,
        &[
            "field, Save",
            "field, field, field, Save",
            "\u{2039}, \u{203a}",
            "!field, Browse\u{2026} (32.9, 31.6)",
        ],
    ),
    (
        "settings",
        settings,
        &[
            "field, Save",
            "field, field",
            "!Cancel, Save (31.6, 32.9)",
            "field, field, field, Save",
            "\u{2039}, \u{203a}",
            "!Save Template, Cancel (32.9, 31.6)",
            "!field, \u{21ba} Refresh directory (32.9, 31.6)",
            "field, field",
            "!field, + Add (32.9, 31.6)",
            "!field, Browse\u{2026} (32.9, 31.6)",
        ],
    ),
    (
        "member: adjustment and pensum",
        |dir| {
            let open = [
                Message::Team(TeamMsg::AdjShowForm(9)),
                Message::Pensum(PensumMsg::AddOpen(Person::Member(9))),
            ];
            member(dir, open)
        },
        &[
            "field, Save",
            "field, field, field, Save",
            "\u{2039}, \u{203a}",
            "field, field",
            "!field, + Add (32.9, 31.6)",
            "field, field",
            "!Cancel, Save (31.6, 32.9)",
            "!field, Save (28.9, 31.6)",
            "field, field, field",
            "Cancel, Save",
            "!field, Browse\u{2026} (32.9, 31.6)",
        ],
    ),
    (
        "member: extra vacation",
        |dir| {
            let open = ExtraVacationMsg::Open(Person::Member(9));
            member(dir, [Message::ExtraVacation(open)])
        },
        &[
            "field, Save",
            "field, field, field, Save",
            "\u{2039}, \u{203a}",
            "field, field",
            "!field, + Add (32.9, 31.6)",
            "!field, Save (28.9, 31.6)",
            "field, field, field",
            "Cancel, Save",
            "!field, Browse\u{2026} (32.9, 31.6)",
        ],
    ),
    (
        "vacation",
        vacation,
        &[
            "\u{2039}, \u{203a}, \u{21bb}  Refresh",
            "field, field",
            "Full day, Half day",
            "T1, T2",
            "Add vacation, Cancel",
            "Add days, Cancel",
        ],
    ),
    (
        "billable",
        |dir| opened(dir, &Page::Billable),
        &[
            "\u{2039}, \u{203a}, \u{21bb}  Refresh",
            "All, Jan, Feb, Mar, Apr, May, Jun, Jul, Aug, Sep, Oct, Nov, Dec",
        ],
    ),
    (
        "overtime",
        overtime,
        &[
            "!\u{2039}, \u{203a}, \u{21bb}  Refresh (26.2, 26.2, 24.9)",
            "!Add Adjustment, Cancel (32.9, 31.6)",
        ],
    ),
    (
        "projects",
        projects,
        &[
            "!\u{2039}, \u{203a}, \u{21bb}  Refresh (26.2, 26.2, 24.9)",
            "!field, + Add manual budget (32.9, 31.6)",
            "Edit, Hide, Delete",
        ],
    ),
    (
        "budget form",
        |dir| {
            let open = Message::ProjectTracking(ProjectTrackingMsg::ShowForm);
            after(projects(dir), [open])
        },
        &[
            "!\u{2039}, \u{203a}, \u{21bb}  Refresh (26.2, 26.2, 24.9)",
            "Me, Me + team",
            "!Save Budget, Cancel (32.9, 31.6)",
            "Edit, Hide, Delete",
        ],
    ),
    (
        "day",
        day,
        &[
            "\u{2039}, \u{203a}",
            "Cancel, Save",
            "!field, field, \u{00d7} (21.6, 21.6, 20.9)",
            "Turret QA, Turret QA, Turret QA, Turret QA, Turret QA, Turret QA",
            "Turret QA, Turret QA",
            "Cancel, \u{25b6}  Start Timer, Add Entry",
        ],
    ),
    (
        "bookings",
        |dir| {
            let period = Message::Bookings(BookingsMsg::PeriodChosen(Period::FromTo));
            after(opened(dir, &Page::Bookings), [period])
        },
        &[
            "!field, \u{21bb}  Refresh (32.9, 24.9)",
            "This month, Last month, This year, From \u{2013} to",
            "field, field",
        ],
    ),
    (
        "setup folder",
        |dir| setup(dir, SetupStep::Folder),
        &["!field, Browse\u{2026} (32.9, 31.6)"],
    ),
    (
        "setup connect",
        |dir| setup(dir, SetupStep::Connect),
        &["Back, Connect"],
    ),
    (
        "setup work",
        |dir| setup(dir, SetupStep::Work),
        &["Back, Yes, 100 % and 41 h a week"],
    ),
    (
        "setup start",
        |dir| setup(dir, SetupStep::Start),
        &["Before 0, In 0 or later", "Back, Continue"],
    ),
    (
        "setup check",
        |dir| setup(dir, SetupStep::Check),
        &["Back, Start"],
    ),
];

#[tokio::test]
async fn the_controls_of_a_row_are_equally_high() {
    for (name, open, expected) in PAGES {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(rows(&open(dir.path())).await, expected, "{name}");
    }
}
