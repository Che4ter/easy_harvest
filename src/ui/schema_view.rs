//! The page of an app that must not write in its data folder: it is too old, or cannot tell.

use iced::widget::{Button, Column, Row, column, row, text};
use iced::{Alignment, Element};

use super::delete_question::{DeleteButton, question_with};
use super::kit::{Ground, body, caption, error_line, outline_btn, primary_btn};
use super::setup_view::in_one_card;
use super::theme::{
    FIGURE, FONT_SEMIBOLD, ITEM_GAP, SECTION_GAP, TEXT_MUTED, TEXT_PRIMARY, WARNING,
};
use crate::app::{DAMAGED, FolderProblem, Message, SchemaMsg, SchemaState, TOO_OLD, TOO_OLD_TITLE};

/// Asked before a damaged number is replaced.
const USE_QUESTION: &str =
    "Use it anyway? If a newer version uses this folder too, this one can damage its files.";

/// What is to say about a new version and what the button for it does.
pub(crate) struct UpdateOffer {
    pub text: Option<String>,
    /// The label, and whether it can be pressed.
    pub button: Option<(&'static str, bool)>,
}

/// The page that says `problem`. `update` is what the app knows of a new version.
pub(crate) fn view<'a>(
    state: &'a SchemaState,
    problem: &'a FolderProblem,
    update: UpdateOffer,
) -> Element<'a, Message> {
    let (title, content) = match problem {
        FolderProblem::TooOld => (TOO_OLD_TITLE, too_old(update)),
        FolderProblem::Damaged => ("This folder cannot be used", damaged(state)),
        FolderProblem::Unreadable(reason) => {
            ("This folder cannot be read", unreadable(state, reason))
        }
    };
    let title = text(title).font(FONT_SEMIBOLD).size(FIGURE);
    let refused = state
        .refused_text()
        .map(|text| caption(text).color(WARNING));
    in_one_card(column![title.color(TEXT_PRIMARY), refused, content])
}

fn too_old<'a>(update: UpdateOffer) -> Column<'a, Message> {
    let button = update.button.map(|(label, can_press)| {
        primary_btn(label).on_press_maybe(can_press.then_some(Message::StartUpdate))
    });
    let releases = send("All releases", SchemaMsg::OpenReleases);
    column![
        body(TOO_OLD),
        update.text.map(caption),
        answers(row![button, releases, choose_folder()]),
    ]
    .spacing(SECTION_GAP)
}

fn damaged(state: &SchemaState) -> Column<'_, Message> {
    let text = format!("{DAMAGED} Until it is clear, nothing is saved here.");
    let try_again = try_again(state.is_looking());
    let actions = answers_to_damaged(state.is_asking(), try_again, Some(choose_folder()));
    column![body(text), state.error().map(error_line), actions].spacing(SECTION_GAP)
}

/// The same for a folder that is only typed.
pub(super) fn typed_folder<'a>(is_asking: bool) -> Element<'a, Message> {
    answers_to_damaged(is_asking, try_again(false), None)
}

/// What can be done about a damaged number, or the question once it `is_asking`.
fn answers_to_damaged<'a>(
    is_asking: bool,
    try_again: Button<'a, Message>,
    also: Option<Button<'a, Message>>,
) -> Element<'a, Message> {
    if is_asking {
        let cancel = send("Cancel", SchemaMsg::CancelUse);
        let confirm = Message::Schema(SchemaMsg::Use);
        let answers = question_with(DeleteButton::Card, None, cancel, confirm);
        return column![caption(USE_QUESTION).color(WARNING), answers]
            .spacing(ITEM_GAP)
            .into();
    }
    let anyway = send("Use this folder anyway", SchemaMsg::AskToUse);
    answers(row![try_again, anyway, also])
}

fn unreadable<'a>(state: &'a SchemaState, reason: &'a str) -> Column<'a, Message> {
    column![
        body(
            "The file schema.json in this folder cannot be read at the moment. Until it can, nothing is saved here."
        ),
        caption(reason).color(TEXT_MUTED),
        answers(row![try_again(state.is_looking()), choose_folder()]),
    ]
    .spacing(SECTION_GAP)
}

/// Off while the folder has not answered yet.
fn try_again<'a>(is_looking: bool) -> Button<'a, Message> {
    let ask = Message::Schema(SchemaMsg::TryAgain);
    primary_btn("Try again").on_press_maybe((!is_looking).then_some(ask))
}

fn choose_folder<'a>() -> Button<'a, Message> {
    send("Choose another folder", SchemaMsg::ChooseFolder)
}

fn send(label: &str, msg: SchemaMsg) -> Button<'_, Message> {
    outline_btn(label, Ground::Card).on_press(Message::Schema(msg))
}

/// Buttons side by side, in a second line when they do not fit.
fn answers(buttons: Row<'_, Message>) -> Element<'_, Message> {
    let buttons = buttons.spacing(ITEM_GAP).align_y(Alignment::Center);
    buttons.wrap().vertical_spacing(ITEM_GAP).into()
}
