//! The vacation task in the settings: the chosen ones, the search and the list to choose from.

use iced::widget::{column, container, row};
use iced::{Alignment, Element, Length};

use super::kit::{
    self, accent_chip_style, caption, card, delete_chip_btn, field_label, input, scrolled_dropdown,
    section_heading, suggestion,
};
use super::theme::{DANGER, LINE_GAP, LIST_ROW_SPACING, SECTION_GAP, TEXT_PRIMARY};
use crate::app::{AssignmentsLoad, EasyHarvest, Message, SettingsMsg, VACATION_TASK_SEARCH_ID};

/// The list scrolls from here on, so a company with many tasks does not fill the page.
const LIST_HEIGHT: f32 = 210.0;

/// The card in the settings.
pub(super) fn section(state: &EasyHarvest) -> Element<'_, Message> {
    let content = if let Some(reason) = missing_tasks(state) {
        column![reason]
    } else {
        let query = &state.settings_form.holiday_task_query;
        let search = input("Search by task or project…", query)
            .on_input(|v| Message::Settings(SettingsMsg::HolidayTaskQueryChanged(v)))
            .id(iced::widget::Id::new(VACATION_TASK_SEARCH_ID));
        column![
            caption("Hours booked on this task count as vacation. You can choose more than one."),
            chosen_tasks(state),
            search,
            task_list(state),
        ]
    };
    let heading = section_heading("Vacation task");
    card(column![heading, content.spacing(SECTION_GAP)].spacing(SECTION_GAP)).into()
}

/// Why there is no task to choose; nothing when there is one.
pub(super) fn missing_tasks(state: &EasyHarvest) -> Option<Element<'static, Message>> {
    let reason = caption(state.missing_tasks()?);
    Some(match state.assignments_load {
        AssignmentsLoad::Failed(_) => reason.color(DANGER).into(),
        AssignmentsLoad::Waiting | AssignmentsLoad::Loaded => reason.into(),
    })
}

/// The chosen tasks, each with a button to remove it.
fn chosen_tasks(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let chosen = &state.settings.holiday_task_ids;
    let tasks = &state.settings_form.cached_task_list;
    let chips = chosen.iter().map(|&id| {
        let task = tasks.iter().find(|(task, ..)| *task == id);
        let name = task.map_or_else(|| format!("#{id}"), |(_, name, _)| name.clone());
        let name = field_label(name).color(TEXT_PRIMARY);
        let remove = delete_chip_btn(Message::Settings(SettingsMsg::HolidayTaskToggle(id)));
        container(row![name.width(Length::Fill), remove].align_y(Alignment::Center))
            .style(|_| accent_chip_style(0.10, 0.40))
            .padding([5, 8])
            .width(Length::Fill)
            .into()
    });
    (!chosen.is_empty()).then(|| column(chips).spacing(LIST_ROW_SPACING).into())
}

/// The tasks that fit the search and are not chosen yet. Once one is chosen, only a search opens
/// the list: most people need no second one.
fn task_list(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let chosen = &state.settings.holiday_task_ids;
    let query = &state.settings_form.holiday_task_query;
    if query.trim().is_empty() && !chosen.is_empty() {
        return None;
    }
    let found = state.vacation_task_matches(query);
    if found.is_empty() {
        return Some(caption("No task fits.").into());
    }
    let mut rows = found
        .into_iter()
        .filter(|(id, ..)| !chosen.contains(id))
        .map(|(id, name, project)| {
            suggestion(column![kit::name(name), caption(project)].spacing(LINE_GAP))
                .on_press(Message::Settings(SettingsMsg::HolidayTaskToggle(*id)))
                .into()
        })
        .peekable();
    // Everything that fits is chosen already.
    rows.peek()?;
    let list = scrolled_dropdown(column(rows).padding(4));
    Some(list.max_height(LIST_HEIGHT).into())
}
