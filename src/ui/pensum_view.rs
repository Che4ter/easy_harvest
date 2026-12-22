//! The pensum in the settings and on the team member card: what is wrong with the history, a
//! change made by an older version, the percentage field of a member, and the note beside figures
//! that are being calculated again.

use iced::widget::{Row, Space, column, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::{DANGER, FONT_REGULAR, WARNING, caption, field_label, input_style, outline_btn_sm};
use crate::app::{
    EasyHarvest, HISTORY_UNUSABLE, Message, PensumMsg, Person, TeamMsg, percentage_text,
};

/// Why the history cannot be used and the ways out; nothing while it can.
pub(super) fn problem_notice(state: &EasyHarvest) -> Element<'_, Message> {
    let Some(problem) = state.history_problem() else {
        return Space::new().into();
    };
    column![
        field_label("Pensum"),
        text(HISTORY_UNUSABLE)
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER),
        caption(problem),
        caption(
            "A new history starts with the current pensum for all days. Changes entered before are lost."
        ),
        row![
            outline_btn_sm("Try again").on_press(Message::Pensum(PensumMsg::TryAgain)),
            outline_btn_sm("Start a new history").on_press(Message::Pensum(PensumMsg::StartNew)),
        ]
        .spacing(8),
    ]
    .spacing(6)
    .into()
}

/// Says that an older version changed the pensum of `who`; nothing when none did.
pub(super) fn outside_notice(state: &EasyHarvest, who: Person) -> Element<'_, Message> {
    let Some(outside) = state.pensum_changed_outside(who) else {
        return Space::new().into();
    };
    let (whose, place) = match who {
        Person::Own => ("Your pensum", "Settings \u{2192} Pensum"),
        Person::Member(_) => ("This pensum", "Settings \u{2192} Team"),
    };
    let notice = format!(
        "{whose} was changed to {} % outside this version. Add it with its date under {place}.",
        percentage_text(outside)
    );
    row![
        text(notice)
            .font(FONT_REGULAR)
            .size(12)
            .color(WARNING)
            .width(Length::Fill),
        outline_btn_sm("Ignore").on_press(Message::Pensum(PensumMsg::IgnoreOutside(who))),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// Says that wrong carryovers of `who` are being calculated again; the figures shown are the old
/// ones until then.
pub(super) fn carryover_note(state: &EasyHarvest, who: Person) -> Option<Element<'_, Message>> {
    state
        .is_carryover_updating(who)
        .then(|| caption("Carryover is being updated").into())
}

/// Team member card: the pensum input row with its save button.
pub(super) fn member_row(state: &EasyHarvest, id: i64) -> Row<'_, Message> {
    let typed = state.team.work_percentage_inputs.get(&id).cloned();
    let shown = typed.unwrap_or_else(|| percentage_text(state.pensum_today(Person::Member(id))));
    row![
        field_label("Pensum %"),
        text_input("100", &shown)
            .on_input(move |v| Message::Team(TeamMsg::WorkPercentageInputChanged(id, v)))
            .size(13)
            .padding([6, 10])
            .style(input_style)
            .width(Length::Fixed(80.0)),
        Space::new().width(Length::Fill),
        outline_btn_sm("Save").on_press(Message::Team(TeamMsg::MemberSave(id))),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
}
