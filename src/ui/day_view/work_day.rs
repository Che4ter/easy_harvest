//! What the day page shows of the work day: the strip with its buttons and the panel to edit the times.

use super::super::kit::{CONTROL_LINE, caption, delete_chip_btn, dot, field_label, small_input};
use super::super::theme::{
    ACCENT, DANGER, ITEM_GAP, LIST_ROW_SPACING, SUCCESS, SURFACE_HOVER, SURFACE_RAISED, TEXT_MUTED,
    TEXT_PRIMARY, with_alpha,
};
use super::strip;
use crate::app::{EasyHarvest, Message, WorkDayMsg};
use easy_harvest_core::show::minutes;
use easy_harvest_core::state::work_day::{DayEnd, WorkDay, WorkPhase};
use easy_harvest_core::time::Zone;
use iced::widget::{Button, Space, TextInput, button, column, row};
use iced::{Alignment, Color, Element, Length};

pub(super) fn view(state: &EasyHarvest) -> Option<Element<'_, Message>> {
    let now = state.now;
    let today = now.date();
    let current = state.current_date;
    let is_today = current == today;
    let work_day = state.work_day_store.get_or_default(current);
    let phase = work_day.phase();

    // Future days can't have worked hours; past days stay visible so forgotten
    // days can be filled in.
    if current > today && phase == WorkPhase::NotStarted {
        return None;
    }

    let (phase_label, phase_color) = match phase {
        WorkPhase::NotStarted if !is_today => ("Not recorded", TEXT_MUTED),
        WorkPhase::NotStarted => ("Not started", TEXT_MUTED),
        WorkPhase::Working => ("Working", SUCCESS),
        WorkPhase::OnBreak => ("On break", ACCENT),
        WorkPhase::Ended => ("Done", TEXT_MUTED),
    };

    // ── Build the strip content depending on edit mode ────────────────────────

    // Edit mode works for both today and past days.
    let in_edit = state.work_day_edit.edit_mode;

    let controls = work_day_controls(phase, is_today, in_edit);

    let timeline = (!in_edit)
        .then(|| timeline_summary(&work_day, &state.zone))
        .flatten();

    let edit_btn = work_day_edit_button(in_edit, phase);

    // Status row: dot + phase + [timeline] + [Edit] + controls
    let status_row = row![
        dot(phase_color),
        Space::new().width(ITEM_GAP),
        field_label(phase_label).color(phase_color),
        Space::new().width(Length::Fill),
        timeline,
        Space::new().width(ITEM_GAP),
        edit_btn,
        Space::new().width(ITEM_GAP),
        controls,
    ]
    .align_y(Alignment::Center);

    // ── Edit panel (only visible in edit mode) ────────────────────────────────

    let edit_panel = in_edit.then(|| work_day_edit_panel(state));

    Some(strip(column![status_row, edit_panel]).into())
}

/// Builds the right-hand start / break / end / save controls of the work-day strip.
fn work_day_controls<'a>(
    phase: WorkPhase,
    is_today: bool,
    in_edit: bool,
) -> Option<Element<'a, Message>> {
    if in_edit {
        let buttons = row![
            wd_secondary_btn("Cancel", Message::WorkDay(WorkDayMsg::EditCancel)),
            wd_primary_btn("Save", SUCCESS, save_times()),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center);
        Some(buttons.into())
    } else if is_today {
        let button = match phase {
            WorkPhase::NotStarted => {
                wd_primary_btn("Start Day", SUCCESS, Message::WorkDay(WorkDayMsg::Start))
            }
            WorkPhase::Working => row![
                wd_secondary_btn("Start Break", Message::WorkDay(WorkDayMsg::StartBreak)),
                wd_primary_btn("End Day", DANGER, Message::WorkDay(WorkDayMsg::End)),
            ]
            .spacing(ITEM_GAP)
            .align_y(Alignment::Center)
            .into(),
            WorkPhase::OnBreak => {
                wd_primary_btn("End Break", ACCENT, Message::WorkDay(WorkDayMsg::EndBreak))
            }
            WorkPhase::Ended => {
                wd_secondary_btn("Resume Day", Message::WorkDay(WorkDayMsg::Resume))
            }
        };
        Some(button)
    } else {
        (phase == WorkPhase::NotStarted)
            .then(|| wd_secondary_btn("Add hours", Message::WorkDay(WorkDayMsg::EditStart)))
    }
}

/// Builds the "start to end, break" summary shown in display mode.
fn timeline_summary<'a>(work_day: &WorkDay, zone: &Zone) -> Option<Element<'a, Message>> {
    let start = work_day.start_time?;
    let end_part = work_day.day_end().map_or("…".into(), DayEnd::hh_mm);
    let break_mins = work_day.break_duration(zone).minutes();
    let break_mins = u32::try_from(break_mins).unwrap_or(0);
    let break_part = if break_mins > 0 {
        format!("  ·  {} break", minutes(break_mins))
    } else {
        String::new()
    };
    let summary = format!("{} → {end_part}{break_part}", start.hh_mm());
    Some(caption(summary).into())
}

/// Builds the small "Edit" button of the work-day strip.
fn work_day_edit_button<'a>(in_edit: bool, phase: WorkPhase) -> Option<Element<'a, Message>> {
    let is_offered = !in_edit && phase != WorkPhase::NotStarted;
    is_offered.then(|| {
        button(field_label("Edit"))
            .on_press(Message::WorkDay(WorkDayMsg::EditStart))
            .padding([1, 6])
            .style(|_: &iced::Theme, status| button::Style {
                background: Some(iced::Background::Color(match status {
                    button::Status::Hovered => SURFACE_HOVER,
                    _ => SURFACE_RAISED,
                })),
                text_color: TEXT_MUTED,
                border: iced::Border {
                    radius: 4.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            })
            .into()
    })
}

/// What "Save" of the times says, and Enter in their fields.
fn save_times() -> Message {
    Message::WorkDay(WorkDayMsg::EditSave)
}

/// A field for a time of the day.
fn time_input<'a>(time: &str, typed: impl Fn(String) -> WorkDayMsg + 'a) -> TextInput<'a, Message> {
    small_input("HH:MM", time)
        .on_input(move |v| Message::WorkDay(typed(v)))
        .on_submit(save_times())
        .width(58)
}

fn work_day_edit_panel(state: &EasyHarvest) -> Element<'_, Message> {
    let edit = &state.work_day_edit;
    let line = |label: String| {
        row![caption(label).width(46)]
            .spacing(ITEM_GAP)
            .align_y(Alignment::Center)
    };
    let start = time_input(&edit.start.input, WorkDayMsg::StartInputChanged);
    let end = time_input(&edit.end.input, WorkDayMsg::EndInputChanged);
    let breaks = edit.breaks.iter().enumerate().map(|(idx, b)| {
        line(format!("Break {}", idx + 1))
            .push(time_input(&b.start.input, move |v| {
                WorkDayMsg::BreakStartChanged(idx, v)
            }))
            .push(caption("→"))
            .push(time_input(&b.end.input, move |v| {
                WorkDayMsg::BreakEndChanged(idx, v)
            }))
            .push(delete_chip_btn(Message::WorkDay(WorkDayMsg::BreakDelete(
                idx,
            ))))
            .into()
    });
    let rows = column![line("Start".into()).push(start)]
        .extend(breaks)
        .push(line("End".into()).push(end))
        .push(add_break_btn());
    column![
        Space::new().height(ITEM_GAP),
        rows.spacing(LIST_ROW_SPACING)
    ]
    .into()
}

fn add_break_btn<'a>() -> Button<'a, Message> {
    let label = field_label("+ Add Break").color(ACCENT);
    button(label.line_height(CONTROL_LINE))
        .on_press(Message::WorkDay(WorkDayMsg::BreakAdd))
        .padding([2, 8])
        .style(|_, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered => with_alpha(ACCENT, 0.1),
                _ => Color::TRANSPARENT,
            })),
            text_color: ACCENT,
            border: iced::Border {
                color: with_alpha(ACCENT, 0.4),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
}

fn wd_primary_btn(label: &'static str, color: Color, msg: Message) -> Element<'static, Message> {
    button(
        field_label(label)
            .line_height(CONTROL_LINE)
            .color(Color::WHITE),
    )
    .style(move |_, status| {
        let alpha = match status {
            button::Status::Hovered => 0.85,
            button::Status::Pressed => 0.70,
            _ => 1.0,
        };
        button::Style {
            background: Some(iced::Background::Color(Color { a: alpha, ..color })),
            text_color: Color::WHITE,
            border: iced::Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    })
    .padding([4, 12])
    .on_press(msg)
    .into()
}

fn wd_secondary_btn(label: &'static str, msg: Message) -> Element<'static, Message> {
    button(
        field_label(label)
            .line_height(CONTROL_LINE)
            .color(TEXT_PRIMARY),
    )
    .style(|_, status| {
        let bg = match status {
            button::Status::Hovered => SURFACE_HOVER,
            _ => SURFACE_RAISED,
        };
        button::Style {
            background: Some(iced::Background::Color(bg)),
            text_color: TEXT_PRIMARY,
            border: iced::Border {
                radius: 6.0.into(),
                ..Default::default()
            },
            ..Default::default()
        }
    })
    .padding([4, 12])
    .on_press(msg)
    .into()
}
