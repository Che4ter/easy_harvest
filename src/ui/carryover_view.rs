//! The carryover card in the settings: what each year started with, and the form for an official
//! figure or for what somebody brings along.

use easy_harvest_core::show::{Decimals, is_negative, signed};
use iced::widget::{Space, button, column, container, row, text, text_input};
use iced::{Alignment, Color, Element, Length};

use super::delete_question::{DeleteButton, Deletion};
use super::settings_view::surface_style;
use super::{
    ACCENT, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING, SECTION_GAP,
    SURFACE, TEXT_MUTED, TEXT_PRIMARY, WARNING, accent_chip_style, balance_color, caption,
    card_btn_sm, card_style, field_label, ghost_btn_style, input_style, pensum_view, primary_btn,
    section_heading,
};
use crate::app::{EasyHarvest, ListEntry, Message, Person, SettingsMsg, SetupMsg};
use easy_harvest_core::holidays::YearCarryover;

/// Enough for four digits and the padding.
const YEAR_WIDTH: f32 = 72.0;

/// Fits `2024 → 2025`: a year with a 1 is narrower, and the figures beside it start at the same
/// place.
const YEARS_WIDTH: f32 = 85.0;

/// Fits "Overtime", so that the figures are in one column on two lines too.
const LABEL_WIDTH: f32 = 52.0;

/// Fits `Vacation -12.50d (-102.5h)`, so that "Overtime" begins at the same place in each row;
/// longer figures take more.
const VACATION_WIDTH: f32 = 156.0;

/// Kept free in a row without the button, so that all are in one column.
const EDIT_WIDTH: f32 = 40.0;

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
    // The notes come and go: in one part with what is around them, so that the form keeps its
    // place.
    let above = column![
        caption(
            "What a year leaves goes into the next one. The app calculates it. \
             Do you have an official figure? Enter it here, then it counts.",
        ),
        pensum_view::carryover_note(state, Person::Own),
        empty_years_note(state, Person::Own),
        list,
    ]
    .spacing(SECTION_GAP);
    let content = column![
        section_heading("Carryover"),
        above,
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

/// Says that hours are missing in years without bookings; the user can count from the year after
/// them.
pub(super) fn empty_years_note(
    state: &EasyHarvest,
    who: Person,
) -> Option<Element<'static, Message>> {
    let note = text(state.empty_years_text(who)?);
    let note = note.font(FONT_REGULAR).size(12).color(WARNING);
    let year = state.year_to_count_from().filter(|_| who == Person::Own);
    let count = year.map(|year| {
        card_btn_sm(format!("Count from {year}"))
            .on_press(Message::Setup(SetupMsg::CountFrom(year)))
    });
    Some(column![note, count].spacing(8).into())
}

/// Red for vacation days that are owed.
pub(super) fn carried_vacation_color(
    state: &EasyHarvest,
    who: Person,
    year: i32,
    entry: &YearCarryover,
) -> Color {
    let days = state.carried_vacation(who, year, entry);
    if is_negative(days.unwrap_or(entry.holiday_hours), Decimals::Two) {
        DANGER
    } else {
        TEXT_PRIMARY
    }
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
    let years = text(format!("{} → {}", year - 1, year))
        .font(FONT_SEMIBOLD)
        .size(13)
        .color(ACCENT);
    let year_chip =
        container(column![years, Space::new().width(YEARS_WIDTH)].align_x(Alignment::Center))
            .style(|_| accent_chip_style(0.12, 0.30))
            .padding([4, 8]);

    let value = |label, content, color| {
        let content = text(content).font(FONT_SEMIBOLD).size(12).color(color);
        row![caption(label).width(LABEL_WIDTH), content].spacing(3)
    };
    let vacation = state.carried_vacation_text(Person::Own, year, entry);
    let overtime = format!("{}h", signed(entry.overtime_hours, Decimals::Two));
    let color = balance_color(entry.overtime_hours, Decimals::Two);
    let vacation_color = carried_vacation_color(state, Person::Own, year, entry);
    // On two lines where they do not fit on one.
    let values = row![
        column![
            value("Vacation", vacation, vacation_color),
            Space::new().width(VACATION_WIDTH),
        ],
        value("Overtime", overtime, color),
    ]
    .spacing(7)
    .wrap()
    .vertical_spacing(2);
    let typed = entry.is_user_defined.then(|| caption("entered by you"));
    let edit = entry.is_user_defined.then(|| {
        // The days are not known while the history cannot be used.
        let edit = Message::Settings(SettingsMsg::CarryoverEdit(year));
        edit_btn(state.has_usable_history().then_some(edit))
    });
    let row = row![
        year_chip,
        Space::new().width(8),
        column![values, typed].spacing(2).width(Length::Fill),
        Space::new().width(4),
        container(edit).width(EDIT_WIDTH),
        Space::new().width(4),
        deletion.button(),
    ]
    .align_y(Alignment::Center);
    container(deletion.over(row, SURFACE))
        .style(|_| surface_style())
        .padding([8, 10])
        .width(Length::Fill)
        .into()
}

/// "Edit" in the size of the "×" beside it.
fn edit_btn(edit: Option<Message>) -> button::Button<'static, Message> {
    button(text("Edit").font(FONT_MEDIUM).size(13).color(TEXT_MUTED))
        .style(ghost_btn_style)
        .padding([2, 7])
        .on_press_maybe(edit)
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
