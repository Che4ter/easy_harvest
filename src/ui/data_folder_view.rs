//! The data folder section of the settings page.

use iced::widget::{Space, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::{
    FONT_MEDIUM, SECTION_GAP, SUCCESS, caption, card_btn_sm, card_style, input_style, primary_btn,
    section_heading,
};
use crate::app::{EasyHarvest, Message, SettingsMsg};

/// What the last folder change did, when there is something to say about it.
pub(super) fn note(state: &EasyHarvest) -> Element<'_, Message> {
    match &state.settings_form.data_dir_note {
        Some(note) => caption(note).into(),
        None => Space::new().into(),
    }
}

pub(super) fn section(state: &EasyHarvest) -> Element<'_, Message> {
    let browse_btn = card_btn_sm("Browse…").on_press(Message::Settings(SettingsMsg::PickDataDir));

    let save_row: Element<Message> = {
        let btn = primary_btn("Apply").on_press(Message::Settings(SettingsMsg::SaveDataDir));

        let feedback: Element<Message> = if state.settings_form.saved.data_dir {
            text("Applied!")
                .font(FONT_MEDIUM)
                .size(12)
                .color(SUCCESS)
                .into()
        } else {
            Space::new().into()
        };

        row![btn, Space::new().width(10).height(10), feedback]
            .align_y(Alignment::Center)
            .into()
    };

    container(
        column![
            section_heading("Data Folder"),
            caption("Your settings and local work-day records are stored here. Point this to a OneDrive or cloud folder to sync across devices."),
            row![
                text_input("Path…", &state.settings_form.data_dir_input)
                    .on_input(|v| Message::Settings(SettingsMsg::DataDirChanged(v)))
                    .size(13)
                    .padding([8, 10])
                    .style(input_style),
                Space::new().width(8).height(8),
                browse_btn,
            ]
            .align_y(Alignment::Center),
            save_row,
            note(state),
        ]
        .push(state.settings_form.log_problem.as_deref().map(caption))
        .spacing(SECTION_GAP),
    )
    .style(card_style)
    .padding(12)
    .width(Length::Fill)
    .into()
}
