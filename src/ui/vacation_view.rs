use iced::alignment::Horizontal;
use iced::widget::{Row, Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Color, Element, Length};

use super::{
    ACCENT, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, LIST_ROW_SPACING, PAGE_PADDING_END,
    SECTION_GAP, SUCCESS, TEXT_MUTED, TEXT_PRIMARY, caption, delete_chip_btn, input_style,
    list_row_style, month_abbr, nav_arrow_btn, primary_btn, refresh_btn, stat_chip,
    toggle_active_style, toggle_inactive_style,
};
use crate::app::{EasyHarvest, Message, VacationForm, VacationMsg};
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::time::Date;

const PLANNED_COLOR: Color = Color {
    r: 0.42,
    g: 0.71,
    b: 0.98,
    a: 1.0,
};

pub fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let year = state.vacation.year;

    let impersonating = state.impersonating.is_some();
    let year_row = year_nav_row(state, impersonating);

    let (expected_per_day, task_ids): (f64, Vec<i64>) = match state.impersonated_member() {
        Some(member) => (
            member.expected_hours_per_day(state.settings.total_weekly_hours),
            member.holiday_task_ids.clone(),
        ),
        None => (
            state.settings.expected_hours_per_day(),
            state.settings.holiday_task_ids.clone(),
        ),
    };

    // Guard: no holiday tasks configured
    if task_ids.is_empty() {
        return year_row_notice(
            year_row,
            "Configure holiday tasks in Settings → Holiday Tasks to track vacation.",
        );
    }

    if state.loading {
        return year_row_notice(year_row, "Loading…");
    }

    let today = state.now.date();

    // Filter and sort vacation entries for this year
    let mut vac_entries: Vec<&TimeEntry> = state
        .vacation
        .entries
        .iter()
        .filter(|e| task_ids.contains(&e.task.id))
        .collect();
    vac_entries.sort_by(|a, b| a.spent_date.cmp(&b.spent_date));

    // Read from cached summary (fall back to zeros if not yet computed)
    let (used_days, booked_days, days_remaining, total_days, carryover_days) =
        if let Some(s) = &state.vacation.summary {
            (
                s.used_days,
                s.booked_days,
                s.days_remaining,
                s.total_days,
                s.carryover_days,
            )
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0)
        };

    // Add form
    let form_el: Element<Message> = match &state.vacation.form {
        Some(form) => vacation_form_view(form, expected_per_day, state),
        None => Space::new().into(),
    };

    scrollable(
        column![
            year_row,
            summary_row(used_days, booked_days, days_remaining, expected_per_day),
            entitlement_caption(year, total_days, carryover_days, expected_per_day),
            form_el,
            entries_list(&vac_entries, expected_per_day, today, impersonating),
        ]
        .spacing(SECTION_GAP)
        .padding(PAGE_PADDING_END),
    )
    .height(Length::Fill)
    .into()
}

/// Year navigation row: previous/next year, refresh, and the add button (hidden while impersonating).
fn year_nav_row(state: &EasyHarvest, impersonating: bool) -> Row<'_, Message> {
    let year = state.vacation.year;
    let add_label = if state.vacation.form.is_some() {
        "✕ Cancel"
    } else {
        "+ Add"
    };
    // While a booking runs its form stays, so its result has a place.
    let add_msg = match &state.vacation.form {
        Some(form) if form.submitting => None,
        Some(_) => Some(Message::Vacation(VacationMsg::HideForm)),
        None => Some(Message::Vacation(VacationMsg::ShowForm)),
    };

    let mut year_row = row![
        nav_arrow_btn("‹").on_press(Message::Vacation(VacationMsg::YearPrev)),
        Space::new().width(10).height(10),
        text(year.to_string())
            .font(FONT_SEMIBOLD)
            .size(18)
            .color(TEXT_PRIMARY),
        Space::new().width(10).height(10),
        nav_arrow_btn("›").on_press(Message::Vacation(VacationMsg::YearNext)),
        Space::new().width(Length::Fill),
        refresh_btn("↻  Refresh").on_press_maybe(if state.loading {
            None
        } else {
            Some(Message::Vacation(VacationMsg::Refresh))
        }),
    ]
    .align_y(Alignment::Center);
    if !impersonating {
        year_row = year_row
            .push(Space::new().width(8).height(8))
            .push(primary_btn(add_label).on_press_maybe(add_msg));
    }
    year_row
}

/// Page showing only the year row and one muted line of text.
fn year_row_notice<'a>(year_row: Row<'a, Message>, notice: &'a str) -> Element<'a, Message> {
    scrollable(
        column![
            year_row,
            text(notice).font(FONT_REGULAR).size(13).color(TEXT_MUTED),
        ]
        .spacing(SECTION_GAP)
        .padding(PAGE_PADDING_END),
    )
    .height(Length::Fill)
    .into()
}

/// Used / planned / remaining stat chips, in days with the equivalent hours.
fn summary_row(
    used_days: f64,
    booked_days: f64,
    days_remaining: f64,
    expected_per_day: f64,
) -> Row<'static, Message> {
    let rem_color = if days_remaining <= 5.0 {
        DANGER
    } else {
        SUCCESS
    };

    row![
        stat_chip(
            "Used",
            format!("{used_days:.2}"),
            format!("({:.2}h)", used_days * expected_per_day),
            ACCENT
        ),
        Space::new().width(8).height(8),
        stat_chip(
            "Planned",
            format!("{booked_days:.2}"),
            format!("({:.2}h)", booked_days * expected_per_day),
            PLANNED_COLOR
        ),
        Space::new().width(8).height(8),
        stat_chip(
            "Remaining",
            format!("{days_remaining:.2}"),
            format!("({:.2}h)", days_remaining * expected_per_day),
            rem_color
        ),
    ]
}

/// Caption under the summary: total entitlement, with the carryover split out when there is one.
fn entitlement_caption(
    year: i32,
    total_days: f64,
    carryover_days: f64,
    expected_per_day: f64,
) -> Element<'static, Message> {
    let caption_text = if carryover_days == 0.0 {
        format!(
            "{:.2} days total entitlement  ({:.2}h)",
            total_days,
            total_days * expected_per_day,
        )
    } else {
        let base_days = total_days - carryover_days;
        format!(
            "{:.2}d base {}{:.2}d ({:.2}h) carried over from {} = {:.2} days  ({:.2}h)",
            base_days,
            if carryover_days > 0.0 { "+ " } else { "- " },
            carryover_days.abs(),
            carryover_days.abs() * expected_per_day,
            year - 1,
            total_days,
            total_days * expected_per_day,
        )
    };
    caption(caption_text).into()
}

/// The year's vacation entries as rows, or a hint when there are none.
fn entries_list<'a>(
    vac_entries: &[&'a TimeEntry],
    expected_per_day: f64,
    today: Date,
    impersonating: bool,
) -> Element<'a, Message> {
    if vac_entries.is_empty() {
        text("No vacation entries for this year.")
            .font(FONT_REGULAR)
            .size(13)
            .color(TEXT_MUTED)
            .into()
    } else {
        let rows: Vec<Element<Message>> = vac_entries
            .iter()
            .map(|e| {
                let is_future = Date::parse_iso(&e.spent_date).is_some_and(|d| d > today);
                vacation_row(e, expected_per_day, is_future, impersonating)
            })
            .collect();
        column(rows).spacing(LIST_ROW_SPACING).into()
    }
}

// ── Add vacation form ─────────────────────────────────────────────────────────

fn vacation_form_view<'a>(
    form: &VacationForm,
    expected_per_day: f64,
    state: &'a EasyHarvest,
) -> Element<'a, Message> {
    let hint = caption("Weekends and public holidays are skipped automatically.");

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

    let form_content = column![
        date_inputs(form),
        day_type_row(form, expected_per_day),
        task_picker(form, state),
        hint,
        error_el,
        row![submit_btn].align_y(Alignment::Center),
    ]
    .spacing(10);

    let card = container(form_content)
        .style(move |_| super::card_style_bordered(ACCENT))
        .padding([14, 14])
        .width(Length::Fill);

    card.into()
}

/// Vacation form: the full-day / half-day toggle.
fn day_type_row(form: &VacationForm, expected_per_day: f64) -> Row<'static, Message> {
    let half_h = expected_per_day / 2.0;
    let full_h = expected_per_day;

    let full_label = format!("Full day  ({full_h:.2}h)");
    let half_label = format!("Half day  ({half_h:.2}h)");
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

/// Vacation form: one toggle per holiday task, shown only when several are configured.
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
                text("Holiday task")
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
            text_input("DD.MM.YYYY  (same as From = single day)", &form.to_input)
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

fn vacation_row(
    entry: &TimeEntry,
    expected_per_day: f64,
    is_future: bool,
    impersonating: bool,
) -> Element<'_, Message> {
    let date_str = Date::parse_iso(&entry.spent_date).map_or_else(
        || entry.spent_date.clone(),
        |d| format!("{:2} {}", d.day(), month_abbr(d.month())),
    );

    // guard against division by zero when expected_hours_per_day == 0.0
    // (e.g. work_percentage not yet configured).
    let days = if expected_per_day > 0.001 {
        entry.hours / expected_per_day
    } else {
        0.0
    };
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

    let delete_btn: Element<Message> = if is_future && !impersonating {
        let id = entry.id;
        delete_chip_btn(Message::Vacation(VacationMsg::DeleteEntry(id)))
    } else {
        Space::new().into()
    };
    let delete_slot = container(delete_btn).width(32).align_x(Horizontal::Right);

    container(
        row![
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
            text(day_str)
                .font(FONT_SEMIBOLD)
                .size(13)
                .color(hours_color)
                .width(150)
                .align_x(Horizontal::Right),
            delete_slot,
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .style(list_row_style)
    .padding([10, 12])
    .width(Length::Fill)
    .into()
}
