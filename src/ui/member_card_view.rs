//! The card of a team member in the settings: pensum, first work day, carryovers, overtime
//! adjustments and extra vacation days.

use easy_harvest_core::show::{Decimals, signed};
use iced::widget::{Row, Space, column, container, row};
use iced::{Alignment, Element, Length};

use super::amount::balance_color;
use super::carryover_view::{carried_vacation_color, empty_years_note};
use super::delete_question::{DeleteButton, Deletion};
use super::kit::{
    Ground, caption, error_line, field_label, inner_card, input, outline_btn, section_heading,
};
use super::theme::{ITEM_GAP, LIST_ROW_SPACING, SMALL_GAP, SURFACE, WARNING};
use super::{extra_vacation_view, pensum_view};
use crate::app::{
    AdjustmentMsg, EasyHarvest, ListEntry, Message, OvertimeAdjustmentForm, Person, TeamMsg,
};
use easy_harvest_core::state::team::TeamMember;
use easy_harvest_core::time::Date;

/// The card of `member`.
pub(super) fn member_card<'a>(
    state: &'a EasyHarvest,
    member: &'a TeamMember,
) -> Element<'a, Message> {
    let id = member.harvest_user_id;
    let year = state.now.date().year();

    let recalc_btn = outline_btn("↺ Recalculate All", Ground::Card)
        .on_press(Message::Team(TeamMsg::CarryoverReset(id)));

    let new_adjustment = match state.adjustment_forms.get(&Person::Member(id)) {
        Some(form) => member_adjustment_form(form, id),
        None => at_the_end(
            outline_btn("+ Add Adjustment", Ground::Card)
                .on_press(Message::Adjustment(Person::Member(id), AdjustmentMsg::Open)),
        ),
    };

    // While a figure of this year is carried without a start day, only a year that cannot be
    // calculated asks for the day: 1 January would remove the figure.
    let about_start = if state.misses_start(id) {
        Some(caption("No start day: nothing is carried over for this person. Enter the day they started, or 1 January of this year.").color(WARNING))
    } else if let Some(into) = state.waits_for_start(id) {
        let text = format!(
            "No start day: the carryover into {into} cannot be calculated. Enter the day they started."
        );
        Some(caption(text).color(WARNING))
    } else {
        member.first_work_day.map(|_| {
            caption(
                "The day they started, or 1 January of the year from which the app shall count.",
            )
        })
    };
    // The notes come and go: in one part with the carryovers, so that the fields below keep their
    // places.
    let carryovers = column![
        about_start,
        caption("Carryover"),
        pensum_view::carryover_note(state, Person::Member(id)),
        empty_years_note(state, Person::Member(id)),
        member_carryover_list(state, member),
    ]
    .spacing(ITEM_GAP);
    let body = column![
        member_header(state, member),
        pensum_view::pensum_section(state, Person::Member(id)),
        member_first_work_day_row(state, member, id),
        carryovers,
        at_the_end(recalc_btn),
        caption(format!("Manual overtime adjustments ({year})")),
        member_adjustment_list(state, member, year),
        new_adjustment,
        extra_vacation_view::member_section(state, id),
    ]
    .spacing(ITEM_GAP);

    // With a margin of 12 the longest row of the pensum does not fit into the smallest window.
    inner_card(body).padding(10).into()
}

/// `buttons` at the right side of the card.
pub(super) fn at_the_end<'a>(buttons: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![Space::new().width(Length::Fill), buttons.into()].into()
}

/// The name row with the remove button, and the question before the member is removed.
fn member_header<'a>(state: &EasyHarvest, member: &'a TeamMember) -> Element<'a, Message> {
    let id = member.harvest_user_id;
    let who = Person::Member(id);
    let deletion = Deletion::new(
        state,
        who,
        ListEntry::Member,
        DeleteButton::Chip,
        Message::Team(TeamMsg::RemoveMember(id)),
    );
    let name = &member.display_name;
    let row = row![
        section_heading(format!("{name}  ·  #{id}")).width(Length::Fill),
        deletion.button(),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center);
    let question = state
        .is_asking_to_delete(who, ListEntry::Member)
        .then(|| format!("Remove {name} and everything entered for them?"));
    column![deletion.over(row, SURFACE), question.map(error_line),]
        .spacing(SMALL_GAP)
        .into()
}

/// The first-work-day input row.
fn member_first_work_day_row<'a>(
    state: &'a EasyHarvest,
    member: &'a TeamMember,
    id: i64,
) -> Row<'a, Message> {
    let fwd_display = state
        .team
        .first_work_day_inputs
        .get(&id)
        .cloned()
        .unwrap_or_else(|| member.first_work_day.map_or_default(Date::swiss));
    let save = || Message::Team(TeamMsg::FirstWorkDaySave(id));
    row![
        field_label("Counts from"),
        input("DD.MM.YYYY", &fwd_display)
            .on_input(move |v| Message::Team(TeamMsg::FirstWorkDayInputChanged(id, v)))
            .on_submit(save())
            .width(Length::Fixed(120.0)),
        Space::new().width(Length::Fill),
        outline_btn("Save", Ground::Card).on_press(save()),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center)
}

/// The carryover rows, or a hint when there are none.
fn member_carryover_list<'a>(state: &EasyHarvest, member: &'a TeamMember) -> Element<'a, Message> {
    let id = member.harvest_user_id;
    let who = Person::Member(id);
    let carryover_rows: Vec<Element<Message>> = {
        let newest_first = member.carryover.iter().rev();
        newest_first
            .map(|(&year, c)| {
                let values = row![
                    field_label(format!("{} vac", state.carried_vacation_text(who, year, c)))
                        .color(carried_vacation_color(state, who, year, c)),
                    field_label(format!("{}h OT", signed(c.overtime_hours, Decimals::Two)))
                        .color(balance_color(c.overtime_hours, Decimals::Two)),
                ]
                .spacing(ITEM_GAP)
                .wrap();
                let deletion = Deletion::new(
                    state,
                    who,
                    ListEntry::Carryover(year),
                    DeleteButton::Chip,
                    Message::Team(TeamMsg::CarryoverDelete(id, year)),
                );
                let row = row![
                    caption(format!("{} → {}", year - 1, year)),
                    container(values).width(Length::Fill),
                    deletion.button(),
                ]
                .spacing(ITEM_GAP)
                .align_y(Alignment::Center);
                deletion.over(row, SURFACE)
            })
            .collect()
    };

    if carryover_rows.is_empty() {
        caption("No carryover entries yet.").into()
    } else {
        column(carryover_rows).spacing(LIST_ROW_SPACING).into()
    }
}

/// The manual overtime adjustments of the year, or a hint when there are none.
fn member_adjustment_list<'a>(
    state: &EasyHarvest,
    member: &'a TeamMember,
    year: i32,
) -> Element<'a, Message> {
    let id = member.harvest_user_id;
    let adjustments = member.overtime_adjustments.adjustments_for(year);
    let adj_rows: Vec<Element<Message>> = adjustments
        .iter()
        .map(|a| {
            let date = Date::parse_iso(&a.date).map_or_else(|| a.date.clone(), Date::swiss);
            let deletion = Deletion::new(
                state,
                Person::Member(id),
                ListEntry::Adjustment(a.id),
                DeleteButton::Chip,
                Message::Adjustment(Person::Member(id), AdjustmentMsg::Delete(a.id)),
            );
            let row = row![
                caption(date),
                field_label(format!("{}h", signed(a.hours, Decimals::Two)))
                    .color(balance_color(a.hours, Decimals::Two)),
                caption(&a.reason).width(Length::Fill),
                deletion.button(),
            ]
            .spacing(ITEM_GAP)
            .align_y(Alignment::Center);
            deletion.over(row, SURFACE)
        })
        .collect();

    if adj_rows.is_empty() {
        caption("No manual adjustments.").into()
    } else {
        column(adj_rows).spacing(LIST_ROW_SPACING).into()
    }
}

/// The inline add-adjustment form with its error line.
fn member_adjustment_form(form: &OvertimeAdjustmentForm, id: i64) -> Element<'_, Message> {
    let err = form.error.as_ref().map(error_line);
    let save = || Message::Adjustment(Person::Member(id), AdjustmentMsg::Save);
    column![
        row![
            input("DD.MM.YYYY", &form.date_input)
                .on_input(move |v| Message::Adjustment(
                    Person::Member(id),
                    AdjustmentMsg::DateChanged(v)
                ))
                .on_submit(save())
                .padding([6, 10])
                .width(Length::FillPortion(1)),
            input("Hours (+/-)", &form.hours_input)
                .on_input(move |v| Message::Adjustment(
                    Person::Member(id),
                    AdjustmentMsg::HoursChanged(v)
                ))
                .on_submit(save())
                .padding([6, 10])
                .width(Length::FillPortion(1)),
            input("Reason", &form.reason_input)
                .on_input(move |v| Message::Adjustment(
                    Person::Member(id),
                    AdjustmentMsg::ReasonChanged(v)
                ))
                .on_submit(save())
                .padding([6, 10])
                .width(Length::FillPortion(2)),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
        err,
        at_the_end(
            row![
                outline_btn("Cancel", Ground::Card).on_press(Message::Adjustment(
                    Person::Member(id),
                    AdjustmentMsg::Cancel
                )),
                outline_btn("Save", Ground::Card).on_press(save()),
            ]
            .spacing(ITEM_GAP)
        ),
    ]
    .spacing(ITEM_GAP)
    .into()
}
