//! The extra vacation days with the form for new ones: those of a year on the vacation page, all of
//! a member on their card.

use easy_harvest_core::show::{Decimals, signed};
use iced::widget::text::Wrapping;
use iced::widget::{Column, Space, column, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::delete_question::{DeleteButton, Deletion};
use super::kit::{
    CONTROL_LINE, Ground, amount, body, caption, card, error_line, field_label, form_buttons,
    input, low_row, muted, outline_btn, primary_btn, section_heading,
};
use super::member_card_view::at_the_end;
use super::{
    DANGER, FONT_MEDIUM, ITEM_GAP, LIST_ROW_SPACING, SURFACE, SURFACE_RAISED, balance_color,
    card_btn_sm, input_style,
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
        outline_btn("+ Add days", Ground::Page).on_press(Message::ExtraVacation(open))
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
        muted(format!("No extra vacation days for {year}.")).into()
    } else {
        let rows = entries.iter().map(|entry| {
            let deletion = is_own.then(|| deletion_of(state, who, entry, DeleteButton::Card));
            entry_row(entry, deletion)
        });
        Column::with_children(rows).spacing(LIST_ROW_SPACING).into()
    };
    column![heading, form.map(form_card), list]
        .spacing(ITEM_GAP)
        .into()
}

fn deletion_of(
    state: &EasyHarvest,
    who: Person,
    entry: &ExtraVacation,
    button: DeleteButton,
) -> Deletion {
    let delete = Message::ExtraVacation(ExtraVacationMsg::Delete(who, entry.id));
    Deletion::new(
        state,
        who,
        ListEntry::ExtraVacation(entry.id),
        button,
        delete,
    )
}

fn entry_row(entry: &ExtraVacation, deletion: Option<Deletion>) -> Element<'_, Message> {
    let days = format!("{} days", signed(entry.days, Decimals::Two));
    let days = amount(days, balance_color(entry.days, Decimals::Two)).width(DAYS_WIDTH);
    let note = body(&entry.note)
        .wrapping(Wrapping::WordOrGlyph)
        .width(Length::Fill);
    let row = row![days, note, deletion.as_ref().map(Deletion::button)]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center);
    let row = match deletion {
        Some(deletion) => deletion.over(row, SURFACE_RAISED),
        None => row.into(),
    };
    low_row(row).into()
}

fn form_card(form: &ExtraVacationForm) -> Element<'_, Message> {
    let save = || Message::ExtraVacation(ExtraVacationMsg::Save);
    let input = |example, value, typed: fn(String) -> ExtraVacationMsg| {
        input(example, value)
            .on_input(move |v| Message::ExtraVacation(typed(v)))
            .on_submit(save())
    };
    let days_of = format!("Days in {} (negative to take away)", form.year_input);
    let form = column![
        field_label(days_of),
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
        form.error.as_ref().map(error_line),
        form_buttons(
            primary_btn("Add days").on_press(save()),
            outline_btn("Cancel", Ground::Card)
                .on_press(Message::ExtraVacation(ExtraVacationMsg::Cancel)),
        ),
    ];
    card(form.spacing(ITEM_GAP)).into()
}

/// The part of a member's card: the entries of every year, the newest first. `None` while the
/// history cannot be used; the card says so above.
pub(super) fn member_section(state: &EasyHarvest, id: i64) -> Option<Element<'_, Message>> {
    let who = Person::Member(id);
    let years = state.extra_vacation(who)?.years.iter().rev();
    let rows: Vec<_> = years
        .flat_map(|(&year, entries)| entries.iter().map(move |entry| (year, entry)))
        .map(|(year, entry)| member_row(state, who, year, entry))
        .collect();
    let list: Element<Message> = if rows.is_empty() {
        caption("No extra vacation days.").into()
    } else {
        Column::with_children(rows).spacing(LIST_ROW_SPACING).into()
    };
    let new_entry = match state.extra_vacation_form(who) {
        Some(form) => member_form(form),
        None => at_the_end(
            card_btn_sm("+ Add days").on_press(Message::ExtraVacation(ExtraVacationMsg::Open(who))),
        ),
    };
    let section = column![caption("Extra vacation days"), list, new_entry].spacing(8);
    Some(section.into())
}

fn member_row<'a>(
    state: &EasyHarvest,
    who: Person,
    year: i32,
    entry: &'a ExtraVacation,
) -> Element<'a, Message> {
    let days = text(format!("{} days", signed(entry.days, Decimals::Two)))
        .font(FONT_MEDIUM)
        .size(12)
        .color(balance_color(entry.days, Decimals::Two));
    let note = caption(&entry.note)
        .wrapping(Wrapping::WordOrGlyph)
        .width(Length::Fill);
    let deletion = deletion_of(state, who, entry, DeleteButton::Chip);
    let row = row![caption(year), days, note, deletion.button()]
        .spacing(8)
        .align_y(Alignment::Center);
    deletion.over(row, SURFACE)
}

fn member_form(form: &ExtraVacationForm) -> Element<'_, Message> {
    let field = |label, example, value, typed: fn(String) -> ExtraVacationMsg| {
        let input = text_input(example, value)
            .on_input(move |v| Message::ExtraVacation(typed(v)))
            .on_submit(Message::ExtraVacation(ExtraVacationMsg::Save))
            .style(input_style)
            .size(13)
            .line_height(CONTROL_LINE)
            .padding([6, 10]);
        column![field_label(label), input].spacing(4)
    };
    let year = field("Year", "", &form.year_input, ExtraVacationMsg::YearChanged);
    let days = field(
        "Days (negative to take away)",
        "e.g. 5 or -2.5",
        &form.days_input,
        ExtraVacationMsg::DaysChanged,
    );
    let note = field(
        "Note",
        "e.g. service anniversary",
        &form.note_input,
        ExtraVacationMsg::NoteChanged,
    );
    let error = form.error.as_deref().map(|e| caption(e).color(DANGER));
    column![
        row![year.width(70), days.width(180), note].spacing(8),
        error,
        at_the_end(
            row![
                card_btn_sm("Cancel").on_press(Message::ExtraVacation(ExtraVacationMsg::Cancel)),
                card_btn_sm("Save").on_press(Message::ExtraVacation(ExtraVacationMsg::Save)),
            ]
            .spacing(8)
        ),
    ]
    .spacing(8)
    .into()
}
