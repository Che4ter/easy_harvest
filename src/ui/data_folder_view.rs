//! The data folder section of the settings page.

use iced::widget::{column, row};
use iced::{Alignment, Element};

use super::kit::{
    Ground, caption, card, field_label, input, outline_btn, primary_btn, section_heading,
};
use super::theme::{ITEM_GAP, SECTION_GAP, SUCCESS};
use crate::app::{EasyHarvest, Message, SettingsMsg};

/// What the last folder change did, when there is something to say about it.
pub(super) fn note(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let note = state.settings_form.data_dir_note.as_ref()?;
    Some(caption(note).into())
}

pub(super) fn section(state: &EasyHarvest) -> Element<'_, Message> {
    let form = &state.settings_form;
    let path = input("Path…", &form.data_dir_input)
        .on_input(|v| Message::Settings(SettingsMsg::DataDirChanged(v)));
    let browse =
        outline_btn("Browse…", Ground::Card).on_press(Message::Settings(SettingsMsg::PickDataDir));
    let apply = primary_btn("Apply").on_press(Message::Settings(SettingsMsg::SaveDataDir));
    let is_applied = form.saved.data_dir;
    let feedback = is_applied.then(|| field_label("Applied!").color(SUCCESS));

    let content = column![
        section_heading("Data Folder"),
        caption(
            "Your settings and local work-day records are stored here. Point this to a OneDrive or cloud folder to sync across devices."
        ),
        row![path, browse]
            .spacing(ITEM_GAP)
            .align_y(Alignment::Center),
        row![apply, feedback]
            .spacing(ITEM_GAP)
            .align_y(Alignment::Center),
        note(state),
        form.log_problem.as_deref().map(caption),
    ];
    card(content.spacing(SECTION_GAP)).into()
}
