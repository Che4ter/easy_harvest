//! The extra vacation days on the vacation page: the entries of the year and the form for a new
//! one.

use iced::widget::text::Wrapping;
use iced::widget::{Column, Space, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::delete_question::delete_button;
use super::{
    DANGER, Decimals, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING, TEXT_MUTED, TEXT_PRIMARY,
    balance_color, card_btn_sm, card_style, field_label, input_style, outline_btn_sm, primary_btn,
    section_heading, signed,
};
use crate::app::{EasyHarvest, ExtraVacationForm, ExtraVacationMsg, ListEntry, Message, Person};
use easy_harvest_core::state::extra_vacation::ExtraVacation;

/// Fits `-100.00 days`.
const DAYS_WIDTH: f32 = 90.0;

/// The days of the shown person in `year`; those of a viewed member cannot be changed. The texts
/// name the year, because the bookings can push the header of the page out of sight.
pub(super) fn year_section(state: &EasyHarvest, year: i32) -> Element<'_, Message> {
    let who = state.shown_person();
    let is_own = who == Person::Own;
    let form = state.extra_vacation_form(who).filter(|_| is_own);
    // "Cancel" is in the form: here the second click of a double click would close it again.
    let button = (is_own && form.is_none()).then(|| {
        let open = ExtraVacationMsg::Open(who);
        outline_btn_sm("+ Add days").on_press(Message::ExtraVacation(open))
    });
    let heading = row![
        section_heading(format!("Extra vacation days {year}")),
        Space::new().width(Length::Fill),
        button,
    ]
    .align_y(Alignment::Center);

    let entries = state
        .extra_vacation(who)
        .map_or(&[][..], |list| list.of_year(year));
    let list: Element<Message> = if entries.is_empty() {
        text(format!("No extra vacation days for {year}."))
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .into()
    } else {
        let rows = entries.iter().map(|entry| {
            let delete = is_own.then(|| {
                delete_button(
                    state,
                    who,
                    ListEntry::ExtraVacation(entry.id),
                    |ask| card_btn_sm("Delete").on_press(ask).into(),
                    Message::ExtraVacation(ExtraVacationMsg::Delete(who, entry.id)),
                )
            });
            entry_row(entry, delete)
        });
        Column::with_children(rows).spacing(LIST_ROW_SPACING).into()
    };
    column![heading, form.map(form_card), list]
        .spacing(8)
        .into()
}

fn entry_row<'a>(
    entry: &'a ExtraVacation,
    delete: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let days = text(format!("{} days", signed(entry.days, Decimals::Two)))
        .font(FONT_SEMIBOLD)
        .size(13)
        .color(balance_color(entry.days, Decimals::Two))
        .width(DAYS_WIDTH);
    let note = text(&entry.note)
        .font(FONT_REGULAR)
        .size(13)
        .color(TEXT_PRIMARY)
        .wrapping(Wrapping::WordOrGlyph)
        .width(Length::Fill);
    container(
        row![days, note, delete]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .style(card_style)
    .padding([8, 12])
    .width(Length::Fill)
    .into()
}

fn form_card(form: &ExtraVacationForm) -> Element<'_, Message> {
    let save = || Message::ExtraVacation(ExtraVacationMsg::Save);
    let input = |example, value, typed: fn(String) -> ExtraVacationMsg| {
        text_input(example, value)
            .on_input(move |v| Message::ExtraVacation(typed(v)))
            .on_submit(save())
            .style(input_style)
            .size(13)
            .padding([8, 10])
    };
    let error = form.error.as_deref();
    let error = error.map(|e| text(e).font(FONT_REGULAR).size(12).color(DANGER));
    container(
        column![
            field_label(format!(
                "Days in {} (negative to take away)",
                form.year_input
            )),
            input(
                "e.g. 5 or -2.5",
                &form.days_input,
                ExtraVacationMsg::DaysChanged
            ),
            field_label("Note"),
            input(
                "e.g. service anniversary",
                &form.note_input,
                ExtraVacationMsg::NoteChanged
            ),
            error,
            row![
                primary_btn("Add days").on_press(save()),
                card_btn_sm("Cancel").on_press(Message::ExtraVacation(ExtraVacationMsg::Cancel)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(8),
    )
    .style(card_style)
    .padding(14)
    .width(Length::Fill)
    .into()
}
