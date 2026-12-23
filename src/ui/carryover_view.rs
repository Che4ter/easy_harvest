//! The carryover card in the settings: what each year started with, and the form for an official
//! figure or for what somebody brings along.

use iced::widget::{Space, column, container, row, text, text_input};
use iced::{Alignment, Element, Length};

use super::delete_question::{DeleteButton, Deletion};
use super::settings_view::surface_style;
use super::{
    ACCENT, DANGER, Decimals, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING, SECTION_GAP, SURFACE,
    TEXT_MUTED, TEXT_PRIMARY, accent_chip_style, balance_color, caption, card_btn_sm, card_style,
    compact_ghost_btn, field_label, input_style, pensum_view, primary_btn, section_heading, signed,
};
use crate::app::{EasyHarvest, ListEntry, Message, Person, SettingsMsg};
use easy_harvest_core::holidays::YearCarryover;

/// Enough for four digits and the padding.
const YEAR_WIDTH: f32 = 72.0;

pub(super) fn carryover_section(state: &EasyHarvest) -> Element<'_, Message> {
    let newest_first = state.settings.carryover.iter().rev();
    let rows: Vec<Element<Message>> = newest_first
        .map(|(&year, entry)| carryover_row(state, year, entry))
        .collect();
    let list: Element<Message> = if rows.is_empty() {
        caption("No carryover entries yet.").into()
    } else {
        column(rows).spacing(LIST_ROW_SPACING).into()
    };
    let error = state.settings_form.carryover_error.as_deref();
    let error = error.map(|e| text(e).font(FONT_REGULAR).size(12).color(DANGER));
    let content = column![
        section_heading("Carryover"),
        caption(
            "What a year leaves goes into the next one. The app calculates it. \
             Do you have an official figure? Enter it here, then it counts.",
        ),
        pensum_view::carryover_note(state, Person::Own),
        list,
        form(state),
        error,
        row![
            Space::new().width(Length::Fill),
            card_btn_sm("↺ Recalculate All")
                .on_press(Message::Settings(SettingsMsg::CarryoverReset)),
        ],
    ];
    container(content.spacing(SECTION_GAP))
        .style(card_style)
        .padding(12)
        .width(Length::Fill)
        .into()
}

fn carryover_row<'a>(
    state: &EasyHarvest,
    year: i32,
    entry: &YearCarryover,
) -> Element<'a, Message> {
    let deletion = Deletion::new(
        state,
        Person::Own,
        ListEntry::Carryover(year),
        DeleteButton::Chip,
        Message::Settings(SettingsMsg::CarryoverDelete(year)),
    );
    // The year before leaves it, this one starts with it.
    let year_chip = container(
        text(format!("{} → {}", year - 1, year))
            .font(FONT_SEMIBOLD)
            .size(13)
            .color(ACCENT),
    )
    .style(|_| accent_chip_style(0.12, 0.30))
    .padding([4, 10]);

    let line = container(Space::new().width(1).height(12))
        .style(|_| container::Style::default().background(TEXT_MUTED));
    let value = |content, color| text(content).font(FONT_SEMIBOLD).size(12).color(color);
    let vacation = state.carried_vacation_text(Person::Own, year, entry);
    let overtime = format!("{}h", signed(entry.overtime_hours, Decimals::One));
    let values = row![
        caption("Vacation"),
        Space::new().width(4),
        value(vacation, TEXT_PRIMARY),
        Space::new().width(10),
        line,
        Space::new().width(10),
        caption("Overtime"),
        Space::new().width(4),
        value(overtime, balance_color(entry.overtime_hours, Decimals::One)),
    ]
    .align_y(Alignment::Center);
    // Below the values: beside them there is no room in a narrow window.
    let typed = entry.is_user_defined.then(|| {
        // The days are not known while the history cannot be used.
        let edit = Message::Settings(SettingsMsg::CarryoverEdit(year));
        let edit = state.has_usable_history().then_some(edit);
        row![
            caption("entered by you"),
            Space::new().width(Length::Fill),
            compact_ghost_btn("Edit", TEXT_MUTED).on_press_maybe(edit),
        ]
        .align_y(Alignment::Center)
    });
    let row = row![
        year_chip,
        Space::new().width(12),
        column![values, typed].width(Length::Fill),
        deletion.button(),
    ]
    .align_y(Alignment::Center);
    container(deletion.over(row, SURFACE))
        .style(|_| surface_style())
        .padding([8, 10])
        .width(Length::Fill)
        .into()
}

fn form(state: &EasyHarvest) -> Element<'_, Message> {
    let form = &state.settings_form;
    let save = || Message::Settings(SettingsMsg::CarryoverSave);
    let field = |label, example, value, typed: fn(String) -> SettingsMsg| {
        let input = text_input(example, value)
            .on_input(move |v| Message::Settings(typed(v)))
            .on_submit(save())
            .style(input_style)
            .size(13)
            .padding([8, 10]);
        column![field_label(label), input].spacing(4)
    };
    row![
        field(
            "Year",
            "",
            &form.carryover_year_input,
            SettingsMsg::CarryoverYearChanged
        )
        .width(YEAR_WIDTH),
        field(
            "Vacation days",
            "e.g. 3",
            &form.carryover_holiday_input,
            SettingsMsg::CarryoverHolidayChanged
        ),
        field(
            "Overtime (hours)",
            "e.g. 12.5 or -4.5",
            &form.carryover_overtime_input,
            SettingsMsg::CarryoverOvertimeChanged
        ),
        primary_btn("Save").on_press(save()),
    ]
    .spacing(8)
    .align_y(Alignment::End)
    .into()
}
