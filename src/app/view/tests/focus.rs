//! Typing goes on while a part of the page comes or goes. iced keeps the focus and the cursor of a
//! field by its place among its neighbours, at every level: a part in front of a field, or in front
//! of anything around it, must not move it.

use super::not_loaded;
use super::projects::budget;
use crate::app::drawn::{Typing, shown};
use crate::app::empty_years::tests::{TWO_EMPTY, chell, give};
use crate::app::harvest_stub::{
    NOBODY, answer_to, connected, entry, entry_msg, have_booked, overtime_arrives,
};
use crate::app::past_years::{PastYears, PastYearsMsg};
use crate::app::tests::team_member;
use crate::app::{
    AccountRequest, AdjustmentMsg, AssignmentsLoad, BookingsMsg, EasyHarvest, EntryMsg,
    ExtraVacationMsg, Message, NavMsg, Page, Period, Person, RunningSince, SettingsMsg, SetupMsg,
    SetupStep, VacationMsg,
};
use easy_harvest_core::secret::ApiToken;
use easy_harvest_core::state::templates::EntryTemplate;
use easy_harvest_core::time::Date;
use easy_harvest_core::unsubmitted::UnsubmittedWeek;
use easy_harvest_harvest::client::HarvestClient;

/// Lets a part appear or go.
type Change<'a> = &'a dyn Fn(&mut EasyHarvest, bool);

const MISSING: &str = "Earlier years are missing";
const NOT_LOADED: &str = "not loaded";
const ELSEWHERE: &str = "The Harvest account was changed on another computer. Connect here too.";

/// How to see that a part is there.
#[derive(Clone, Copy, Debug)]
enum Sign<'a> {
    Says(&'a str),
    /// The card with this heading has left the top of the settings for its place further down.
    Lower(&'a str),
}

impl Sign<'_> {
    fn is_in(self, texts: &[String]) -> bool {
        let place = |wanted: &str| {
            let found = texts.iter().position(|t| t == wanted);
            found.unwrap_or_else(|| panic!("no {wanted}: {texts:?}"))
        };
        match self {
            Self::Says(part) => texts.iter().any(|t| t.contains(part)),
            Self::Lower(heading) => place(heading) > place("Work Profile"),
        }
    }
}

impl<'a> From<&'a str> for Sign<'a> {
    fn from(part: &'a str) -> Self {
        Self::Says(part)
    }
}

/// Types into the field that shows `field`, lets `change(app, true)` bring a part, to be seen by
/// `sign`, types, takes it back with `change(app, false)` and types again. What went wrong, if a
/// letter did not arrive.
async fn typing_goes_on(
    case: &str,
    app: &mut EasyHarvest,
    field: &str,
    sign: impl Into<Sign<'_>>,
    change: impl Fn(&mut EasyHarvest, bool),
) -> Option<String> {
    let sign = sign.into();
    let mut window = Typing::new().await;
    let is_shown = async |app: &EasyHarvest| sign.is_in(&shown(app).await);
    window.click_into(app, field);
    let mut typed = field.to_owned();
    for (letter, is_there) in [("7", None), ("8", Some(true)), ("9", Some(false))] {
        if let Some(is_there) = is_there {
            change(app, is_there);
            assert_eq!(is_shown(app).await, is_there, "{case}: {sign:?}");
        } else {
            assert!(!is_shown(app).await, "{case}: {sign:?} is there already");
        }
        window.type_letter(app, letter);
        typed.push_str(letter);
        let fields = window.fields(app);
        if !fields.contains(&typed) {
            change(app, false);
            return Some(format!("{case}: no field shows {typed:?}: {fields:?}"));
        }
    }
    None
}

fn all_kept(wrong: impl IntoIterator<Item = Option<String>>) {
    let wrong: Vec<_> = wrong.into_iter().flatten().collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
}

fn send(app: &mut EasyHarvest, messages: impl IntoIterator<Item = Message>) {
    for message in messages {
        drop(app.update(message));
    }
}

fn open(app: &mut EasyHarvest, page: Page) {
    send(app, [Message::Nav(NavMsg::PageChanged(page))]);
}

fn template() -> EntryTemplate {
    EntryTemplate {
        label: "Turret QA".into(),
        project_id: 10,
        task_id: 1,
        hours: "1:30".into(),
        notes: String::new(),
    }
}

/// The day page with the form for a new entry, its project chosen if `is_chosen`.
pub(super) fn entry_form(dir: &std::path::Path, is_chosen: bool) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.recompute_project_options();
    open(&mut app, Page::Day);
    let answer = entry_msg(EntryMsg::Loaded(Ok(Vec::new())));
    let answer = answer_to(&app, AccountRequest::Day, answer);
    send(&mut app, [answer, entry_msg(EntryMsg::ShowForm)]);
    if is_chosen {
        send(&mut app, [entry_msg(EntryMsg::ProjectSelected(0))]);
    }
    let typed = [
        EntryMsg::HoursChanged("4".into()),
        EntryMsg::NotesChanged("note".into()),
    ];
    send(&mut app, typed.map(entry_msg));
    app
}

pub(super) fn budgets(app: &mut EasyHarvest, is_there: bool) {
    let managed = is_there.then(|| budget(10, 10.25, false));
    app.project_tracking.managed = managed.into_iter().collect();
}

#[tokio::test]
async fn typing_goes_on_when_the_budgets_arrive() {
    let part = "Test Chamber 10 · Aperture Science";
    let mut wrong = Vec::new();
    for (field, name) in [("4", "hours"), ("note", "notes")] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = entry_form(dir.path(), true);
        wrong.push(typing_goes_on(name, &mut app, field, part, budgets).await);
    }
    all_kept(wrong);
}

#[tokio::test]
async fn typing_goes_on_in_the_entry_form() {
    let dir = || tempfile::tempdir().unwrap();
    let templates = |app: &mut EasyHarvest, is_there: bool| {
        app.templates.entries = is_there.then(template).into_iter().collect();
    };
    let suggestions = |app: &mut EasyHarvest, is_there: bool| {
        let form = app.entry_form.as_mut().unwrap();
        form.project_query = if is_there { "Al".into() } else { String::new() };
    };
    let running = |app: &mut EasyHarvest, is_there: bool| {
        app.running_since = is_there.then(|| RunningSince {
            date: Date::new(2025, 1, 2).unwrap(),
            project: "Alpha".into(),
            task: "T1".into(),
        });
    };
    // The vacation tasks are loaded again: until then the form says so where the projects are.
    let tasks = |app: &mut EasyHarvest, is_there: bool| {
        let known = (!is_there).then(|| (1, "T1".into(), "Alpha".into()));
        app.settings_form.cached_task_list = known.into_iter().collect();
    };
    let mut wrong = Vec::new();
    for (field, name) in [("4", "hours"), ("note", "notes")] {
        let dirs = [dir(), dir(), dir(), dir()];
        let mut app = entry_form(dirs[0].path(), false);
        let case = format!("templates, {name}");
        let part = "Quick fill from template";
        wrong.push(typing_goes_on(&case, &mut app, field, part, templates).await);
        let mut app = entry_form(dirs[1].path(), false);
        tasks(&mut app, false);
        let case = format!("suggestions, {name}");
        wrong.push(typing_goes_on(&case, &mut app, field, "C > Alpha — T1", suggestions).await);
        let mut app = entry_form(dirs[2].path(), false);
        tasks(&mut app, false);
        let case = format!("tasks, {name}");
        let part = "your tasks from Harvest";
        wrong.push(typing_goes_on(&case, &mut app, field, part, tasks).await);
        let mut app = entry_form(dirs[3].path(), true);
        let case = format!("running timer, {name}");
        let part = "Harvest timer running since";
        wrong.push(typing_goes_on(&case, &mut app, field, part, running).await);
    }
    all_kept(wrong);
}

#[tokio::test]
async fn typing_goes_on_when_a_banner_appears_above_the_page() {
    let token = |app: &mut EasyHarvest, is_there: bool| {
        app.token_notice = is_there.then(|| "The token cannot be saved.".to_owned());
    };
    let old_file = |app: &mut EasyHarvest, is_there: bool| {
        app.old_token_notice = is_there.then(|| "Delete the old file.".to_owned());
    };
    let weeks = |app: &mut EasyHarvest, is_there: bool| {
        let monday = Date::new(2025, 1, 6).unwrap();
        let week = UnsubmittedWeek {
            monday,
            through: monday,
            hours: 8.0,
        };
        app.unsubmitted_weeks = is_there.then_some(week).into_iter().collect();
    };
    let banners: [(&str, Change); 3] = [
        ("cannot be saved", &token),
        ("old file", &old_file),
        ("unsubmitted", &weeks),
    ];
    let mut wrong = Vec::new();
    for (part, banner) in banners {
        let dir = tempfile::tempdir().unwrap();
        let mut app = entry_form(dir.path(), true);
        wrong.push(typing_goes_on(part, &mut app, "4", part, banner).await);
    }
    all_kept(wrong);
}

/// The settings of a connected app, with a folder of its own to tell its field by.
fn settings(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.recompute_project_options();
    open(&mut app, Page::Settings);
    app.settings_form.weekly_hours_input = "43".into();
    app.settings_form.data_dir_input = "/aperture".into();
    app
}

fn with_lead(app: &mut EasyHarvest) {
    app.settings.team_lead_mode = true;
    app.team_settings.members.push(team_member(9, "Wheatley"));
}

fn admin(app: &mut EasyHarvest, is_there: bool) {
    app.harvest_user_is_admin = is_there;
}

#[tokio::test]
async fn typing_goes_on_when_a_section_of_the_settings_comes_or_moves() {
    let dir = || tempfile::tempdir().unwrap();
    let elsewhere = |app: &mut EasyHarvest, is_there: bool| {
        app.settings.account_id = if is_there {
            "999".into()
        } else {
            String::new()
        };
    };
    // Chosen, the card of the task goes from the top to its place further down.
    let task = |app: &mut EasyHarvest, is_there: bool| {
        app.settings.holiday_task_ids = is_there.then_some(1).into_iter().collect();
    };
    let address = |app: &mut EasyHarvest, is_there: bool| {
        app.settings.harvest_web_address = is_there.then(|| "aperture.harvestapp.com".to_owned());
    };
    let lead = |app: &mut EasyHarvest, is_there: bool| app.settings.team_lead_mode = is_there;
    let hint = "You have Harvest Administrator access";
    let parts: [(&str, Sign, Change); 5] = [
        ("account elsewhere", ELSEWHERE.into(), &elsewhere),
        ("task chosen", Sign::Lower("Vacation task"), &task),
        (
            "address known",
            Sign::Lower("Harvest Web Address"),
            &address,
        ),
        ("admin", hint.into(), &admin),
        ("team lead", "No team members yet.".into(), &lead),
    ];
    let mut wrong = Vec::new();
    for (field, name) in [("43", "weekly hours"), ("/aperture", "folder")] {
        for (what, part, change) in parts {
            let dir = dir();
            let mut app = settings(dir.path());
            let case = format!("{what}, {name}");
            wrong.push(typing_goes_on(&case, &mut app, field, part, change).await);
        }
    }
    all_kept(wrong);
}

/// Another computer adds and removes members while somebody types a start day.
#[tokio::test]
async fn typing_goes_on_in_the_card_of_the_same_member() {
    const TYPED: &str = "05.01.2026";
    let dir = tempfile::tempdir().unwrap();
    let mut app = settings(dir.path());
    with_lead(&mut app);
    app.team_settings.members.push(team_member(11, "GLaDOS"));
    app.team.first_work_day_inputs.insert(9, TYPED.into());
    let mut wrong = Vec::new();
    for (place, name) in ["first", "in the middle", "last"].into_iter().enumerate() {
        let change = |app: &mut EasyHarvest, is_there: bool| {
            let members = &mut app.team_settings.members;
            members.retain(|member| member.harvest_user_id != 7);
            if is_there {
                members.insert(place, team_member(7, "Chell"));
            }
        };
        app.team.first_work_day_inputs.insert(9, TYPED.into());
        wrong.push(typing_goes_on(name, &mut app, TYPED, "#7", change).await);
    }
    all_kept(wrong);

    // The member themselves goes: what is typed then is for nobody else.
    app.team.first_work_day_inputs.insert(9, TYPED.into());
    let mut window = Typing::new().await;
    window.click_into(&app, TYPED);
    let members = &mut app.team_settings.members;
    members.retain(|member| member.harvest_user_id != 9);
    let before = window.fields(&app);
    window.type_letter(&mut app, "7");
    assert_eq!(window.fields(&app), before);
}

/// The answer to another token comes while somebody types, and a member was removed before.
#[tokio::test]
async fn another_account_does_not_move_the_cards_of_the_members() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = settings(dir.path());
    with_lead(&mut app);
    let members = &mut app.team_settings.members;
    members.insert(0, team_member(7, "Chell"));
    members.push(team_member(11, "GLaDOS"));
    open(&mut app, Page::Settings);
    app.team_settings.members.remove(0);
    let days = |app: &mut EasyHarvest| {
        let typed = [(9, "9".to_owned()), (11, "11".to_owned())];
        app.team.first_work_day_inputs.extend(typed);
    };
    days(&mut app);
    let mut window = Typing::new().await;
    window.click_into(&app, "9");
    app.forget_loaded();
    days(&mut app);
    window.type_letter(&mut app, "7");
    let typed = &app.team.first_work_day_inputs;
    assert_eq!((&*typed[&9], &*typed[&11]), ("97", "11"));
}

#[tokio::test]
async fn typing_goes_on_when_the_directory_is_there() {
    let dir = || tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();

    let team = dir();
    let mut app = settings(team.path());
    app.settings.team_lead_mode = true;
    app.team.add_form.name_input = "Wheat".into();
    let part = "Directory not loaded yet";
    wrong.push(typing_goes_on("directory, name", &mut app, "Wheat", part, admin).await);

    all_kept(wrong);
}

#[tokio::test]
async fn typing_goes_on_in_the_template_form() {
    let dir = || tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();
    let templates = |app: &mut EasyHarvest, is_there: bool| {
        app.templates.entries = is_there.then(template).into_iter().collect();
    };
    let suggestions = |app: &mut EasyHarvest, is_there: bool| {
        let query = if is_there { "Al" } else { "" };
        app.template_form.project_query = query.into();
    };
    for (field, name) in [("2:15", "hours"), ("pipes", "notes")] {
        let parts: [(&str, &str, Change); 2] = [
            ("templates arrive", "Turret QA", &templates),
            ("suggestions", "C > Alpha — T1", &suggestions),
        ];
        for (what, part, change) in parts {
            let dir = dir();
            let mut app = settings(dir.path());
            send(&mut app, [Message::Settings(SettingsMsg::TemplateAddOpen)]);
            app.template_form.hours = "2:15".into();
            app.template_form.notes = "pipes".into();
            let case = format!("{what}, {name}");
            wrong.push(typing_goes_on(&case, &mut app, field, part, change).await);
        }
    }
    all_kept(wrong);
}

/// The bookings of last year of `who` are read in vain, or they are there.
fn missing_years(who: Person) -> impl Fn(&mut EasyHarvest, bool) {
    move |app, is_there| {
        if is_there {
            app.account_requests.past_years = PastYears::default();
            let request = AccountRequest::PastYears(who);
            app.account_requests.reads.stop(request);
            let asked = app.account_requests.past_years.ask(who, 2024..=2024, 2025);
            let failed = PastYearsMsg::Loaded(asked, Err("The lift is stuck.".into()));
            drop(app.update(Message::PastYears(failed)));
        } else {
            let worked = entry(1, "2024-06-04", 2050.0, 1, false);
            have_booked(app, who, 2024..=2024, &[worked]);
        }
    }
}

#[tokio::test]
async fn typing_goes_on_when_the_carryover_has_something_to_say() {
    let dir = || tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();

    let carried = dir();
    let mut app = settings(carried.path());
    app.write_facts();
    app.own_mut().first_work_day = Date::new(2024, 1, 1);
    app.settings_form.carryover_year_input = "2025".into();
    let case = "years missing, carryover form";
    let change = missing_years(Person::Own);
    wrong.push(typing_goes_on(case, &mut app, "2025", NOT_LOADED, change).await);

    let who = Person::Member(9);
    for (field, name) in [("cake", "adjustment form"), ("party", "extra days form")] {
        let dir = dir();
        let mut app = settings(dir.path());
        with_lead(&mut app);
        app.member_facts(0).first_work_day = Date::new(2024, 1, 1);
        app.write_facts();
        let typed = [
            Message::Adjustment(Person::Member(9), AdjustmentMsg::Open),
            Message::Adjustment(
                Person::Member(9),
                AdjustmentMsg::ReasonChanged("cake".into()),
            ),
            Message::ExtraVacation(ExtraVacationMsg::Open(who)),
            Message::ExtraVacation(ExtraVacationMsg::NoteChanged("party".into())),
        ];
        send(&mut app, typed);
        let case = format!("years missing, member's {name}");
        wrong.push(typing_goes_on(&case, &mut app, field, NOT_LOADED, missing_years(who)).await);
    }
    all_kept(wrong);
}

#[tokio::test]
async fn typing_goes_on_when_years_without_bookings_are_noted() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = chell(dir.path());
    open(&mut app, Page::Settings);
    app.settings_form.carryover_year_input = "2031".into();
    let years = |who: Person| {
        move |app: &mut EasyHarvest, is_there: bool| {
            let years = if is_there { TWO_EMPTY } else { 2030..=2030 };
            give(app, who, years);
        }
    };
    let part = "Almost nothing is booked";
    let mut wrong = Vec::new();
    let change = years(Person::Own);
    wrong.push(typing_goes_on("own carryover form", &mut app, "2031", part, change).await);
    open(&mut app, Page::Stats);
    let answer = not_loaded::overtime(&app);
    send(
        &mut app,
        [
            answer,
            Message::Adjustment(Person::Own, AdjustmentMsg::Open),
        ],
    );
    let typed = Message::Adjustment(Person::Own, AdjustmentMsg::ReasonChanged("cake".into()));
    send(&mut app, [typed]);
    let change = years(Person::Own);
    change(&mut app, false);
    wrong.push(typing_goes_on("overtime page", &mut app, "cake", part, change).await);
    all_kept(wrong);
}

#[tokio::test]
async fn typing_goes_on_when_the_connection_form_grows_or_shrinks() {
    let dir = || tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();

    let first = dir();
    let mut app = settings(first.path());
    app.connect.account_input = "12".into();
    app.connect.needs_account_id = true;
    let failed = |app: &mut EasyHarvest, is_there: bool| {
        app.connect.error = is_there.then(|| "No account was found.".to_owned());
    };
    let part = "No account was found.";
    wrong.push(typing_goes_on("error, account ID", &mut app, "12", part, failed).await);

    let account = |app: &mut EasyHarvest, is_there: bool| {
        let account = harvest_account();
        app.connect.choices = is_there.then_some(account).into_iter().collect();
    };
    let second = dir();
    let mut app = settings(second.path());
    app.connect.account_input = "12".into();
    app.connect.needs_account_id = true;
    let part = "Which account do you use for work?";
    // The choices also take "Use another account" away, which stands in front of every field.
    let is_offered = async |app: &EasyHarvest| {
        let texts = shown(app).await;
        texts.iter().any(|t| t == "Use another account")
    };
    assert!(is_offered(&app).await);
    account(&mut app, true);
    assert!(!is_offered(&app).await);
    account(&mut app, false);
    wrong.push(typing_goes_on("choices, account ID", &mut app, "12", part, account).await);
    all_kept(wrong);
}

/// A client of a start whose settings name no account: the card has no status row, and it comes
/// with the client of an account. The answer that brings one also takes the account ID field away,
/// so the client is replaced here.
#[tokio::test]
async fn typing_goes_on_when_the_account_in_use_becomes_known() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = settings(dir.path());
    let account = |app: &mut EasyHarvest, is_there: bool| {
        let id = if is_there { "77" } else { "" };
        let token = ApiToken::new("t".to_owned());
        app.client = Some(HarvestClient::for_stub(&token, id, NOBODY).unwrap());
    };
    account(&mut app, false);
    assert!(app.setup_step().is_none(), "the settings are shown");
    app.connect.account_input = "12".into();
    app.connect.needs_account_id = true;
    let part = "Connected · Account 77";
    all_kept([typing_goes_on("account ID", &mut app, "12", part, account).await]);
}

fn harvest_account() -> easy_harvest_harvest::accounts::HarvestAccount {
    easy_harvest_harvest::accounts::HarvestAccount {
        id: 5,
        name: "Aperture".into(),
    }
}

fn entries_of_2025(app: &EasyHarvest) -> Message {
    let answer = Message::Vacation(VacationMsg::EntriesLoaded(Ok(Vec::new())));
    answer_to(app, AccountRequest::Vacation, answer)
}

#[tokio::test]
async fn typing_goes_on_on_the_vacation_page() {
    let mut wrong = Vec::new();
    for (field, name) in [
        ("20.01.2025", "vacation form"),
        ("party", "extra days form"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = vacation(dir.path());
        let case = format!("years missing, {name}");
        app.own_mut().first_work_day = Date::new(2024, 1, 1);
        let change = missing_years(Person::Own);
        wrong.push(typing_goes_on(&case, &mut app, field, MISSING, change).await);
    }
    // Without a summary there are no entries to show.
    let dir = tempfile::tempdir().unwrap();
    let mut app = vacation(dir.path());
    let entries = |app: &mut EasyHarvest, is_there: bool| app.vacation.is_loaded = is_there;
    entries(&mut app, false);
    let part = "No vacation entries for this year.";
    wrong.push(typing_goes_on("entries, extra days form", &mut app, "party", part, entries).await);
    all_kept(wrong);
}

/// As after "Refresh", or when another page has changed the bookings.
#[tokio::test]
async fn typing_goes_on_while_the_vacation_is_read_again() {
    let mut wrong = Vec::new();
    for (field, name) in [
        ("20.01.2025", "vacation form"),
        ("party", "extra days form"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = vacation(dir.path());
        let change = |app: &mut EasyHarvest, is_there: bool| {
            if is_there {
                drop(app.update(Message::Vacation(VacationMsg::Refresh)));
            } else {
                let answer = entries_of_2025(app);
                send(app, [answer]);
            }
        };
        wrong.push(typing_goes_on(name, &mut app, field, "Loading…", change).await);
    }
    all_kept(wrong);
}

/// The vacation page with both of its forms open.
fn vacation(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.holiday_task_ids = vec![1];
    app.write_facts();
    open(&mut app, Page::Vacation);
    let answer = entries_of_2025(&app);
    let typed = [
        Message::Vacation(VacationMsg::ShowForm),
        Message::Vacation(VacationMsg::FromChanged("20.01.2025".into())),
        Message::ExtraVacation(ExtraVacationMsg::Open(Person::Own)),
        Message::ExtraVacation(ExtraVacationMsg::NoteChanged("party".into())),
    ];
    send(&mut app, [answer].into_iter().chain(typed));
    app
}

#[tokio::test]
async fn typing_goes_on_when_the_months_arrive() {
    let months = |app: &mut EasyHarvest, is_there: bool| {
        app.own_mut().first_work_day = Date::new(2025, 1, if is_there { 1 } else { 31 });
        drop(app.load_stats());
        overtime_arrives(app, &[]);
    };
    let dir = tempfile::tempdir().unwrap();
    let mut app = adjustment_form(dir.path());
    months(&mut app, false);
    let part = "Monthly Breakdown";
    all_kept([typing_goes_on("months", &mut app, "cake", part, months).await]);
}

#[tokio::test]
async fn typing_goes_on_when_earlier_years_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = adjustment_form(dir.path());
    app.own_mut().first_work_day = Date::new(2024, 1, 1);
    let change = missing_years(Person::Own);
    all_kept([typing_goes_on("years missing", &mut app, "cake", MISSING, change).await]);
}

/// The overtime page with the form for an adjustment, a reason typed.
fn adjustment_form(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.write_facts();
    open(&mut app, Page::Stats);
    let answer = not_loaded::overtime(&app);
    send(
        &mut app,
        [
            answer,
            Message::Adjustment(Person::Own, AdjustmentMsg::Open),
        ],
    );
    let typed = Message::Adjustment(Person::Own, AdjustmentMsg::ReasonChanged("cake".into()));
    send(&mut app, [typed]);
    app
}

/// As when the page is opened again: the figures are read again while the form is open.
#[tokio::test]
async fn typing_goes_on_while_the_overtime_is_read_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = adjustment_form(dir.path());
    drop(app.on_stats_refresh());
    overtime_arrives(&mut app, &[]);

    let change = |app: &mut EasyHarvest, is_there: bool| {
        if is_there {
            drop(app.on_stats_refresh());
        } else {
            overtime_arrives(app, &[]);
        }
    };
    let part = "Loading overtime";
    all_kept([typing_goes_on("overtime page", &mut app, "cake", part, change).await]);
}

#[tokio::test]
async fn typing_goes_on_in_the_budget_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = connected(dir.path(), NOBODY);
    app.recompute_project_options();
    app.page = Page::ProjectTracking;
    let show = crate::app::ProjectTrackingMsg::ShowForm;
    let query = crate::app::ProjectTrackingMsg::ProjectQueryChanged("zz".into());
    send(&mut app, [show, query].map(Message::ProjectTracking));
    let lead = |app: &mut EasyHarvest, is_there: bool| {
        app.settings.team_lead_mode = is_there;
        let member = is_there.then(|| team_member(9, "Wheatley"));
        app.team_settings.members = member.into_iter().collect();
    };
    let part = "Count hours of";
    all_kept([typing_goes_on("team", &mut app, "zz", part, lead).await]);
}

#[tokio::test]
async fn typing_goes_on_on_the_bookings_page() {
    let offered = |app: &mut EasyHarvest, is_there: bool| {
        let query = if is_there { "nothing" } else { "" };
        let typed = BookingsMsg::ProjectQueryChanged(query.into());
        send(app, [Message::Bookings(typed)]);
    };
    let part = "project matches \"nothing\".";
    let mut wrong = Vec::new();
    for (field, case) in [("01.01.2025", "offered, from"), ("pipe", "offered, search")] {
        let dir = tempfile::tempdir().unwrap();
        let mut app = bookings(dir.path());
        wrong.push(typing_goes_on(case, &mut app, field, part, offered).await);
    }
    all_kept(wrong);
}

/// The Bookings page of one project, from a day to a day.
fn bookings(dir: &std::path::Path) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.recompute_project_options();
    app.page = Page::Bookings;
    app.assignments_load = AssignmentsLoad::Loaded;
    app.bookings.projects = vec![(17, "Test Chamber 17".into(), "Aperture".into())];
    let typed = [
        BookingsMsg::PeriodChosen(Period::FromTo),
        BookingsMsg::FromChanged("01.01.2025".into()),
        BookingsMsg::ToChanged("31.01.2025".into()),
        BookingsMsg::SearchChanged("pipe".into()),
    ];
    send(&mut app, typed.map(Message::Bookings));
    app
}

/// The page of the setup at `step`, asked for by somebody who is set up.
fn setup(dir: &std::path::Path, step: SetupStep) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.page = Page::Settings;
    app.setup.step = Some(step);
    app
}

#[tokio::test]
async fn typing_goes_on_in_the_setup() {
    let dir = || tempfile::tempdir().unwrap();
    let mut wrong = Vec::new();

    let unusable = |app: &mut EasyHarvest, is_there: bool| {
        let file = app.settings.data_dir.join("employment.json");
        if is_there {
            std::fs::write(file, "cake").unwrap();
        } else {
            std::fs::remove_file(file).unwrap();
        }
        app.reload_facts();
    };
    for (field, name) in [("43", "week"), ("22", "days")] {
        let dir = dir();
        let mut app = setup(dir.path(), SetupStep::Work);
        send(&mut app, [Message::Setup(SetupMsg::Change)]);
        app.setup.week_input = "43".into();
        app.setup.days_input = "22".into();
        let case = format!("history, {name}");
        wrong.push(typing_goes_on(&case, &mut app, field, "Try again", unusable).await);
    }

    // The field for the pensum is asked for where none is saved.
    let other = dir();
    let mut app = setup(other.path(), SetupStep::Work);
    send(&mut app, [Message::Setup(SetupMsg::Change)]);
    app.write_facts();
    app.setup.days_input = "22".into();
    let mut mine = None;
    app.write_facts_with(|history| mine.clone_from(&history.own))
        .unwrap();
    let pensum = |app: &mut EasyHarvest, is_there: bool| {
        app.write_facts_with(|history| history.own = mine.clone().filter(|_| !is_there))
            .unwrap();
    };
    wrong.push(typing_goes_on("pensum, days", &mut app, "22", "Your pensum", pensum).await);

    let third = dir();
    let mut app = setup(third.path(), SetupStep::Connect);
    send(
        &mut app,
        [Message::Connect(crate::app::ConnectMsg::AccountChanged(
            "12".into(),
        ))],
    );
    app.connect.needs_account_id = true;
    let note = |app: &mut EasyHarvest, is_there: bool| {
        app.settings_form.data_dir_note = is_there.then(|| "The folder was taken.".to_owned());
    };
    let part = "The folder was taken.";
    wrong.push(typing_goes_on("folder note, account ID", &mut app, "12", part, note).await);
    all_kept(wrong);
}
