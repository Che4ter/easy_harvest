use easy_harvest_core::show::{h_mm, minutes, month_name};
use iced::widget::text::{Text, Wrapping};
use iced::widget::{
    Button, Container, Space, TextInput, button, column, combo_box, container, row, scrollable,
    text, text_input,
};
use iced::{Alignment, Color, Element, Length, Padding};

use crate::app::{
    EasyHarvest, EntryForm, EntryMsg, ListEntry, Message, NavMsg, PensumMsg, Person, WorkDayMsg,
    template_choice_message,
};
use easy_harvest_core::models::{ApprovalStatus, TimeEntry};
use easy_harvest_core::search::Search;
use easy_harvest_core::state::favorites::ProjectOption;
use easy_harvest_core::state::templates::split_chips;
use easy_harvest_core::state::work_day::{DayEnd, WorkDay, WorkPhase};
use easy_harvest_core::time::{Date, Weekday, Zone};

use super::delete_question::delete_question;
use super::kit::{
    CONTROL_LINE, amount, body, caption, delete_chip_btn, dot, error_line, field_label,
    large_input, large_primary_btn, large_quiet_btn, list_row, muted, name, nav_arrow_btn,
    progress_bar_with_marker, scrolled_dropdown, section_heading, small_btn, small_input,
    suggestion,
};
use super::theme::{
    ACCENT, BODY, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, HEADING, ITEM_GAP, LINE_GAP,
    LIST_ROW_SPACING, SECTION_GAP, SMALL, SMALL_GAP, SUCCESS, SURFACE, SURFACE_HOVER,
    SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY, TITLE, WARNING, with_alpha,
};

/// How many projects a search for an entry shows; who types more letters finds the others. Not
/// measured.
const MAX_SUGGESTIONS: usize = 25;

/// Border shared by the template chips and the "More" list.
fn template_chip_border() -> iced::Border {
    iced::Border {
        color: with_alpha(ACCENT, 0.3),
        width: 1.0,
        radius: 6.0.into(),
    }
}

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let header = date_header(state);
    let body = match state.entry_form.as_ref() {
        Some(form) => entry_form_view(state, form),
        None => entry_list(state),
    };

    // One part: what comes and goes here must not move the form, whose fields would lose their
    // focus.
    let mut above = column![];

    if state.impersonating.is_none() {
        above = above.push(hours_summary(state));
        above = above.push(work_day_strip(state));
    }
    above = above.push(super::running_notice::view(state));

    if state.date_picker.open {
        above = above.push(date_picker_view(state));
    }

    column![header, above, body].width(Length::Fill).into()
}

// ── Date header ───────────────────────────────────────────────────────────────

fn date_header(state: &EasyHarvest) -> Element<'_, Message> {
    let today = state.now.date();
    let d = state.current_date;

    let weekday = d.weekday().name();
    let date_str = format!("{weekday}, {} {}", month_name(d.month()), d.day());
    let is_today = d == today;

    let today_link: Element<'_, Message> = if is_today {
        caption("Today").color(ACCENT).into()
    } else {
        text_btn(caption("→ Today"), NavMsg::DateToday).into()
    };
    let date = text(date_str).font(FONT_SEMIBOLD).size(TITLE);
    let date = text_btn(date.color(TEXT_PRIMARY), NavMsg::DatePickerToggle);

    let line = row![
        nav_arrow_btn("‹").on_press(Message::Nav(NavMsg::DatePrev)),
        Space::new().width(ITEM_GAP),
        column![date, today_link].spacing(LINE_GAP),
        Space::new().width(Length::Fill),
        day_lock_badge(&state.entries),
        Space::new().width(ITEM_GAP),
        nav_arrow_btn("›").on_press(Message::Nav(NavMsg::DateNext)),
    ];
    band(line.align_y(Alignment::Center)).into()
}

/// A text that is pressed as if it was a button.
fn text_btn(label: Text<'_>, msg: NavMsg) -> Button<'_, Message> {
    button(label)
        .style(|_, _| button::Style::default())
        .padding(0)
        .on_press(Message::Nav(msg))
}

/// A part above the entries, as wide as the window.
fn band<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    let band = container(content).style(|_| SURFACE.into());
    band.padding([8, 12]).width(Length::Fill)
}

/// [`band`] with a line around it, below another one.
fn strip<'a>(content: impl Into<Element<'a, Message>>) -> Container<'a, Message> {
    band(content).style(|_| {
        let line = iced::Border::default().color(SURFACE_RAISED).width(1);
        container::Style::from(SURFACE).border(line)
    })
}

/// Returns a small "Locked" or "Billed" pill if all entries for the day are locked.
fn day_lock_badge(entries: &[TimeEntry]) -> Option<Element<'static, Message>> {
    if entries.is_empty() {
        return None;
    }
    let all_locked = entries.iter().all(|e| e.is_locked);
    if !all_locked {
        return None;
    }
    let all_billed = entries.iter().all(|e| e.is_billed);
    let (label, color) = if all_billed {
        ("Billed", TEXT_MUTED)
    } else {
        ("Locked", ACCENT)
    };
    Some(status_badge(label, color).padding([3, 8]).into())
}

// ── Hours summary bar ─────────────────────────────────────────────────────────

fn hours_summary(state: &EasyHarvest) -> Element<'_, Message> {
    let (booked, booked_work) = (state.booked_hours(), state.booked_work_hours());
    let expected = state.cached_expected_hours;

    // Drive the bar off the work day tracker so it reflects actual time at desk.
    let work_day = state.work_day_store.get_or_default(state.current_date);
    let worked_h = work_day.worked_hours(state.now_stamp, &state.zone);
    let phase = work_day.phase();

    // Bar target: at least `expected`, or all worked time and vacation if longer.
    let target = (worked_h + booked - booked_work).max(expected);
    let share_of_target = |hours: f64| {
        if target > 0.0 {
            (hours / target).min(1.0)
        } else {
            1.0
        }
    };

    // Left label: how long you've actually been working.
    let (worked_text, font, worked_color) = if phase == WorkPhase::NotStarted {
        ("Not started".to_owned(), FONT_REGULAR, TEXT_MUTED)
    } else {
        let worked = format!("{} worked", h_mm(worked_h));
        (worked, FONT_MEDIUM, TEXT_PRIMARY)
    };
    let worked_label = text(worked_text).font(font).size(BODY).color(worked_color);

    let (booked_text, color) = booked_label(phase, worked_h, booked, booked_work);
    let right_label = field_label(booked_text).color(color);

    let labels = row![worked_label, Space::new().width(Length::Fill), right_label,]
        .align_y(Alignment::Center);

    strip(
        column![
            labels,
            // The tick is the daily target, where more than that is worked.
            progress_bar_with_marker(share_of_target(booked), color, share_of_target(expected), 6)
        ]
        .spacing(ITEM_GAP),
    )
    .into()
}

/// What the booked hours are against the worked ones, and the colour of the text and the bar.
///
/// Only `booked_work`, the part without vacation, is compared. A day that is not over is no warning.
/// Without recorded work time there is nothing to compare with: the text is the sum, if any.
fn booked_label(phase: WorkPhase, worked: f64, booked: f64, booked_work: f64) -> (String, Color) {
    let to_book = worked - booked_work;
    if phase == WorkPhase::NotStarted {
        let has_hours = booked >= 0.01;
        let sum = has_hours.then(|| format!("{} booked", h_mm(booked)));
        (sum.unwrap_or_default(), SUCCESS)
    } else if to_book > 0.01 {
        (format!("{} to book", h_mm(to_book)), DANGER)
    } else if to_book < -0.01 {
        (format!("{} overbooked", h_mm(-to_book)), WARNING)
    } else {
        ("All hours booked".to_owned(), SUCCESS)
    }
}

// ── Work-day strip ────────────────────────────────────────────────────────────

fn work_day_strip(state: &EasyHarvest) -> Option<Element<'_, Message>> {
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

// ── Entry list ────────────────────────────────────────────────────────────────

fn entry_list(state: &EasyHarvest) -> Element<'_, Message> {
    let impersonating = state.impersonating.is_some();

    let mut header_row = row![
        section_heading("Time Entries"),
        Space::new().width(Length::Fill)
    ]
    .align_y(Alignment::Center);
    if !impersonating {
        let add_btn =
            large_primary_btn("+ Add Entry").on_press(Message::Entry(Box::new(EntryMsg::ShowForm)));
        header_row = header_row.push(add_btn);
    }

    let header = container(header_row)
        .padding(Padding::ZERO.bottom(SECTION_GAP))
        .width(Length::Fill);

    let entries: Element<Message> = if let Some(note) = state.day_note() {
        container(muted(note))
            .padding([32, 0])
            .width(Length::Fill)
            .center_x(Length::Fill)
            .into()
    } else if state.entries.is_empty() {
        container(
            column![
                text("No entries yet")
                    .font(FONT_MEDIUM)
                    .size(HEADING)
                    .color(TEXT_MUTED),
                caption(if impersonating {
                    "Read-only view — nothing tracked yet"
                } else if state.client.is_none() {
                    "Connect to Harvest in Settings to see your entries"
                } else {
                    "Click + Add Entry to start tracking"
                })
                .color(with_alpha(TEXT_MUTED, 0.6)),
            ]
            .spacing(ITEM_GAP)
            .align_x(Alignment::Center),
        )
        .padding([40, 0])
        .width(Length::Fill)
        .center_x(Length::Fill)
        .into()
    } else {
        let rows: Vec<Element<Message>> =
            state.entries.iter().map(|e| entry_row(state, e)).collect();
        scrollable(column(rows).spacing(LIST_ROW_SPACING).width(Length::Fill))
            .height(Length::Fill)
            .into()
    };

    container(column![header, entries])
        .padding(12)
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
}

fn entry_row<'a>(state: &EasyHarvest, entry: &'a TimeEntry) -> Element<'a, Message> {
    let locked_indicator = entry_status_badge(entry);

    let client_project = name(format!("{} › {}", entry.client.name, entry.project.name));
    let notes = entry.notes.as_deref().filter(|n| !n.is_empty());
    let hours = amount(h_mm(state.live_hours(entry)), ACCENT);

    let actions = entry_actions(state, entry);

    let title: Element<Message> = if entry.is_running {
        row![dot(SUCCESS), client_project]
            .spacing(SMALL_GAP)
            .align_y(Alignment::Center)
            .into()
    } else {
        client_project.into()
    };

    let left_col = column![title, caption(&entry.task.name), notes.map(caption)]
        .spacing(LINE_GAP)
        .width(Length::Fill);

    let right_col = column![locked_indicator, hours, actions]
        .spacing(SMALL_GAP)
        .align_x(Alignment::End);

    list_row(row![left_col, right_col].align_y(Alignment::Start)).into()
}

/// Builds the billed / pending / approved / locked badge of an entry row.
fn entry_status_badge(entry: &TimeEntry) -> Option<Element<'_, Message>> {
    if entry.is_billed {
        Some(status_badge("Billed", TEXT_MUTED).into())
    } else if entry.approval_status == Some(ApprovalStatus::Submitted) {
        Some(status_badge("Pending", ACCENT).into())
    } else if entry.approval_status == Some(ApprovalStatus::Approved) {
        Some(status_badge("Approved", SUCCESS).into())
    } else if entry.is_locked {
        Some(status_badge("Locked", ACCENT).into())
    } else {
        None
    }
}

/// Builds the start / stop timer button of an entry row.
fn entry_timer_button<'a>(entry: &TimeEntry, impersonating: bool) -> Option<Element<'a, Message>> {
    if entry.is_running {
        let stop = small_btn("■  Stop", SUCCESS).on_press_maybe(
            (!impersonating).then_some(Message::Entry(Box::new(EntryMsg::TimerStop(entry.id)))),
        );
        Some(stop.into())
    } else if !entry.is_locked && entry.approval_status != Some(ApprovalStatus::Submitted) {
        let start = small_btn("▶  Start", TEXT_MUTED).on_press_maybe(
            (!impersonating).then_some(Message::Entry(Box::new(EntryMsg::TimerStart(entry.id)))),
        );
        Some(start.into())
    } else {
        None
    }
}

/// Builds the confirm-delete row or the timer / edit / delete buttons of an entry row.
fn entry_actions<'a>(state: &EasyHarvest, entry: &TimeEntry) -> Option<Element<'a, Message>> {
    let impersonating = state.impersonating.is_some();
    let can_delete = !impersonating && !state.is_deleting_entry(entry.id);
    let timer_btn = entry_timer_button(entry, impersonating);
    let locked_or_pending =
        entry.is_locked || entry.approval_status == Some(ApprovalStatus::Submitted);
    if locked_or_pending {
        return None;
    }
    let actions = if state.is_asking_to_delete(Person::Own, ListEntry::DayEntry(entry.id)) {
        delete_question(
            Some("Delete?"),
            small_btn("Cancel", TEXT_MUTED).on_press(Message::Pensum(PensumMsg::DeleteCancel)),
            Message::Entry(Box::new(EntryMsg::Delete(entry.id))),
        )
    } else {
        row![
            timer_btn,
            Space::new().width(LINE_GAP),
            small_btn("Edit", TEXT_MUTED).on_press_maybe(
                (!impersonating).then_some(Message::Entry(Box::new(EntryMsg::Edit(entry.id))))
            ),
            Space::new().width(LINE_GAP),
            small_btn("Delete", DANGER).on_press_maybe(can_delete.then_some(Message::Pensum(
                PensumMsg::DeleteAsk(Person::Own, ListEntry::DayEntry(entry.id),)
            ))),
        ]
        .align_y(Alignment::Center)
        .into()
    };
    Some(actions)
}

// ── Entry form ────────────────────────────────────────────────────────────────

fn entry_form_view<'a>(state: &'a EasyHarvest, form: &'a EntryForm) -> Element<'a, Message> {
    let title = if form.editing_id.is_some() {
        "Edit Entry"
    } else {
        "New Entry"
    };

    let templates_section = template_chips(state, form);

    // Project search
    let project_label = field_label("Project & Task");
    let project_input = {
        let inp = large_input("Search project or task…", &form.project_query)
            .on_input(|v| Message::Entry(Box::new(EntryMsg::ProjectQueryChanged(v))));
        // Advance focus to hours when project is already confirmed
        if form.selected_project_idx.is_some() {
            inp.on_submit(Message::Entry(Box::new(EntryMsg::FocusHours)))
        } else {
            inp
        }
    };

    let suggestion_list = super::vacation_tasks_view::missing_tasks(state)
        .or_else(|| project_suggestions(state, form));

    let hours = hours_label(state);
    let hours_input = large_input("e.g. 2:30", &form.hours_input)
        .id(iced::widget::Id::new("form_hours"))
        .on_input(|v| Message::Entry(Box::new(EntryMsg::HoursChanged(v))))
        .on_submit(Message::Entry(Box::new(EntryMsg::FocusNotes)));

    // Nothing while a request is in flight: nothing is sent twice.
    let submit = (!form.submitting).then(|| Message::Entry(Box::new(EntryMsg::Submit)));

    // Notes
    let notes_label = field_label("Notes (optional)");
    let notes_input = large_input("What did you work on?", &form.notes_input)
        .id(iced::widget::Id::new("form_notes"))
        .on_input(|v| Message::Entry(Box::new(EntryMsg::NotesChanged(v))))
        .on_submit_maybe(submit.clone());

    let error = form.error.as_ref().map(error_line);

    // Buttons
    let submit_label = if form.editing_id.is_some() {
        "Save Changes"
    } else {
        "Add Entry"
    };
    let submit_btn = large_primary_btn(submit_label).on_press_maybe(submit);

    let cancel_btn = large_quiet_btn("Cancel")
        .on_press_maybe((!form.submitting).then(|| Message::Entry(Box::new(EntryMsg::CancelForm))));

    let timer_btn = start_timer_button(state, form);

    scrollable(
        container(
            column![
                section_heading(title),
                // What comes and goes above a field is one part with its label, so that the
                // field keeps its focus.
                column![templates_section, project_label].spacing(ITEM_GAP),
                project_input,
                column![suggestion_list, budget_preview_view(state, form), hours].spacing(ITEM_GAP),
                hours_input,
                notes_label,
                notes_input,
                error,
                row![
                    cancel_btn,
                    Space::new().width(Length::Fill),
                    timer_btn,
                    submit_btn
                ]
                .spacing(ITEM_GAP),
                super::day_check::view(state, form),
            ]
            .spacing(ITEM_GAP),
        )
        .padding(12)
        .width(Length::Fill),
    )
    .height(Length::Fill)
    .into()
}

/// Builds the template quick-select chips shown above the form for new entries.
fn template_chips<'a>(state: &'a EasyHarvest, form: &EntryForm) -> Option<Element<'a, Message>> {
    if form.editing_id.is_some() || state.templates.entries.is_empty() {
        return None;
    }
    let (visible, overflow) = split_chips(&state.templates.entries);
    let mut chips: Vec<Element<Message>> = visible
        .iter()
        .enumerate()
        .map(|(idx, tpl)| {
            let label = tpl.label.clone();
            button(
                field_label(label)
                    .line_height(CONTROL_LINE)
                    .color(TEXT_PRIMARY),
            )
            .style(|_, status| button::Style {
                background: Some(iced::Background::Color(match status {
                    button::Status::Hovered => with_alpha(ACCENT, 0.1),
                    _ => SURFACE_RAISED,
                })),
                text_color: TEXT_PRIMARY,
                border: template_chip_border(),
                ..Default::default()
            })
            .padding([4, 10])
            .on_press(Message::Entry(Box::new(EntryMsg::TemplateApply(idx))))
            .into()
        })
        .collect();

    if !overflow.is_empty() {
        let placeholder = format!("More ({}) \u{25bc}", overflow.len());
        chips.push(
            combo_box(
                &state.template_overflow,
                &placeholder,
                None,
                template_choice_message,
            )
            .font(FONT_MEDIUM)
            .size(SMALL)
            .line_height(CONTROL_LINE)
            .padding([4, 10])
            .width(Length::Fixed(150.0))
            .input_style(|_, status| text_input::Style {
                background: iced::Background::Color(match status {
                    text_input::Status::Hovered | text_input::Status::Focused { .. } => {
                        with_alpha(ACCENT, 0.1)
                    }
                    _ => SURFACE_RAISED,
                }),
                border: template_chip_border(),
                icon: TEXT_MUTED,
                placeholder: TEXT_PRIMARY,
                value: TEXT_PRIMARY,
                selection: with_alpha(ACCENT, 0.3),
            })
            .into(),
        );
    }

    let section = column![
        caption("Quick fill from template"),
        row(chips).spacing(6).wrap().vertical_spacing(6),
    ]
    .spacing(SMALL_GAP);
    Some(section.into())
}

/// Builds the project / task suggestion dropdown below the search field.
fn project_suggestions<'a>(
    state: &'a EasyHarvest,
    form: &EntryForm,
) -> Option<Element<'a, Message>> {
    let options = &state.cached_project_options;
    let search = Search::new(&form.project_query);
    let mut suggestions: Vec<(usize, &ProjectOption)> = options
        .iter()
        .enumerate()
        .filter(|(_, o)| o.matches_query(&search))
        .collect();
    // sort_by_cached_key computes the key once per element instead of on every comparison.
    suggestions.sort_by(|(_, a), (_, b)| a.search_text_lower.cmp(&b.search_text_lower));
    suggestions.truncate(MAX_SUGGESTIONS);

    if suggestions.is_empty()
        || form.selected_project_idx.is_some()
        || form.project_query.is_empty()
    {
        return None;
    }
    let items: Vec<Element<Message>> = suggestions
        .iter()
        .map(|(idx, opt)| {
            let idx = *idx;
            suggestion(body(opt.search_text.clone()))
                .on_press(Message::Entry(Box::new(EntryMsg::ProjectSelected(idx))))
                .into()
        })
        .collect();

    Some(scrolled_dropdown(column(items)).height(210).into())
}

/// Builds the "Hours" label, with a fill-remaining button when time is unbooked.
fn hours_label<'a>(state: &EasyHarvest) -> Element<'a, Message> {
    // The same amount EntryMsg::FillRemaining fills in.
    let fill_remaining = state.hours_to_fill();

    if fill_remaining > 0.01 {
        let fill_btn: Element<Message> = button(
            field_label(format!("Fill {}", h_mm(fill_remaining)))
                .size(11)
                .color(ACCENT),
        )
        .on_press(Message::Entry(Box::new(EntryMsg::FillRemaining)))
        .padding([2, 8])
        .style(|_: &iced::Theme, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered => with_alpha(ACCENT, 0.15),
                _ => with_alpha(ACCENT, 0.07),
            })),
            border: iced::Border {
                color: with_alpha(ACCENT, 0.3),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into();
        row![
            field_label("Hours"),
            Space::new().width(Length::Fill),
            fill_btn
        ]
        .align_y(Alignment::Center)
        .into()
    } else {
        field_label("Hours").into()
    }
}

/// Builds the "Start Timer" button, shown for new entries on today's sheet.
fn start_timer_button<'a>(state: &EasyHarvest, form: &EntryForm) -> Option<Element<'a, Message>> {
    state.can_start_timer().then(|| {
        large_quiet_btn("▶  Start Timer")
            .on_press_maybe(
                (!form.submitting).then(|| Message::Entry(Box::new(EntryMsg::StartTimer))),
            )
            .into()
    })
}

// ── Date picker calendar ──────────────────────────────────────────────────────

fn date_picker_view(state: &EasyHarvest) -> Element<'_, Message> {
    let today = state.now.date();
    let m = state.date_picker.month;
    let current = state.current_date;
    let year = m.year();
    let month = m.month();

    // An impossible month yields an empty grid.
    let (offset, days_in_month) = match (
        Date::month_start(year, month),
        Date::next_month_start(year, month),
    ) {
        (Some(first_day), Some(next_month)) => (
            first_day.weekday().days_from_monday(),
            // Always 28..=31; an impossible value yields an empty grid.
            u32::try_from(first_day.days_until(next_month)).unwrap_or(0),
        ),
        _ => (0, 0),
    };

    let header = date_picker_header(year, month);

    // Weekday column headers
    let dow_cells: Vec<Element<Message>> = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        .iter()
        .map(|d| {
            container(field_label(*d))
                .width(Length::FillPortion(1))
                .align_x(Alignment::Center)
                .into()
        })
        .collect();

    // Week rows
    let total_cells = offset + days_in_month;
    let num_weeks = total_cells.div_ceil(7);

    let week_rows: Vec<Element<Message>> = (0..num_weeks)
        .map(|week| {
            let cells: Vec<Element<Message>> = (0..7_u32)
                .map(|dow| {
                    let idx = week * 7 + dow;
                    if idx < offset || idx >= offset + days_in_month {
                        container(Space::new()).width(Length::FillPortion(1)).into()
                    } else {
                        date_picker_cell(year, month, idx - offset + 1, today, current)
                    }
                })
                .collect();
            row(cells).spacing(LINE_GAP).into()
        })
        .collect();

    let weeks = column(week_rows).spacing(LINE_GAP);
    let grid = column![header, row(dow_cells), weeks].spacing(ITEM_GAP);

    band(grid).padding([10, 16]).into()
}

/// Builds the month header (previous / next arrows and month name) of the date picker.
fn date_picker_header<'a>(year: i32, month: u32) -> Element<'a, Message> {
    row![
        nav_arrow_btn("‹").on_press(Message::Nav(NavMsg::DatePickerMonthPrev)),
        Space::new().width(Length::Fill),
        section_heading(format!("{} {year}", month_name(month))),
        Space::new().width(Length::Fill),
        nav_arrow_btn("›").on_press(Message::Nav(NavMsg::DatePickerMonthNext)),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Builds one day button of the date picker grid.
fn date_picker_cell<'a>(
    year: i32,
    month: u32,
    day: u32,
    today: Date,
    current: Date,
) -> Element<'a, Message> {
    let Some(date) = Date::new(year, month, day) else {
        return container(Space::new()).width(Length::FillPortion(1)).into();
    };
    let is_selected = date == current;
    let is_today = date == today;
    let is_weekend = matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday);

    let txt_color = if is_selected {
        Color::WHITE
    } else if is_today {
        ACCENT
    } else if is_weekend {
        TEXT_MUTED
    } else {
        TEXT_PRIMARY
    };
    let bg = is_selected.then_some(ACCENT);
    let ring = is_today && !is_selected;

    button(
        container(name(day.to_string()).color(txt_color))
            .width(Length::Fill)
            .align_x(Alignment::Center),
    )
    .style(move |_, status: button::Status| button::Style {
        background: Some(iced::Background::Color(if let Some(c) = bg {
            c
        } else if matches!(status, button::Status::Hovered) {
            SURFACE_RAISED
        } else {
            Color::TRANSPARENT
        })),
        text_color: txt_color,
        border: iced::Border {
            color: if ring { ACCENT } else { Color::TRANSPARENT },
            width: if ring { 1.0 } else { 0.0 },
            radius: 6.0.into(),
        },
        ..Default::default()
    })
    .padding([4, 2])
    .width(Length::FillPortion(1))
    .on_press(Message::Nav(NavMsg::DatePickerSelect(date)))
    .into()
}

/// What Harvest says about an entry or the day.
fn status_badge(label: &str, color: Color) -> Container<'_, Message> {
    let border = iced::Border::default().color(color).width(1).rounded(4);
    let style = container::Style::from(with_alpha(color, 0.12)).border(border);
    let label = field_label(label).color(color).wrapping(Wrapping::None);
    container(label).style(move |_| style).padding([1, 6])
}

/// Remaining budget of the selected project under the picker, with a live
/// warning once the typed hours would push it over.
fn budget_preview_view<'a>(
    state: &'a EasyHarvest,
    form: &'a EntryForm,
) -> Option<Element<'a, Message>> {
    let (project_id, _) = form.selected_project_key?;
    let typed = easy_harvest_core::typed::hours(&form.hours_input)
        .unwrap_or(0.0)
        .max(0.0);
    // Editing: the entry's current hours are already counted as used.
    let delta = match form.original {
        Some((pid, hours)) if pid == project_id => typed - hours,
        _ => typed,
    };
    let p = crate::app::budget_preview(&state.project_tracking, project_id, delta)?;
    let left_now = p.budget_hours - p.used_hours;
    let pct = if p.budget_hours > 0.0 {
        (p.used_hours / p.budget_hours).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let after_pct = if p.budget_hours > 0.0 {
        ((p.used_hours + delta.max(0.0)) / p.budget_hours).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let bar_color = if p.remaining_after < 0.0 {
        DANGER
    } else if after_pct >= 0.8 {
        ACCENT
    } else {
        SUCCESS
    };
    let left_label = if left_now >= 0.0 {
        format!("{} left of {}", h_mm(left_now), h_mm(p.budget_hours))
    } else {
        format!("{} over {}", h_mm(-left_now), h_mm(p.budget_hours))
    };
    let mut col = column![
        row![
            caption(&p.title).width(Length::Fill),
            field_label(left_label),
        ]
        .spacing(ITEM_GAP)
        .align_y(Alignment::Center),
        progress_bar_with_marker(pct, bar_color, after_pct, 4),
    ]
    .spacing(SMALL_GAP);
    if p.remaining_after < 0.0 && delta > 0.0 {
        col = col.push(
            field_label(format!(
                "⚠ This puts {} over budget by {}",
                p.title,
                h_mm(-p.remaining_after)
            ))
            .color(DANGER),
        );
    }
    Some(container(col).padding([4, 0]).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_and_its_text_have_one_colour_for_what_is_booked() {
        for (worked, booked, text, color) in [
            // A day that is not over: less than expected, but all of it booked.
            (6.25, 6.25, "All hours booked", SUCCESS),
            (6.25, 6.0, "0:15 to book", DANGER),
            (6.25, 6.5, "0:15 overbooked", WARNING),
            (9.0, 8.5, "0:30 to book", DANGER),
        ] {
            let shown = booked_label(WorkPhase::Working, worked, booked, booked);
            assert_eq!(shown, (text.to_owned(), color), "{worked} {booked}");
        }
        // The first entry of somebody who does not record the work time.
        let first = booked_label(WorkPhase::NotStarted, 0.0, 2.5, 2.5);
        assert_eq!(first, ("2:30 booked".to_owned(), SUCCESS));
        // A free day without anything: a full green bar without a text.
        let free = booked_label(WorkPhase::NotStarted, 0.0, 0.0, 0.0);
        assert_eq!(free, (String::new(), SUCCESS));
    }
}
