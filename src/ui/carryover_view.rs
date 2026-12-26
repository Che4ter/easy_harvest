//! The carryover card in the settings: what each year started with, and the form for an official
//! figure or for what somebody brings along.

use easy_harvest_core::show::{Decimals, is_negative, signed};
use iced::widget::{Space, column, container, row};
use iced::{Alignment, Color, Element, Length};

use super::amount::balance_color;
use super::delete_question::{DeleteButton, Deletion};
use super::kit::{
    DELETE_CHIP_WIDTH, Ground, accent_chip_style, amount, caption, card, error_line, field_label,
    inner_row, input, muted, outline_btn, primary_btn, section_heading, small_btn,
};
use super::theme::{
    ACCENT, DANGER, FORM_FIELD_GAP, ITEM_GAP, LINE_GAP, LIST_ROW_SPACING, SECTION_GAP, SMALL_GAP,
    SURFACE, TEXT_MUTED, TEXT_PRIMARY, WARNING,
};
use crate::app::{
    CarryoverRow, EasyHarvest, ListEntry, Load, Message, Person, SettingsMsg, SetupMsg,
};

/// Enough for four digits and the padding.
const YEAR_WIDTH: f32 = 72.0;

/// Fits `2024 → 2025`: a year with a 1 is narrower, and the figures beside it start at the same
/// place.
const YEARS_WIDTH: f32 = 85.0;

/// Fits "Overtime", so that the figures are in one column on two lines too.
const LABEL_WIDTH: f32 = 52.0;

/// Fits `Vacation -10.00d (-82.00h)`, so that "Overtime" begins at the same place in each row;
/// longer figures take more.
const VACATION_WIDTH: f32 = 157.0;

/// Kept free in a row without the button, so that all are in one column.
const EDIT_WIDTH: f32 = 40.0;

pub(super) fn carryover_section(state: &EasyHarvest) -> Element<'_, Message> {
    let list = carryover_list(state, Person::Own, |row| carryover_row(state, row));
    let error = state.settings_form.carryover_error.as_ref();
    // The notes come and go: in one part with what is around them, so that the form keeps its
    // place.
    let above = column![
        caption(
            "What a year leaves goes into the next one. The app calculates it. \
             Do you have an official figure? Enter it here, then it counts.",
        ),
        empty_years_note(state, Person::Own),
        list,
    ]
    .spacing(SECTION_GAP);
    let content = column![
        section_heading("Carryover"),
        above,
        form(state),
        error.map(error_line),
        row![
            Space::new().width(Length::Fill),
            outline_btn("↺ Recalculate All", Ground::Card)
                .on_press(Message::Settings(SettingsMsg::CarryoverReset)),
        ],
    ];
    card(content.spacing(SECTION_GAP)).into()
}

/// Says that hours are missing in years without bookings; the user can count from the year after
/// them.
pub(crate) fn empty_years_note(
    state: &EasyHarvest,
    who: Person,
) -> Option<Element<'static, Message>> {
    let note = caption(state.empty_years_text(who)?).color(WARNING);
    let year = state.year_to_count_from().filter(|_| who == Person::Own);
    let count = year.map(|year| {
        outline_btn(format!("Count from {year}"), Ground::Card)
            .on_press(Message::Setup(SetupMsg::CountFrom(year)))
    });
    Some(column![note, count].spacing(ITEM_GAP).into())
}

/// What stands in the place of a balance until the earlier years are there.
pub(crate) const LOADING_YEARS: &str = "Loading earlier years…";

/// What stands there when they did not come. `refresh` asks for them again.
pub(crate) fn years_missing<'a>(refresh: Message, ground: Ground) -> Element<'a, Message> {
    row![
        muted("Earlier years are missing"),
        outline_btn("Refresh", ground).on_press(refresh),
    ]
    .spacing(ITEM_GAP)
    .align_y(Alignment::Center)
    .into()
}

/// The years of `who`, each as `show` draws it, or why there are none.
pub(super) fn carryover_list<'a>(
    state: &EasyHarvest,
    who: Person,
    show: impl Fn(&CarryoverRow) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let Some(rows) = state.carryover_rows(who) else {
        return caption(state.facts_notice_of(who).unwrap_or_default()).into();
    };
    if rows.is_empty() {
        return caption("No carryover entries yet.").into();
    }
    column(rows.iter().map(show))
        .spacing(LIST_ROW_SPACING)
        .into()
}

/// The vacation, as `vacation_text` writes its days, and the overtime of `row` for reading, each
/// with its colour: red for what is owed.
pub(super) fn carried_texts(
    row: &CarryoverRow,
    vacation_text: impl FnOnce(f64) -> String,
) -> [(String, Color); 2] {
    let without = |text: &str| [(text.to_owned(), TEXT_MUTED), (text.to_owned(), TEXT_MUTED)];
    let start = match &row.start {
        Load::Loaded(start) => start,
        Load::Loading | Load::LoadingYears => return without("…"),
        Load::NotLoaded | Load::YearsMissing | Load::NoEntry(_) => return without("not loaded"),
    };
    let vacation_color = if is_negative(start.vacation_days, Decimals::Two) {
        DANGER
    } else {
        TEXT_PRIMARY
    };
    let overtime = format!("{}h", signed(start.overtime_hours, Decimals::Two));
    [
        (vacation_text(start.vacation_days), vacation_color),
        (overtime, balance_color(start.overtime_hours, Decimals::Two)),
    ]
}

fn carryover_row<'a>(state: &EasyHarvest, row: &CarryoverRow) -> Element<'a, Message> {
    let year = row.year;
    // The year before leaves it, this one starts with it.
    let years = amount(format!("{} → {}", year - 1, year), ACCENT);
    let year_chip =
        container(column![years, Space::new().width(YEARS_WIDTH)].align_x(Alignment::Center))
            .style(|_| accent_chip_style(0.12, 0.30))
            .padding([4, 8]);

    let value = |label, content, color| {
        let content = field_label(content).color(color);
        row![caption(label).width(LABEL_WIDTH), content].spacing(SMALL_GAP)
    };
    let days = |days| state.vacation_text(Person::Own, days);
    let [(vacation, vacation_color), (overtime, color)] = carried_texts(row, days);
    // On two lines where they do not fit on one.
    let values = row![
        column![
            value("Vacation", vacation, vacation_color),
            Space::new().width(VACATION_WIDTH),
        ],
        value("Overtime", overtime, color),
    ]
    .spacing(ITEM_GAP)
    .wrap()
    .vertical_spacing(LINE_GAP);
    let typed = row.is_typed.then(|| caption("entered by you"));
    let edit = row.is_typed.then(|| {
        let edit = Message::Settings(SettingsMsg::CarryoverEdit(year));
        small_btn("Edit", TEXT_MUTED).on_press(edit)
    });
    let deletion = row.is_figure.then(|| {
        Deletion::new(
            state.delete_question(),
            Person::Own,
            ListEntry::Carryover(year),
            DeleteButton::Chip,
            Message::Settings(SettingsMsg::CarryoverDelete(year)),
        )
    });
    let delete = container(deletion.as_ref().map(Deletion::button)).width(DELETE_CHIP_WIDTH);
    let row = row![
        year_chip,
        Space::new().width(ITEM_GAP),
        column![values, typed].spacing(LINE_GAP).width(Length::Fill),
        Space::new().width(SMALL_GAP),
        container(edit).width(EDIT_WIDTH),
        Space::new().width(SMALL_GAP),
        delete,
    ]
    .align_y(Alignment::Center);
    let row = match deletion {
        Some(deletion) => deletion.over(row, SURFACE),
        None => row.into(),
    };
    inner_row(row).into()
}

fn form(state: &EasyHarvest) -> Element<'_, Message> {
    let form = &state.settings_form;
    let save = || Message::Settings(SettingsMsg::CarryoverSave);
    let field = |label, example, value, typed: fn(String) -> SettingsMsg| {
        let input = input(example, value)
            .on_input(move |v| Message::Settings(typed(v)))
            .on_submit(save());
        column![field_label(label), input].spacing(FORM_FIELD_GAP)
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
    .spacing(ITEM_GAP)
    .align_y(Alignment::End)
    .into()
}
