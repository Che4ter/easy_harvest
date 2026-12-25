//! Enter in a field of a form does what the button of the form does.

use super::*;
use crate::app::Period;
use crate::app::drawn::{enter_in, press_in};
use crate::app::harvest_stub::entry_msg;
use crate::app::tests::team_member;
use crate::app::{
    AdjustmentMsg, BookingsMsg, EntryForm, EntryMsg, PensumMsg, ProjectTrackingMsg, SettingsMsg,
    VacationMsg, WorkDayMsg,
};
use easy_harvest_core::secret::ApiToken;
use iced::keyboard::Key;
use iced::keyboard::key::Code;

/// The app on `page`, by a lead with one member, after `messages`.
fn opened(dir: &std::path::Path, page: Page, messages: Vec<Message>) -> EasyHarvest {
    let mut app = connected(dir, NOBODY);
    app.settings.team_lead_mode = true;
    app.settings.holiday_task_ids = vec![1];
    app.team_settings.members = vec![team_member(7, "Wheatley")];
    app.reload_history();
    // Without the load a change of the page starts: the pages would say "Loading…".
    app.page = page;
    app.recompute_vacation_summary();
    for message in messages {
        drop(app.update(message));
    }
    // After the messages: a typed token puts the account field away again.
    app.connect.needs_account_id = true;
    app
}

/// What Enter says in the field that shows `field`, after a letter has shown that the click
/// arrives there.
async fn entered(app: &EasyHarvest, field: &str) -> Vec<Message> {
    let letter = Key::Character("x".into());
    let typed = press_in(app, field, letter, Code::KeyX).await;
    assert!(!typed.is_empty(), "the click does not arrive: {field}");
    enter_in(app, field).await
}

struct Form {
    page: Page,
    /// What opens the form and types into its fields a text no other field shows.
    messages: Vec<Message>,
    fields: &'static [&'static str],
    /// Whether a message is what the button of the form says.
    saves: fn(&Message) -> bool,
}

fn form(
    page: Page,
    messages: Vec<Message>,
    fields: &'static [&'static str],
    saves: fn(&Message) -> bool,
) -> Form {
    Form {
        page,
        messages,
        fields,
        saves,
    }
}

/// Those of the pages besides the settings.
fn page_forms() -> Vec<Form> {
    vec![
        form(
            Page::Day,
            vec![
                entry_msg(EntryMsg::ShowForm),
                entry_msg(EntryMsg::NotesChanged("cake".into())),
            ],
            &["cake"],
            |m| matches!(m, Message::Entry(m) if matches!(**m, EntryMsg::Submit)),
        ),
        form(
            Page::Day,
            [
                WorkDayMsg::EditStart,
                WorkDayMsg::BreakAdd,
                WorkDayMsg::StartInputChanged("07:11".into()),
                WorkDayMsg::EndInputChanged("17:11".into()),
                WorkDayMsg::BreakStartChanged(0, "12:11".into()),
                WorkDayMsg::BreakEndChanged(0, "13:11".into()),
            ]
            .map(Message::WorkDay)
            .into(),
            &["07:11", "17:11", "12:11", "13:11"],
            |m| matches!(m, Message::WorkDay(WorkDayMsg::EditSave)),
        ),
        form(
            Page::Vacation,
            [
                VacationMsg::ShowForm,
                VacationMsg::FromChanged("11.11.2025".into()),
                VacationMsg::ToChanged("12.11.2025".into()),
            ]
            .map(Message::Vacation)
            .into(),
            &["11.11.2025", "12.11.2025"],
            |m| matches!(m, Message::Vacation(VacationMsg::FormSubmit)),
        ),
        form(
            Page::Vacation,
            [
                ExtraVacationMsg::Open(Person::Own),
                ExtraVacationMsg::DaysChanged("7.5".into()),
                ExtraVacationMsg::NoteChanged("cake".into()),
            ]
            .map(Message::ExtraVacation)
            .into(),
            &["7.5", "cake"],
            |m| matches!(m, Message::ExtraVacation(ExtraVacationMsg::Save)),
        ),
        form(
            Page::Stats,
            [
                AdjustmentMsg::Open,
                AdjustmentMsg::DateChanged("11.11.2025".into()),
                AdjustmentMsg::HoursChanged("7.77".into()),
                AdjustmentMsg::ReasonChanged("cake".into()),
            ]
            .map(|msg| Message::Adjustment(Person::Own, msg))
            .into(),
            &["11.11.2025", "7.77", "cake"],
            |m| matches!(m, Message::Adjustment(Person::Own, AdjustmentMsg::Save)),
        ),
        form(
            Page::ProjectTracking,
            [
                ProjectTrackingMsg::ShowForm,
                ProjectTrackingMsg::NameChanged("cake".into()),
                ProjectTrackingMsg::BudgetHoursChanged("777".into()),
            ]
            .map(Message::ProjectTracking)
            .into(),
            &["cake", "777"],
            |m| matches!(m, Message::ProjectTracking(ProjectTrackingMsg::FormSubmit)),
        ),
    ]
}

/// Those of the settings page about the user.
fn settings_forms() -> Vec<Form> {
    let settings = Message::Settings;
    vec![
        // The token is secret: its field shows a dot for each letter.
        form(
            Page::Settings,
            connecting(),
            &["••••", "4711"],
            |m| matches!(m, Message::Connect(ConnectMsg::Submit)),
        ),
        form(
            Page::Settings,
            [
                SettingsMsg::WeeklyHoursChanged("37.7".into()),
                SettingsMsg::HolidaysChanged("27".into()),
                SettingsMsg::FirstWorkDayChanged("11.11.2024".into()),
            ]
            .map(settings)
            .into(),
            &["37.7", "27", "11.11.2024"],
            |m| matches!(m, Message::Settings(SettingsMsg::SaveProfile)),
        ),
        form(
            Page::Settings,
            [
                PensumMsg::AddOpen(Person::Own),
                PensumMsg::DateChanged("11.11.2025".into()),
                PensumMsg::PercentageChanged("77".into()),
            ]
            .map(Message::Pensum)
            .into(),
            &["11.11.2025", "77"],
            |m| matches!(m, Message::Pensum(PensumMsg::Save)),
        ),
        form(
            Page::Settings,
            [
                SettingsMsg::CarryoverHolidayChanged("3.5".into()),
                SettingsMsg::CarryoverOvertimeChanged("7.77".into()),
            ]
            .map(settings)
            .into(),
            &["3.5", "7.77"],
            |m| matches!(m, Message::Settings(SettingsMsg::CarryoverSave)),
        ),
        form(
            Page::Settings,
            vec![settings(SettingsMsg::WebAddressChanged("cake".into()))],
            &["cake"],
            |m| matches!(m, Message::Settings(SettingsMsg::SaveWebAddress)),
        ),
        form(
            Page::Settings,
            [
                SettingsMsg::TemplateAddOpen,
                SettingsMsg::TemplateAddLabelChanged("cake".into()),
                SettingsMsg::TemplateAddHoursChanged("7:07".into()),
                SettingsMsg::TemplateAddNotesChanged("lemon".into()),
            ]
            .map(settings)
            .into(),
            &["cake", "7:07", "lemon"],
            |m| matches!(m, Message::Settings(SettingsMsg::TemplateAddSave)),
        ),
    ]
}

/// Those of the settings page about the team.
fn team_forms() -> Vec<Form> {
    let team = Message::Team;
    let sam = Person::Member(7);
    vec![
        form(
            Page::Settings,
            [
                TeamMsg::NameChanged("cake".into()),
                TeamMsg::HarvestIdChanged("4711".into()),
                TeamMsg::PercentageChanged("77".into()),
            ]
            .map(team)
            .into(),
            &["cake", "4711", "77"],
            |m| matches!(m, Message::Team(TeamMsg::AddMember)),
        ),
        form(
            Page::Settings,
            vec![team(TeamMsg::FirstWorkDayInputChanged(
                7,
                "11.11.2024".into(),
            ))],
            &["11.11.2024"],
            |m| matches!(m, Message::Team(TeamMsg::FirstWorkDaySave(7))),
        ),
        form(
            Page::Settings,
            [
                AdjustmentMsg::Open,
                AdjustmentMsg::DateChanged("11.11.2025".into()),
                AdjustmentMsg::HoursChanged("7.77".into()),
                AdjustmentMsg::ReasonChanged("cake".into()),
            ]
            .map(|msg| Message::Adjustment(sam, msg))
            .into(),
            &["11.11.2025", "7.77", "cake"],
            |m| {
                matches!(
                    m,
                    Message::Adjustment(Person::Member(7), AdjustmentMsg::Save)
                )
            },
        ),
        form(
            Page::Settings,
            [
                ExtraVacationMsg::Open(sam),
                ExtraVacationMsg::DaysChanged("7.5".into()),
                ExtraVacationMsg::NoteChanged("cake".into()),
            ]
            .map(Message::ExtraVacation)
            .into(),
            &["7.5", "cake"],
            |m| matches!(m, Message::ExtraVacation(ExtraVacationMsg::Save)),
        ),
    ]
}

#[tokio::test]
async fn enter_saves_in_every_form() {
    let mut without = Vec::new();
    for form in [page_forms(), settings_forms(), team_forms()]
        .into_iter()
        .flatten()
    {
        let dir = tempfile::tempdir().unwrap();
        let page = form.page;
        let app = opened(dir.path(), page.clone(), form.messages);
        for field in form.fields {
            let said = entered(&app, field).await;
            if !matches!(&*said, [only] if (form.saves)(only)) {
                without.push(format!("{page:?}, {field}: {said:?}"));
            }
        }
    }
    assert!(without.is_empty(), "{}", without.join("\n"));
}

/// The field would switch the folder at once.
#[tokio::test]
async fn enter_does_nothing_in_the_data_folder_of_the_settings() {
    let dir = tempfile::tempdir().unwrap();
    let typed = Message::Settings(SettingsMsg::DataDirChanged("/cake".into()));
    let app = opened(dir.path(), Page::Settings, vec![typed]);
    assert!(entered(&app, "/cake").await.is_empty());
}

#[tokio::test]
async fn enter_does_nothing_in_a_search_or_filter_field() {
    let search = |msg| Message::Settings(msg);
    let cases = [
        (
            Page::Day,
            vec![
                entry_msg(EntryMsg::ShowForm),
                entry_msg(EntryMsg::ProjectQueryChanged("cake".into())),
            ],
        ),
        (
            Page::ProjectTracking,
            [
                ProjectTrackingMsg::ShowForm,
                ProjectTrackingMsg::ProjectQueryChanged("cake".into()),
            ]
            .map(Message::ProjectTracking)
            .into(),
        ),
        (
            Page::Settings,
            vec![
                search(SettingsMsg::TemplateAddOpen),
                search(SettingsMsg::TemplateAddProjectQueryChanged("cake".into())),
            ],
        ),
        (
            Page::Settings,
            vec![search(SettingsMsg::HolidayTaskQueryChanged("cake".into()))],
        ),
        (
            Page::Settings,
            vec![Message::Team(TeamMsg::DirectoryQueryChanged("cake".into()))],
        ),
        (
            Page::Bookings,
            vec![bookings(BookingsMsg::ProjectQueryChanged("cake".into()))],
        ),
        (
            Page::Bookings,
            [
                BookingsMsg::ProjectChosen(10),
                BookingsMsg::PeriodChosen(Period::FromTo),
                BookingsMsg::FromChanged("cake".into()),
            ]
            .map(bookings)
            .into(),
        ),
    ];
    for (page, messages) in cases {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path(), page.clone(), Vec::new());
        app.harvest_user_is_admin = true;
        app.assignments = vec![crate::app::harvest_stub::assignment(10, "Alpha", 1)];
        app.assignments_load = crate::app::AssignmentsLoad::Loaded;
        app.recompute_task_list();
        for message in messages {
            drop(app.update(message));
        }
        let said = entered(&app, "cake").await;
        assert!(said.is_empty(), "{page:?}: {said:?}");
    }
}

/// Enter is the button: where that one is switched off or not there, it does nothing.
#[tokio::test]
async fn enter_does_nothing_where_the_button_is_off() {
    type Case = (
        &'static [&'static str],
        Page,
        Vec<Message>,
        fn(&mut EasyHarvest),
    );
    let cases: [Case; 4] = [
        (
            &["11.11.2025", "12.11.2025"],
            Page::Vacation,
            [
                VacationMsg::ShowForm,
                VacationMsg::FromChanged("11.11.2025".into()),
                VacationMsg::ToChanged("12.11.2025".into()),
            ]
            .map(Message::Vacation)
            .into(),
            |app| app.vacation.form.as_mut().unwrap().submitting = true,
        ),
        (
            &["cake"],
            Page::Day,
            vec![entry_msg(EntryMsg::NotesChanged("cake".into()))],
            |app| {
                let mut form = EntryForm::new();
                (form.notes_input, form.submitting) = ("cake".into(), true);
                app.entry_form = Some(form);
            },
        ),
        (
            &["••••", "4711"],
            Page::Settings,
            connecting(),
            |app| {
                app.connect.connecting = true;
            },
        ),
        (
            &["••••", "4711"],
            Page::Settings,
            connecting(),
            |app| {
                app.connect.choices = vec![account()];
            },
        ),
    ];
    let mut said_all = Vec::new();
    for (fields, page, messages, switch_off) in cases {
        let dir = tempfile::tempdir().unwrap();
        let mut app = opened(dir.path(), page.clone(), messages);
        switch_off(&mut app);
        for field in fields {
            let said = entered(&app, field).await;
            said_all.extend((!said.is_empty()).then(|| format!("{page:?}, {field}: {said:?}")));
        }
    }
    assert!(said_all.is_empty(), "{}", said_all.join("\n"));
}

fn connecting() -> Vec<Message> {
    let token = ConnectMsg::TokenChanged(ApiToken::new("cake"));
    let account = ConnectMsg::AccountChanged("4711".into());
    [token, account].map(Message::Connect).into()
}

fn account() -> easy_harvest_harvest::accounts::HarvestAccount {
    easy_harvest_harvest::accounts::HarvestAccount {
        id: 1,
        name: "Aperture".into(),
    }
}

fn bookings(msg: BookingsMsg) -> Message {
    Message::Bookings(msg)
}
