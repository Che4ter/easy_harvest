//! The question before an entry is deleted, in the place of its buttons.

use iced::widget::{Space, button, row, text};
use iced::{Alignment, Color, Element};

use super::{DANGER, FONT_MEDIUM, FONT_SEMIBOLD, TEXT_MUTED, compact_ghost_btn, danger_btn_style};
use crate::app::{EasyHarvest, ListEntry, Message, PensumMsg, Person};

/// The question in place of a row's buttons before the row is deleted.
pub(super) fn delete_question<'a>(cancel: Message, delete: Message) -> Element<'a, Message> {
    let confirm = text("Confirm")
        .font(FONT_SEMIBOLD)
        .size(12)
        .color(Color::WHITE);
    row![
        text("Delete?").font(FONT_MEDIUM).size(12).color(DANGER),
        Space::new().width(6).height(6),
        compact_ghost_btn("Cancel", TEXT_MUTED).on_press(cancel),
        Space::new().width(4).height(4),
        button(confirm)
            .style(danger_btn_style)
            .padding([3, 8])
            .on_press(delete),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// The button that asks before `entry` of `who` is deleted, or the question once it was pressed.
/// `button` makes the button from the message it sends, `delete` is the answer that deletes.
pub(super) fn delete_button<'a>(
    state: &EasyHarvest,
    who: Person,
    entry: ListEntry,
    button: impl FnOnce(Message) -> Element<'a, Message>,
    delete: Message,
) -> Element<'a, Message> {
    if state.is_asking_to_delete(who, entry) {
        delete_question(Message::Pensum(PensumMsg::DeleteCancel), delete)
    } else {
        button(Message::Pensum(PensumMsg::DeleteAsk(who, entry)))
    }
}
