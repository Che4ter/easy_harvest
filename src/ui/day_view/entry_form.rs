//! The form for an entry, with the templates and the budget of the project.

use super::super::kit::{
    CONTROL_LINE, body, caption, error_line, field_label, large_input, large_primary_btn,
    large_quiet_btn, progress_bar_with_marker, scrolled_dropdown, section_heading, suggestion,
};
use super::super::theme::{
    ACCENT, DANGER, FONT_MEDIUM, ITEM_GAP, SMALL, SMALL_GAP, SUCCESS, SURFACE_RAISED, TEXT_MUTED,
    TEXT_PRIMARY, with_alpha,
};
use crate::app::{EasyHarvest, EntryForm, EntryMsg, Message, template_choice_message};
use easy_harvest_core::search::Search;
use easy_harvest_core::show::{h_mm, is_below_zero};
use easy_harvest_core::state::favorites::ProjectOption;
use easy_harvest_core::state::templates::split_chips;
use iced::widget::{Space, button, column, combo_box, container, row, scrollable, text_input};
use iced::{Alignment, Element, Length};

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

pub(super) fn view<'a>(state: &'a EasyHarvest, form: &'a EntryForm) -> Element<'a, Message> {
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

    let suggestion_list = super::super::vacation_tasks_view::missing_tasks(state)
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
                super::super::day_check::view(state, form),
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

    if state.is_day_known() && fill_remaining > 0.0 {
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
    // Editing: the entry's current hours are already counted as used. The field shows them in
    // minutes, which can be a little more.
    let delta = match form.original {
        Some(entry) if entry.project_key.0 == project_id && form.hours_unchanged() => 0.0,
        Some(entry) if entry.project_key.0 == project_id => typed - entry.hours,
        _ => typed,
    };
    let p = crate::app::budget_preview(
        &state.project_tracking,
        project_id,
        state.current_date,
        delta,
    )?;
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
    let is_over = is_below_zero(p.remaining_after);
    let bar_color = if is_over {
        DANGER
    } else if after_pct >= 0.8 {
        ACCENT
    } else {
        SUCCESS
    };
    let left_label = if is_below_zero(left_now) {
        format!("{} over {}", h_mm(-left_now), h_mm(p.budget_hours))
    } else {
        format!(
            "{} left of {}",
            h_mm(left_now.max(0.0)),
            h_mm(p.budget_hours)
        )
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
    if is_over && delta > 0.0 {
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
