//! The card of the entry templates in the settings.

use iced::widget::{Space, button, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::delete_question::{DeleteButton, Deletion};
use super::{
    ACCENT, DANGER, FONT_MEDIUM, FONT_REGULAR, LIST_ROW_SPACING, SECTION_GAP, SURFACE_RAISED,
    TEXT_MUTED, TEXT_PRIMARY, caption, card_btn_sm, card_style, dropdown_container_style,
    field_label, input_style, primary_btn, section_heading, suggestion_btn_style, with_alpha,
};
use crate::app::{EasyHarvest, ListEntry, Message, Person, SettingsMsg};
use easy_harvest_core::search::Search;
use easy_harvest_core::state::favorites::ProjectOption;

fn template_add_form(state: &EasyHarvest) -> Element<'_, Message> {
    let opts = &state.cached_project_options;
    let search = Search::new(&state.template_form.project_query);
    let suggestions: Vec<(usize, &ProjectOption)> = opts
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            state.template_form.project.is_none()
                && o.matches_query(&search)
                && !state.template_form.project_query.is_empty()
        })
        .take(6)
        .collect();

    let project_suggestions: Element<Message> = if suggestions.is_empty() {
        Space::new().into()
    } else {
        let items: Vec<Element<Message>> = suggestions
            .iter()
            .map(|(idx, opt)| {
                let idx = *idx;
                button(
                    text(opt.search_text.clone())
                        .font(FONT_REGULAR)
                        .size(13)
                        .color(TEXT_PRIMARY),
                )
                .style(suggestion_btn_style)
                .padding([8, 12])
                .width(Length::Fill)
                .on_press(Message::Settings(SettingsMsg::TemplateAddProjectSelected(
                    idx,
                )))
                .into()
            })
            .collect();

        container(column(items).spacing(1))
            .style(dropdown_container_style)
            .width(Length::Fill)
            .into()
    };

    let error: Element<Message> = if let Some(err) = &state.template_form.error {
        text(err.as_str())
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else {
        Space::new().into()
    };

    let save_btn =
        primary_btn("Save Template").on_press(Message::Settings(SettingsMsg::TemplateAddSave));

    column![
        field_label("Name"),
        text_input("e.g. Travel Luzern-Olten", &state.template_form.label)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddLabelChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        field_label("Project & Task"),
        text_input("Search…", &state.template_form.project_query)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddProjectQueryChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        project_suggestions,
        field_label("Default hours (optional)"),
        text_input("e.g. 1:30", &state.template_form.hours)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddHoursChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        field_label("Notes (optional)"),
        text_input("Pre-filled notes…", &state.template_form.notes)
            .on_input(|v| Message::Settings(SettingsMsg::TemplateAddNotesChanged(v)))
            .size(13)
            .padding([8, 10])
            .style(input_style),
        error,
        row![
            save_btn,
            card_btn_sm("Cancel").on_press(Message::Settings(SettingsMsg::TemplateAddCancel)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(8)
    .into()
}

/// ↑ / ↓ button for reordering templates; `None` renders it disabled.
fn template_move_btn(label: &str, msg: Option<SettingsMsg>) -> Element<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(13))
        .style(|_, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered => with_alpha(ACCENT, 0.1),
                _ => iced::Color::TRANSPARENT,
            })),
            text_color: match status {
                button::Status::Hovered => ACCENT,
                button::Status::Disabled => with_alpha(TEXT_MUTED, 0.35),
                _ => TEXT_MUTED,
            },
            border: iced::Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .padding([2, 7])
        .on_press_maybe(msg.map(Message::Settings))
        .into()
}

pub(super) fn templates_section(state: &EasyHarvest) -> Element<'_, Message> {
    // "Cancel" is in the form: here the second click of a double click would close it again.
    let header_btn = (!state.template_form.open)
        .then(|| primary_btn("+ Add").on_press(Message::Settings(SettingsMsg::TemplateAddOpen)));

    let heading_row = row![
        section_heading("Entry Templates"),
        Space::new().width(Length::Fill),
        header_btn,
    ]
    .align_y(Alignment::Center);

    // ── Existing templates ────────────────────────────────────────────────────

    let template_rows: Vec<Element<Message>> = state
        .templates
        .entries
        .iter()
        .enumerate()
        .map(|(idx, tpl)| {
            let hours_label: Element<Message> = if tpl.hours.is_empty() {
                Space::new().into()
            } else {
                caption(format!("{}h", tpl.hours)).into()
            };

            let notes_label: Element<Message> = if tpl.notes.is_empty() {
                Space::new().into()
            } else {
                caption(&tpl.notes).into()
            };

            // Look up project/task names for display
            let opts = &state.cached_project_options;
            let task_label: Element<Message> = if let Some(opt) = opts
                .iter()
                .find(|o| o.project_id == tpl.project_id && o.task_id == tpl.task_id)
            {
                caption(format!("{} › {}", opt.project_name, opt.task_name)).into()
            } else {
                Space::new().into()
            };

            let deletion = Deletion::new(
                state,
                Person::Own,
                ListEntry::Template(idx),
                DeleteButton::Chip,
                Message::Settings(SettingsMsg::TemplateDelete(idx)),
            );
            let last = state.templates.entries.len() - 1;
            let up_btn = template_move_btn(
                "\u{2191}",
                (idx > 0).then_some(SettingsMsg::TemplateMoveUp(idx)),
            );
            let down_btn = template_move_btn(
                "\u{2193}",
                (idx < last).then_some(SettingsMsg::TemplateMoveDown(idx)),
            );

            let row = row![
                column![
                    text(&tpl.label)
                        .font(FONT_MEDIUM)
                        .size(13)
                        .color(TEXT_PRIMARY),
                    task_label,
                    row![hours_label, notes_label].spacing(8),
                ]
                .spacing(2)
                .width(Length::Fill),
                up_btn,
                down_btn,
                deletion.button(),
            ]
            .spacing(2)
            .align_y(Alignment::Center);
            deletion.over(row, SURFACE_RAISED)
        })
        .collect();

    let empty_hint: Element<Message> =
        if state.templates.entries.is_empty() && !state.template_form.open {
            text("No templates yet. Add one to quickly fill the entry form.")
                .font(FONT_REGULAR)
                .size(12)
                .color(TEXT_MUTED)
                .into()
        } else {
            Space::new().into()
        };

    // ── Add form ──────────────────────────────────────────────────────────────

    let add_form: Element<Message> = if state.template_form.open {
        template_add_form(state)
    } else {
        Space::new().into()
    };

    let template_list: Element<Message> = if template_rows.is_empty() {
        Space::new().into()
    } else {
        column(template_rows).spacing(LIST_ROW_SPACING).into()
    };

    container(column![heading_row, empty_hint, template_list, add_form].spacing(SECTION_GAP))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}
