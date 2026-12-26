//! The pages of the setup, also shown after a log out in the place of the settings.

use iced::widget::{Column, Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length};

use super::kit::{
    self, Ground, accent_chip_style, caption, card, error_line, field_label, input, outline_btn,
    outline_btn_style, primary_btn, scrolled_dropdown, suggestion,
};
use super::search_field::search_field;
use super::theme::{
    ACCENT, DANGER, FIGURE, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, HEADING, ITEM_GAP, LINE_GAP,
    SECTION_GAP, SMALL, SMALL_GAP, TEXT_PRIMARY, WARNING, with_alpha,
};
use super::{connect_view, data_folder_view, pensum_view, schema_view, start_view};
use crate::app::{
    EasyHarvest, FolderState, Message, SettingsMsg, SetupMsg, SetupStep, TaskChoice, VacationTask,
    Work,
};

/// The buttons of the page with the values have to fit into one line.
const CARD_WIDTH: f32 = 460.0;

/// The list of the tasks scrolls from here on.
const LIST_HEIGHT: f32 = 170.0;

/// So many tasks fit into [`LIST_HEIGHT`]; with more there is a search above the list.
const TASKS_THAT_FIT: usize = 3;

/// The width of a field for a number.
pub(super) const NUMBER_WIDTH: f32 = 72.0;

/// How many pages the setup has.
const PAGES: usize = 5;

const fn number(step: SetupStep) -> usize {
    match step {
        SetupStep::Folder => 1,
        SetupStep::Connect => 2,
        SetupStep::Work => 3,
        SetupStep::Start => 4,
        SetupStep::Check => PAGES,
    }
}

pub(super) fn view(state: &EasyHarvest, step: SetupStep) -> Element<'_, Message> {
    let (title, content) = match step {
        SetupStep::Folder => ("Where shall your data be stored?", folder(state)),
        SetupStep::Connect => ("Connect to Harvest", connect(state)),
        SetupStep::Work => ("Is this right for you?", work(state)),
        SetupStep::Start => (
            "When did you start at this company?",
            start_view::start(state),
        ),
        SetupStep::Check if state.is_second_computer() => {
            ("This folder is set up already.", check(state))
        }
        SetupStep::Check => ("Is this right?", start_view::check(state)),
    };
    let place = state
        .is_setup_open()
        .then(|| caption(format!("Step {} of {PAGES}", number(step))));
    let title = text(title).font(FONT_SEMIBOLD).size(FIGURE);
    let title = column![place, title.color(TEXT_PRIMARY)].spacing(SMALL_GAP);
    in_one_card(column![title, content])
}

/// A page without tabs: one card in the middle of the window.
pub(super) fn in_one_card(content: Column<'_, Message>) -> Element<'_, Message> {
    let card = card(content.spacing(SECTION_GAP))
        .padding(18)
        .max_width(CARD_WIDTH);
    // Some pages are higher than a small window.
    let centered = container(card).center_x(Length::Fill);
    container(scrollable(centered)).center(Length::Fill).into()
}

pub(super) fn sentence<'a>(content: impl text::IntoFragment<'a>) -> text::Text<'a> {
    let line = text(content).font(FONT_REGULAR).size(HEADING);
    line.color(TEXT_PRIMARY)
}

pub(super) fn error(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let error = state.setup.error.as_ref()?;
    Some(error_line(error).into())
}

/// The buttons at the bottom of a page, one at each side.
pub(super) fn buttons<'a>(
    left: Option<Element<'a, Message>>,
    right: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    // The space counts twice, before and after the one that fills.
    row![left, Space::new().width(Length::Fill), right]
        .spacing(SMALL_GAP)
        .align_y(Alignment::Center)
        .into()
}

/// The main button with another way on beside it. With a long label the main one goes below.
fn answers<'a>(
    other: Option<Element<'a, Message>>,
    main: button::Button<'a, Message>,
) -> Element<'a, Message> {
    let answers = row![other, main]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center);
    let answers = answers
        .wrap()
        .vertical_spacing(ITEM_GAP)
        .align_x(Alignment::End);
    answers.into()
}

/// The orange button, dimmed while it is off.
pub(super) fn main_button<'a>(
    label: impl text::IntoFragment<'a>,
    msg: Option<Message>,
) -> button::Button<'a, Message> {
    primary_btn(label).on_press_maybe(msg)
}

fn other_answer(label: &str, msg: SetupMsg) -> Element<'_, Message> {
    let answer = outline_btn(label, Ground::Card).padding([8, 16]);
    answer.on_press(Message::Setup(msg)).into()
}

pub(super) fn back() -> Element<'static, Message> {
    other_answer("Back", SetupMsg::Back)
}

fn folder(state: &EasyHarvest) -> Element<'_, Message> {
    let typed = &state.settings_form.data_dir_input;
    let path = input("Path…", typed)
        .on_input(|v| Message::Settings(SettingsMsg::DataDirChanged(v)))
        .on_submit(Message::Setup(SetupMsg::Next));
    let browse =
        outline_btn("Browse…", Ground::Card).on_press(Message::Settings(SettingsMsg::PickDataDir));
    let notes = state.is_setup_open().then(|| {
        let notes = state.setup.folder_notes(typed).into_iter();
        column(notes.map(|note| caption(note).color(WARNING).into())).spacing(ITEM_GAP)
    });
    let is_loading = state.is_setup_open() && state.setup.may_be_loading();
    let anew = is_loading.then(|| other_answer("Set up anew", SetupMsg::SetUpAnew));
    let way_back = state.setup.schema.has_way_back().then(back);
    let next = Message::Setup(SetupMsg::Next);
    let go_on = main_button("Continue", (!is_loading).then_some(next));
    let number = state.setup.number.is_asking();
    let go_on = number.is_none().then(|| answers(anew, go_on));
    let has_buttons = way_back.is_some() || go_on.is_some();
    column![
        caption(
            "Your start and end times and your settings are files in this folder. In OneDrive they are backed up, and a second computer can use them too."
        ),
        row![path, browse].spacing(ITEM_GAP).align_y(Alignment::Center),
        notes,
        error(state),
        state.settings_form.log_problem.as_deref().map(caption),
        number.map(schema_view::typed_folder),
        has_buttons.then(|| buttons(way_back, go_on)),
    ]
    .spacing(SECTION_GAP)
    .into()
}

fn connect(state: &EasyHarvest) -> Element<'_, Message> {
    column![
        connect_view::form(state, data_folder_view::note(state)),
        buttons(Some(back()), connect_view::connect_button(state)),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// Who is connected, and the way back for somebody else.
pub(super) fn connected_as(state: &EasyHarvest) -> Element<'_, Message> {
    if state.client.is_none() {
        return caption("Connecting to Harvest…").into();
    }
    let names = state.connect.connected_as.as_deref();
    let who = names.map_or_else(
        || "Connected.".to_owned(),
        |names| format!("Connected as {names}."),
    );
    with_link(caption(who).into(), "Not you?", SetupMsg::NotMe)
}

/// A line of a page with a link at its right edge.
pub(super) fn with_link<'a>(
    line: Element<'a, Message>,
    label: &'a str,
    msg: SetupMsg,
) -> Element<'a, Message> {
    let way = button(text(label).font(FONT_MEDIUM).size(SMALL))
        .style(button::text)
        .padding(0)
        .on_press(Message::Setup(msg));
    row![container(line).width(Length::Fill), way]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center)
        .into()
}

/// The answer that was chosen among others: with a border and a tint.
pub(super) fn chosen(answer: button::Button<'_, Message>) -> button::Button<'_, Message> {
    answer.style(|theme, status| {
        let style = outline_btn_style(theme, status);
        button::Style {
            background: Some(with_alpha(ACCENT, 0.12).into()),
            border: style.border.color(ACCENT),
            ..style
        }
    })
}

fn work(state: &EasyHarvest) -> Element<'_, Message> {
    let is_changing = state.setup.is_changing();
    let work = state.work();
    let values = if is_changing {
        fields(state)
    } else {
        let sentences = work.iter().flat_map(Work::sentences);
        column(sentences.map(|line| sentence(line).into()))
            .spacing(ITEM_GAP)
            .into()
    };
    let yes = work.map_or_else(|_| "Yes".to_owned(), |work| work.yes());
    let fits = Message::Setup(SetupMsg::FitsMe);
    let fits = state.can_confirm_work().then_some(fits);
    let yes = main_button(yes, fits);
    let change = (!is_changing).then(|| other_answer("No, change", SetupMsg::Change));
    // The button says it again, in the place of an error.
    let folder = state.setup_folder_problem();
    let folder = folder.filter(|problem| state.setup.error.as_ref() != Some(problem));
    // What can appear above the fields is one part with the line above it.
    let above = column![
        connected_as(state),
        folder.map(|problem| caption(problem).color(WARNING)),
        pensum_view::problem_notice(state),
    ]
    .spacing(SECTION_GAP);
    column![
        above,
        values,
        vacation_task(state),
        caption(
            "If your pensum changed this year, today's counts here. Add the change later in Settings → Pensum."
        ),
        state.known_start().map(sentence),
        error(state),
        buttons(Some(back()), Some(answers(change, yes))),
    ]
    .spacing(SECTION_GAP)
    .into()
}

/// A label with its field on the right.
fn field<'a>(
    label: &'a str,
    typed: &'a str,
    unit: &'a str,
    on_input: impl Fn(String) -> SetupMsg + 'a,
) -> Element<'a, Message> {
    let input = input("", typed)
        .on_input(move |v| Message::Setup(on_input(v)))
        .on_submit(Message::Setup(SetupMsg::FitsMe))
        .padding([7, 8])
        .align_x(Alignment::End)
        .width(NUMBER_WIDTH);
    row![
        container(sentence(label)).width(Length::Fill),
        input,
        container(caption(unit)).width(28),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center)
    .into()
}

fn fields(state: &EasyHarvest) -> Element<'_, Message> {
    let setup = &state.setup;
    let pensum = state.asks_for_pensum().then(|| {
        field(
            "Your pensum",
            &setup.pensum_input,
            "%",
            SetupMsg::PensumChanged,
        )
    });
    let week = field(
        "Full-time hours a week",
        &setup.week_input,
        "h",
        SetupMsg::WeekChanged,
    );
    column![
        column![week, pensum].spacing(ITEM_GAP),
        field(
            "Vacation days a year",
            &setup.days_input,
            "",
            SetupMsg::DaysChanged
        ),
        state.work().ok().map(|work| sentence(work.line())),
    ]
    .spacing(ITEM_GAP)
    .into()
}

/// The task for vacation: a sentence, the question with the list, or why there is no list.
fn vacation_task(state: &EasyHarvest) -> Element<'_, Message> {
    match state.vacation_task() {
        VacationTask::Told(told) => sentence(told).into(),
        VacationTask::NoList(reason) => {
            let again = outline_btn("Try again", Ground::Card)
                .on_press(Message::Setup(SetupMsg::LoadTasks));
            let without = SetupMsg::TaskPicked(TaskChoice::NotInTheList);
            let without =
                outline_btn("Go on without", Ground::Card).on_press(Message::Setup(without));
            let is_answer = !state.is_loading_tasks();
            let reason = caption(reason);
            column![
                if is_answer {
                    reason.color(DANGER)
                } else {
                    reason
                },
                is_answer.then(|| row![again, without].spacing(ITEM_GAP)),
            ]
            .spacing(ITEM_GAP)
            .into()
        }
        VacationTask::Asked => {
            let search = &state.setup.task_search;
            let has_more = state.vacation_task_matches("").len() > TASKS_THAT_FIT;
            let field = has_more.then(|| {
                search_field("Search task, project or client…", search, |text| {
                    Message::Setup(SetupMsg::TaskSearched(text))
                })
            });
            let without = state.without_task_note();
            let other = SetupMsg::TaskPicked(TaskChoice::NotInTheList);
            let other = outline_btn("My task is not in the list", Ground::Card)
                .on_press(Message::Setup(other));
            column![
                field_label("On which task do you book vacation?"),
                field,
                task_list(state, has_more),
                if without.is_some() {
                    chosen(other)
                } else {
                    other
                },
                without.map(caption),
            ]
            .spacing(ITEM_GAP)
            .into()
        }
    }
}

/// The tasks that match the search, or that there are none. With `has_search` the list stays as high
/// as it is: a field that moves while somebody types in it is hard to follow.
fn task_list(state: &EasyHarvest, has_search: bool) -> Element<'_, Message> {
    let tasks = state.vacation_task_choices();
    let search = state.setup.task_search.trim();
    let none = tasks.is_empty().then(|| -> Element<'_, Message> {
        let none = caption(format!("No task matches \"{search}\"."));
        container(none).padding([8, 12]).into()
    });
    let rows = tasks.into_iter().map(|(id, name, project)| {
        let pick = SetupMsg::TaskPicked(TaskChoice::Task(*id));
        let is_chosen = state.setup.task == TaskChoice::Task(*id);
        let choice = suggestion(column![kit::name(name), caption(project)].spacing(LINE_GAP))
            .on_press(Message::Setup(pick));
        let row = container(choice).width(Length::Fill);
        if is_chosen {
            row.style(|_| accent_chip_style(0.10, 0.40)).into()
        } else {
            row.into()
        }
    });
    let height = if has_search {
        Length::Fixed(LIST_HEIGHT)
    } else {
        Length::Shrink
    };
    scrolled_dropdown(column(rows).push(none).padding(4))
        .height(height)
        .max_height(LIST_HEIGHT)
        .into()
}

/// The folder of another computer: what it says, with nothing to enter.
fn check(state: &EasyHarvest) -> Element<'_, Message> {
    let sentences = state.work().into_iter().flat_map(|work| work.sentences());
    let is_ready = state.client.is_some() && state.setup.folder == Some(FolderState::SetUp);
    let problem = state.setup_folder_problem();
    let next = Message::Setup(SetupMsg::Next);
    column![
        connected_as(state),
        problem.map(|problem| caption(problem).color(WARNING)),
        state
            .facts_notice_here()
            .map(|notice| caption(notice).color(WARNING)),
        column(sentences.map(|line| sentence(line).into())).spacing(ITEM_GAP),
        state.known_start().map(sentence),
        start_view::balance(state),
        state
            .other_account_notice()
            .map(|notice| caption(notice).color(WARNING)),
        caption("You can change this in the settings."),
        error(state),
        buttons(
            Some(back()),
            Some(main_button("Start", is_ready.then_some(next)).into())
        ),
    ]
    .spacing(SECTION_GAP)
    .into()
}
