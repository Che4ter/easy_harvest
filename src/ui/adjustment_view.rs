//! The manual overtime adjustments with the form for a new one: those of a year on the Overtime
//! page, and those of this year on the card of a member. Each has its own look.

use easy_harvest_core::show::{Decimals, signed};
use iced::alignment::Horizontal;
use iced::widget::{Button, Space, TextInput, column, container, row};
use iced::{Alignment, Color, Element, Length};

use super::amount::balance_color;
use super::delete_question::{DeleteButton, Deletion};
use super::kit::{
    Ground, amount, body, caption, card, error_line, field_label, form_buttons, input, low_row,
    muted, outline_btn, primary_btn, section_heading,
};
use super::member_card_view::at_the_end;
use super::theme::{ITEM_GAP, LIST_ROW_SPACING, SURFACE, SURFACE_RAISED};
use crate::app::{
    AdjustmentList, AdjustmentMsg, ListEntry, Message, OvertimeAdjustmentForm, Person,
};
use easy_harvest_core::state::overtime_adjustments::OvertimeAdjustment;
use easy_harvest_core::time::Date;

/// The part of the Overtime page. Those of a viewed member are changed on their card, whose form
/// or question can be open meanwhile.
pub(super) fn year_section(list: AdjustmentList<'_>) -> Element<'_, Message> {
    let is_own = list.who == Person::Own;
    let form = list.form.filter(|_| is_own);
    // "Cancel" is in the form: here the second click of a double click would close it again.
    let may_open = is_own && form.is_none();
    let heading = row![
        section_heading("Adjustments"),
        Space::new().width(Length::Fill),
        may_open.then(|| open_btn(list.who, Ground::Page)),
    ]
    .align_y(Alignment::Center);
    let entries: Element<Message> = if list.entries.is_empty() {
        muted("No adjustments for this year.").into()
    } else {
        let rows = list.entries.iter().map(|entry| year_row(list, entry));
        column(rows).spacing(LIST_ROW_SPACING).into()
    };
    let form = form.map(|form| form_card(list.who, form));
    let section = column![heading, form, entries].spacing(ITEM_GAP);
    container(section).width(Length::Fill).into()
}

/// The title, the list and the form or its button, one below the other on the card of a member. In
/// a column of their own they would be rounded to other pixels than the rest of the card.
pub(super) fn member_section(list: AdjustmentList<'_>) -> [Element<'_, Message>; 3] {
    let entries: Element<Message> = if list.entries.is_empty() {
        caption("No manual adjustments.").into()
    } else {
        let rows = list.entries.iter().map(|entry| member_row(list, entry));
        column(rows).spacing(LIST_ROW_SPACING).into()
    };
    let new_entry = match list.form {
        Some(form) => member_form(list.who, form),
        None => at_the_end(open_btn(list.who, Ground::Card)),
    };
    let title = caption(format!("Manual overtime adjustments ({})", list.year));
    [title.into(), entries, new_entry]
}

fn open_btn<'a>(who: Person, ground: Ground) -> Button<'a, Message> {
    let open = Message::Adjustment(who, AdjustmentMsg::Open);
    outline_btn("+ Add Adjustment", ground).on_press(open)
}

/// The date and the hours of a row, and the colour of the hours.
fn figures_of(entry: &OvertimeAdjustment) -> (String, String, Color) {
    let date = Date::parse_iso(&entry.date).map_or_else(|| entry.date.clone(), Date::swiss);
    let hours = format!("{}h", signed(entry.hours, Decimals::Two));
    (date, hours, balance_color(entry.hours, Decimals::Two))
}

fn deletion_of(list: AdjustmentList<'_>, id: u64, button: DeleteButton) -> Deletion {
    let delete = Message::Adjustment(list.who, AdjustmentMsg::Delete(id));
    let entry = ListEntry::Adjustment(id);
    Deletion::new(list.question, list.who, entry, button, delete)
}

fn year_row<'a>(list: AdjustmentList<'a>, entry: &'a OvertimeAdjustment) -> Element<'a, Message> {
    let (date, hours, color) = figures_of(entry);
    let deletion =
        (list.who == Person::Own).then(|| deletion_of(list, entry.id, DeleteButton::Card));
    let delete = deletion.as_ref().map_or_else(
        || outline_btn("Delete", Ground::Card).into(),
        Deletion::button,
    );
    let row = row![
        muted(date).width(90),
        amount(hours, color).width(80).align_x(Horizontal::Right),
        body(&entry.reason).width(Length::Fill),
        delete,
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center);
    low_row(match deletion {
        Some(deletion) => deletion.over(row, SURFACE_RAISED),
        None => row.into(),
    })
    .into()
}

fn member_row<'a>(list: AdjustmentList<'a>, entry: &'a OvertimeAdjustment) -> Element<'a, Message> {
    let (date, hours, color) = figures_of(entry);
    let deletion = deletion_of(list, entry.id, DeleteButton::Chip);
    let row = row![
        caption(date),
        field_label(hours).color(color),
        caption(&entry.reason).width(Length::Fill),
        deletion.button(),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center);
    deletion.over(row, SURFACE)
}

/// A field of either form. Enter saves.
fn field<'a>(
    who: Person,
    example: &str,
    value: &str,
    typed: fn(String) -> AdjustmentMsg,
) -> TextInput<'a, Message> {
    input(example, value)
        .on_input(move |v| Message::Adjustment(who, typed(v)))
        .on_submit(Message::Adjustment(who, AdjustmentMsg::Save))
}

fn form_card(who: Person, form: &OvertimeAdjustmentForm) -> Element<'_, Message> {
    let (date, hours, reason) = (&form.date_input, &form.hours_input, &form.reason_input);
    let send = |msg| Message::Adjustment(who, msg);
    card(
        column![
            field_label("Date (DD.MM.YYYY)"),
            field(who, "DD.MM.YYYY", date, AdjustmentMsg::DateChanged),
            field_label("Hours (negative to subtract)"),
            field(who, "e.g. -8 or 4.5", hours, AdjustmentMsg::HoursChanged),
            field_label("Reason"),
            field(
                who,
                "e.g. Hours payout",
                reason,
                AdjustmentMsg::ReasonChanged
            ),
            form.error.as_ref().map(error_line),
            form_buttons(
                primary_btn("Add Adjustment").on_press(send(AdjustmentMsg::Save)),
                outline_btn("Cancel", Ground::Card).on_press(send(AdjustmentMsg::Cancel)),
            ),
        ]
        .spacing(ITEM_GAP),
    )
    .into()
}

fn member_form(who: Person, form: &OvertimeAdjustmentForm) -> Element<'_, Message> {
    let (date, hours, reason) = (&form.date_input, &form.hours_input, &form.reason_input);
    let send =
        |label, msg| outline_btn(label, Ground::Card).on_press(Message::Adjustment(who, msg));
    column![
        row![
            field(who, "DD.MM.YYYY", date, AdjustmentMsg::DateChanged)
                .padding([6, 10])
                .width(Length::FillPortion(1)),
            field(who, "Hours (+/-)", hours, AdjustmentMsg::HoursChanged)
                .padding([6, 10])
                .width(Length::FillPortion(1)),
            field(who, "Reason", reason, AdjustmentMsg::ReasonChanged)
                .padding([6, 10])
                .width(Length::FillPortion(2)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        form.error.as_ref().map(error_line),
        at_the_end(
            row![
                send("Cancel", AdjustmentMsg::Cancel),
                send("Save", AdjustmentMsg::Save),
            ]
            .spacing(ITEM_GAP)
        ),
    ]
    .spacing(ITEM_GAP)
    .into()
}
