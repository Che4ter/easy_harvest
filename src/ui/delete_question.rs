//! The question before an entry is deleted. It lies over the end of the row, with "Cancel" where
//! the button was that asks: a double click deletes nothing, and no text moves.

use iced::widget::text::LineHeight;
use iced::widget::{Space, button, container, opaque, row, stack, text};
use iced::{Alignment, Background, Border, Color, Element, Length, Padding, gradient};

use super::kit::{CONTROL_LINE, Ground, delete_chip_btn, outline_btn};
use super::theme::SMALL;
use super::{
    DANGER, FONT_MEDIUM, FONT_SEMIBOLD, ITEM_GAP, SMALL_GAP, TEXT_MUTED, compact_ghost_btn,
    with_alpha,
};
use crate::app::{EasyHarvest, ListEntry, Message, PensumMsg, Person};

/// [`question_with`] in a row of small buttons.
pub(super) fn delete_question<'a>(
    question: Option<&'a str>,
    cancel: button::Button<'a, Message>,
    delete: Message,
) -> Element<'a, Message> {
    question_with(DeleteButton::Chip, question, cancel, delete)
}

/// The answers, after `question` if there is one. `cancel` looks as `look` says and is at least as
/// wide as the button in whose place it stands.
pub(super) fn question_with<'a>(
    look: DeleteButton,
    question: Option<&'a str>,
    cancel: button::Button<'a, Message>,
    delete: Message,
) -> Element<'a, Message> {
    // As high as `cancel`, which has more room inside its border.
    let (line, padding) = match look {
        DeleteButton::Chip => (LineHeight::default(), [3, 8]),
        DeleteButton::Card => (CONTROL_LINE.into(), [8, 12]),
    };
    let question = question.map(|question| {
        let question = text(question).font(FONT_MEDIUM).size(SMALL).color(DANGER);
        row![question, Space::new().width(ITEM_GAP)]
    });
    let confirm = text("Confirm")
        .font(FONT_SEMIBOLD)
        .size(SMALL)
        .line_height(line)
        .color(Color::WHITE);
    row![
        question,
        button(confirm)
            .style(danger_btn_style)
            .padding(padding)
            .on_press(delete),
        Space::new().width(SMALL_GAP),
        cancel,
    ]
    .align_y(Alignment::Center)
    .into()
}

/// The button of a row that asks before the row is deleted.
#[derive(Clone, Copy)]
pub(super) enum DeleteButton {
    /// "×".
    Chip,
    /// "Delete" with the border of a button on a card.
    Card,
}

/// How `entry` of `who` is deleted: the button that asks, and the question once it was pressed.
pub(super) struct Deletion {
    who: Person,
    entry: ListEntry,
    is_asking: bool,
    button: DeleteButton,
    delete: Message,
}

impl Deletion {
    /// `delete` is the answer that deletes.
    pub(super) fn new(
        state: &EasyHarvest,
        who: Person,
        entry: ListEntry,
        button: DeleteButton,
        delete: Message,
    ) -> Self {
        Self {
            who,
            entry,
            is_asking: state.is_asking_to_delete(who, entry),
            button,
            delete,
        }
    }

    pub(super) const fn is_asking(&self) -> bool {
        self.is_asking
    }

    /// The button that asks. It stands at the end of the row.
    pub(super) fn button(&self) -> Element<'static, Message> {
        let ask = Message::Pensum(PensumMsg::DeleteAsk(self.who, self.entry));
        match self.button {
            DeleteButton::Chip => delete_chip_btn(ask),
            DeleteButton::Card => outline_btn("Delete", Ground::Card).on_press(ask).into(),
        }
    }

    /// `row` with the question over its end while it is open. `background` is the colour behind
    /// the row.
    pub(super) fn over<'a>(
        self,
        row: impl Into<Element<'a, Message>>,
        background: Color,
    ) -> Element<'a, Message> {
        if !self.is_asking {
            return row.into();
        }
        let cancel = match self.button {
            DeleteButton::Chip => compact_ghost_btn("Cancel", TEXT_MUTED),
            DeleteButton::Card => outline_btn("Cancel", Ground::Card),
        };
        let cancel = cancel.on_press(Message::Pensum(PensumMsg::DeleteCancel));
        // The question about a member is a text of its own below the name.
        let question = (self.entry != ListEntry::Member).then_some("Delete?");
        let question = container(question_with(self.button, question, cancel, self.delete))
            .height(Length::Fill)
            .padding(Padding::ZERO.left(14))
            .align_y(Alignment::Center)
            .style(move |_| background.into());
        let covered = row![fade_to(background), opaque(question)];
        let covered = container(covered)
            .width(Length::Fill)
            .align_x(Alignment::End);
        stack![row.into(), covered].width(Length::Fill).into()
    }
}

/// The text under the question ends softly.
fn fade_to<'a>(background: Color) -> Element<'a, Message> {
    let to_the_right = std::f32::consts::FRAC_PI_2;
    let fade = gradient::Linear::new(to_the_right)
        .add_stop(0.0, with_alpha(background, 0.0))
        .add_stop(1.0, background);
    container(Space::new())
        .width(16)
        .height(Length::Fill)
        .style(move |_| container::Style::default().background(Background::from(fade)))
        .into()
}

fn danger_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.85,
        button::Status::Pressed => 0.7,
        _ => 1.0,
    };
    button::Style {
        background: Some(iced::Background::Color(with_alpha(DANGER, alpha))),
        text_color: Color::WHITE,
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}
