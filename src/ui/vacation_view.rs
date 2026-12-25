use easy_harvest_core::show::{Decimals, is_nothing, month_abbr, unsigned};
use iced::alignment::Horizontal;
use iced::widget::{Row, Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Color, Element, Length};

use super::delete_question::{DeleteButton, Deletion};
use super::{
    ACCENT, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING, PAGE_PADDING_END,
    SECTION_GAP, SUCCESS, SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY, caption, card_btn_sm,
    input_style, list_row_style, nav_arrow_btn, primary_btn, refresh_btn, stat_chip,
    toggle_active_style, toggle_inactive_style,
};
use crate::app::{
    EasyHarvest, ListEntry, Message, Page, Person, VacationForm, VacationMsg, VacationSummary,
};
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::pensum::WorkHours;
use easy_harvest_core::time::Date;

const PLANNED_COLOR: Color = Color {
    r: 0.42,
    g: 0.71,
    b: 0.98,
    a: 1.0,
};

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.vacation.year;

    let impersonating = state.impersonating.is_some();
    let task_ids = state
        .vacation_tasks(state.shown_person())
        .unwrap_or_default();
    let year_row = year_nav_row(state, !impersonating && !task_ids.is_empty());

    if task_ids.is_empty() {
        let notice = if impersonating {
            "No vacation task is known for this person."
        } else {
            "The app does not know yet on which task you book vacation in Harvest."
        };
        let choose = primary_btn("Choose the vacation task")
            .on_press(Message::Vacation(VacationMsg::ChooseTask));
        return year_row_notice(year_row, notice, (!impersonating).then_some(choose));
    }

    if let Some(notice) = state.history_notice() {
        return year_row_notice(year_row, notice, None);
    }

    if state.is_loading(&Page::Vacation) {
        return year_row_notice(year_row, "Loading…", None);
    }

    let today = state.now.date();
    let hours = state.work_hours(state.shown_person());
    // Days that are not booked have no date: their hours are those of today.
    let daily_hours = hours.daily_hours(today);

    // Filter and sort vacation entries for this year
    let mut vac_entries: Vec<&TimeEntry> = state
        .vacation
        .entries
        .iter()
        .filter(|e| task_ids.contains(&e.task.id))
        .collect();
    vac_entries.sort_by(|a, b| a.spent_date.cmp(&b.spent_date));

    let is_loaded = state.vacation.is_loaded || !state.vacation.entries.is_empty();
    let summary = state.vacation.summary.as_ref().filter(|_| is_loaded);
    let (figures, entries) = if let Some(summary) = summary {
        let figures = column![
            summary_row(summary, daily_hours),
            caption(entitlement_text(year, summary, daily_hours)),
        ];
        let entries = entries_list(state, &vac_entries, &hours);
        (figures.spacing(SECTION_GAP), Some(entries))
    } else {
        (column![muted_line("Not loaded.")], None)
    };

    // Add form
    let form_el: Element<Message> = match &state.vacation.form {
        Some(form) => vacation_form_view(form, state),
        None => Space::new().into(),
    };

    // Parts that come with an answer are grouped, so that the fields of both forms keep their
    // places.
    let note = super::pensum_view::carryover_note(state, state.shown_person());
    let figures = column![note, figures].spacing(SECTION_GAP);
    let own_days = column![figures, form_el, entries].spacing(SECTION_GAP);

    scrollable(
        column![
            year_row,
            own_days,
            super::extra_vacation_view::year_section(state, year),
        ]
        .spacing(SECTION_GAP)
        .padding(PAGE_PADDING_END),
    )
    .height(Length::Fill)
    .into()
}

/// Year navigation row: previous/next year, refresh, and the add button if vacation can be booked.
fn year_nav_row(state: &EasyHarvest, can_book: bool) -> Row<'_, Message> {
    let year = state.vacation.year;

    // "Cancel" is in the form: here the second click of a double click would close it again.
    // "Refresh" does not move into this place either.
    let add = (can_book && state.vacation.form.is_none()).then(|| {
        let add = primary_btn("+ Add").on_press(Message::Vacation(VacationMsg::ShowForm));
        row![add, Space::new().width(8)]
    });

    row![
        nav_arrow_btn("‹").on_press(Message::Vacation(VacationMsg::YearPrev)),
        Space::new().width(10).height(10),
        text(year.to_string())
            .font(FONT_SEMIBOLD)
            .size(18)
            .color(TEXT_PRIMARY),
        Space::new().width(10).height(10),
        nav_arrow_btn("›").on_press(Message::Vacation(VacationMsg::YearNext)),
        Space::new().width(Length::Fill),
        add,
        refresh_btn("↻  Refresh").on_press_maybe(if state.is_loading(&Page::Vacation) {
            None
        } else {
            Some(Message::Vacation(VacationMsg::Refresh))
        }),
    ]
    .align_y(Alignment::Center)
}

/// What there is to say in the place of the figures.
fn muted_line(line: &str) -> text::Text<'_> {
    text(line).font(FONT_REGULAR).size(13).color(TEXT_MUTED)
}

/// Page showing only the year row, one muted line of text and the button that helps.
fn year_row_notice<'a>(
    year_row: Row<'a, Message>,
    notice: &'a str,
    help: Option<button::Button<'a, Message>>,
) -> Element<'a, Message> {
    scrollable(
        column![year_row, muted_line(notice), help,]
            .spacing(SECTION_GAP)
            .padding(PAGE_PADDING_END),
    )
    .height(Length::Fill)
    .into()
}

/// Used / planned / remaining stat chips in days: the first two with the hours of their entries,
/// what remains with `daily_hours` per day.
fn summary_row(summary: &VacationSummary, daily_hours: f64) -> Row<'static, Message> {
    let days_remaining = summary.days_remaining;
    let rem_color = if days_remaining <= 5.0 {
        DANGER
    } else {
        SUCCESS
    };

    row![
        stat_chip(
            "Used",
            format!("{:.2}", summary.used_days),
            format!("({:.2}h)", summary.used_hours),
            ACCENT
        ),
        Space::new().width(8).height(8),
        stat_chip(
            "Planned",
            format!("{:.2}", summary.booked_days),
            format!("({:.2}h)", summary.booked_hours),
            PLANNED_COLOR
        ),
        Space::new().width(8).height(8),
        stat_chip(
            "Remaining",
            unsigned(days_remaining, Decimals::Two),
            format!(
                "({}h)",
                unsigned(days_remaining * daily_hours, Decimals::Two)
            ),
            rem_color
        ),
    ]
}

/// Caption under the summary: total entitlement, with the extra days and the carryover split out
/// when there are any.
fn entitlement_text(year: i32, summary: &VacationSummary, daily_hours: f64) -> String {
    let (total_days, extra_days, carryover_days) = (
        summary.total_days,
        summary.extra_days,
        summary.carryover_days,
    );
    let total = unsigned(total_days, Decimals::Two);
    let total_hours = unsigned(total_days * daily_hours, Decimals::Two);
    let sign = |days: f64| if days > 0.0 { "+" } else { "-" };
    let extra = if is_nothing(extra_days, Decimals::Two) {
        String::new()
    } else {
        format!(" {} {:.2}d extra", sign(extra_days), extra_days.abs())
    };
    let carried = if is_nothing(carryover_days, Decimals::Two) {
        String::new()
    } else {
        format!(
            " {} {:.2}d ({:.2}h) carried over from {}",
            sign(carryover_days),
            carryover_days.abs(),
            carryover_days.abs() * daily_hours,
            year - 1,
        )
    };
    if extra.is_empty() && carried.is_empty() {
        return format!("{total} days total entitlement  ({total_hours}h)");
    }
    let base = unsigned(total_days - carryover_days - extra_days, Decimals::Two);
    // Joined by spaces at which no line breaks.
    let total = format!("= {total} days  ({total_hours}h)").replace(' ', "\u{a0}");
    format!("{base}d base{extra}{carried} {total}")
}

/// The year's vacation entries as rows, or a hint when there are none.
fn entries_list<'a>(
    state: &EasyHarvest,
    vac_entries: &[&'a TimeEntry],
    hours: &WorkHours,
) -> Element<'a, Message> {
    if vac_entries.is_empty() {
        text("No vacation entries for this year.")
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .into()
    } else {
        let today = state.now.date();
        let rows: Vec<Element<Message>> = vac_entries
            .iter()
            .map(|e| {
                let date = Date::parse_iso(&e.spent_date).unwrap_or(today);
                let days = hours.days(e.hours, date);
                vacation_row(state, e, days, date > today)
            })
            .collect();
        column(rows).spacing(LIST_ROW_SPACING).into()
    }
}

// ── Add vacation form ─────────────────────────────────────────────────────────

fn vacation_form_view<'a>(form: &VacationForm, state: &'a EasyHarvest) -> Element<'a, Message> {
    let hint =
        caption("Weekends and public holidays are skipped, a half holiday books half a day.");
    let planned = state.planned_vacation();
    let (full_label, half_label) = state.day_type_labels();
    let planned_el: Element<Message> = match planned {
        Some(planned) => caption(planned.to_string()).into(),
        None => Space::new().into(),
    };

    let error_el: Element<Message> = if let Some(err) = &form.error {
        text(err.clone())
            .font(FONT_REGULAR)
            .size(12)
            .color(DANGER)
            .into()
    } else {
        Space::new().into()
    };

    let submit_label = if form.submitting {
        "Adding…"
    } else if form.allow_double {
        "Book anyway"
    } else {
        "Add vacation"
    };
    let submit_btn = primary_btn(submit_label);
    let submit_btn: Element<Message> = if form.submitting {
        submit_btn.into()
    } else {
        submit_btn
            .on_press(Message::Vacation(VacationMsg::FormSubmit))
            .into()
    };

    // While a booking runs its form stays, so its result has a place.
    let cancel = (!form.submitting).then_some(Message::Vacation(VacationMsg::HideForm));
    let cancel_btn = card_btn_sm("Cancel").on_press_maybe(cancel);

    let form_content = column![
        date_inputs(form),
        day_type_row(form, full_label, half_label),
        task_picker(form, state),
        hint,
        planned_el,
        error_el,
        row![submit_btn, cancel_btn]
            .spacing(8)
            .align_y(Alignment::Center),
    ]
    .spacing(10);

    let card = container(form_content)
        .style(move |_| super::card_style_bordered(ACCENT))
        .padding([14, 14])
        .width(Length::Fill);

    card.into()
}

/// Vacation form: the full-day / half-day toggle.
fn day_type_row(
    form: &VacationForm,
    full_label: String,
    half_label: String,
) -> Row<'static, Message> {
    let full_day = form.full_day;

    let full_btn = button(text(full_label).font(FONT_MEDIUM).size(12))
        .style(move |_, _: button::Status| {
            if full_day {
                toggle_active_style(6.0)
            } else {
                toggle_inactive_style(6.0)
            }
        })
        .padding([5, 14])
        .on_press(Message::Vacation(VacationMsg::DayTypeFull));
    let half_btn = button(text(half_label).font(FONT_MEDIUM).size(12))
        .style(move |_, _: button::Status| {
            if full_day {
                toggle_inactive_style(6.0)
            } else {
                toggle_active_style(6.0)
            }
        })
        .padding([5, 14])
        .on_press(Message::Vacation(VacationMsg::DayTypeHalf));

    row![full_btn, Space::new().width(8).height(8), half_btn].align_y(Alignment::Center)
}

/// Vacation form: one toggle per vacation task, shown only when several are configured.
fn task_picker<'a>(form: &VacationForm, state: &'a EasyHarvest) -> Element<'a, Message> {
    if state.settings.holiday_task_ids.len() > 1 {
        let task_buttons: Vec<Element<Message>> = state
            .settings
            .holiday_task_ids
            .iter()
            .filter_map(|&tid| {
                // Resolve task name from assignments
                let name = state.assignments.iter().find_map(|a| {
                    a.task_assignments
                        .iter()
                        .find(|t| t.task.id == tid)
                        .map(|t| t.task.name.clone())
                })?;
                let selected = form.selected_task_id == Some(tid);
                let btn = button(text(name).font(FONT_MEDIUM).size(12))
                    .style(move |_, _: button::Status| {
                        if selected {
                            toggle_active_style(6.0)
                        } else {
                            toggle_inactive_style(6.0)
                        }
                    })
                    .padding([5, 14])
                    .on_press(Message::Vacation(VacationMsg::TaskSelected(tid)));
                Some(btn.into())
            })
            .collect();
        if task_buttons.is_empty() {
            Space::new().into()
        } else {
            column![
                text("Vacation task")
                    .font(FONT_MEDIUM)
                    .size(12)
                    .color(TEXT_MUTED),
                iced::widget::Row::with_children(
                    task_buttons
                        .into_iter()
                        .flat_map(|b: Element<Message>| {
                            vec![b, Space::new().width(8).height(8).into()]
                        })
                        .collect::<Vec<_>>()
                )
                .align_y(Alignment::Center),
            ]
            .spacing(4)
            .into()
        }
    } else {
        Space::new().into()
    }
}

/// What the field "To" shows while it is empty.
pub(crate) const TO_EXAMPLE: &str = "DD.MM.YYYY, empty for one day";

/// Vacation form: the From / To date inputs.
fn date_inputs(form: &VacationForm) -> Row<'static, Message> {
    row![
        column![
            super::field_label("From"),
            text_input("DD.MM.YYYY", &form.from_input)
                .style(input_style)
                .size(13)
                .padding([8, 10])
                .on_input(|v| Message::Vacation(VacationMsg::FromChanged(v))),
        ]
        .spacing(super::FORM_FIELD_GAP)
        .width(Length::Fill),
        Space::new().width(10).height(10),
        column![
            super::field_label("To"),
            text_input(TO_EXAMPLE, &form.to_input)
                .style(input_style)
                .size(13)
                .padding([8, 10])
                .on_input(|v| Message::Vacation(VacationMsg::ToChanged(v))),
        ]
        .spacing(super::FORM_FIELD_GAP)
        .width(Length::FillPortion(2)),
    ]
    .align_y(Alignment::End)
}

// ── Entry row ─────────────────────────────────────────────────────────────────

/// Fits `1.00 days  (8.00h)`.
const HOURS_WIDTH: f32 = 150.0;
const DELETE_WIDTH: f32 = 32.0;
const ROW_GAP: f32 = 8.0;

fn vacation_row<'a>(
    state: &EasyHarvest,
    entry: &'a TimeEntry,
    days: f64,
    is_future: bool,
) -> Element<'a, Message> {
    let date_str = Date::parse_iso(&entry.spent_date).map_or_else(
        || entry.spent_date.clone(),
        |d| format!("{:2} {}", d.day(), month_abbr(d.month())),
    );

    let day_str = if (days - 1.0).abs() < 0.02 {
        format!("1 day  ({:.2}h)", entry.hours)
    } else if (days - 0.5).abs() < 0.02 {
        format!("½ day  ({:.2}h)", entry.hours)
    } else {
        format!("{:.2} days  ({:.2}h)", days, entry.hours)
    };

    let hours_color = if is_future { PLANNED_COLOR } else { ACCENT };

    let notes = entry.notes.clone().unwrap_or_default();
    let notes_el: Element<'_, Message> = if notes.is_empty() {
        Space::new().into()
    } else {
        caption(notes).into()
    };

    let hours = text(day_str)
        .font(FONT_SEMIBOLD)
        .size(13)
        .color(hours_color)
        .width(HOURS_WIDTH)
        .align_x(Horizontal::Right);
    // Until Harvest has answered nobody knows whether the entry is gone.
    let can_delete =
        is_future && state.impersonating.is_none() && !state.is_deleting_entry(entry.id);
    let deletion = can_delete.then(|| {
        Deletion::new(
            state,
            Person::Own,
            ListEntry::Booking(entry.id),
            DeleteButton::Chip,
            Message::Vacation(VacationMsg::DeleteEntry(entry.id)),
        )
    });
    let delete = container(deletion.as_ref().map(Deletion::button))
        .width(DELETE_WIDTH)
        .height(super::DELETE_CHIP_HEIGHT)
        .align_x(Horizontal::Right);

    let row = row![
        text(date_str)
            .font(FONT_REGULAR)
            .size(12)
            .color(TEXT_MUTED)
            .width(96),
        column![
            text(entry.task.name.clone())
                .font(FONT_MEDIUM)
                .size(13)
                .color(TEXT_PRIMARY),
            notes_el,
        ]
        .spacing(2)
        .width(Length::Fill),
        hours,
        delete,
    ]
    .spacing(ROW_GAP)
    .align_y(Alignment::Center);
    let row = match deletion {
        Some(deletion) => deletion.over(row, SURFACE_RAISED),
        None => row.into(),
    };
    container(row)
        .style(list_row_style)
        .padding([10, 12])
        .width(Length::Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary_of(base: f64, extra_days: f64, carryover_days: f64) -> VacationSummary {
        VacationSummary {
            total_days: base + extra_days + carryover_days,
            carryover_days,
            extra_days,
            ..VacationSummary::default()
        }
    }

    /// The caption of 2027 at 8.2 hours a day, as it reads.
    fn text_of(base: f64, extra_days: f64, carryover_days: f64) -> String {
        let summary = summary_of(base, extra_days, carryover_days);
        entitlement_text(2027, &summary, 8.2).replace('\u{a0}', " ")
    }

    #[test]
    fn extra_days_have_their_own_part_of_the_caption() {
        assert_eq!(
            text_of(25.0, 5.0, 3.0),
            "25.00d base + 5.00d extra + 3.00d (24.60h) carried over from 2026 = 33.00 days  (270.60h)"
        );
        assert_eq!(
            text_of(25.0, -3.0, 0.0),
            "25.00d base - 3.00d extra = 22.00 days  (180.40h)"
        );
        assert_eq!(
            text_of(25.0, 2.08, -1.5),
            "25.00d base + 2.08d extra - 1.50d (12.30h) carried over from 2026 = 25.58 days  (209.76h)"
        );
    }

    /// A line breaks only at a plain space, so the total and its hours stay together.
    #[test]
    fn the_total_and_its_hours_are_not_split() {
        let text = entitlement_text(2027, &summary_of(25.0, 5.0, 3.0), 8.2);
        let last = text.rsplit(' ').next().unwrap();
        assert_eq!(last, "=\u{a0}33.00\u{a0}days\u{a0}\u{a0}(270.60h)");
    }

    /// Taking the parts off the total again leaves a hair less than 0.
    #[test]
    fn a_base_of_nothing_has_no_sign() {
        let text = text_of(0.0, 0.1, 0.7);
        assert!(text.starts_with("0.00d base + 0.10d extra"), "{text}");
    }

    #[test]
    fn without_extra_days_the_caption_names_none() {
        assert_eq!(
            text_of(25.0, 0.0, 0.0),
            "25.00 days total entitlement  (205.00h)"
        );
        assert_eq!(
            text_of(25.0, 0.0, 3.0),
            "25.00d base + 3.00d (24.60h) carried over from 2026 = 28.00 days  (229.60h)"
        );
        assert_eq!(
            text_of(25.0, 0.0, -3.0),
            "25.00d base - 3.00d (24.60h) carried over from 2026 = 22.00 days  (180.40h)"
        );
    }
}
