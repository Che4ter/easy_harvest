mod date_picker;
mod entry_form;
mod entry_list;
mod work_day;

use super::kit::{caption, field_label, nav_arrow_btn, progress_bar_with_marker};
use super::theme::{
    ACCENT, BODY, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, ITEM_GAP, LINE_GAP, SUCCESS,
    SURFACE, SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY, TITLE, WARNING, with_alpha,
};
use crate::app::{EasyHarvest, Message, NavMsg};
use easy_harvest_core::models::TimeEntry;
use easy_harvest_core::show::{h_mm, month_name};
use easy_harvest_core::state::work_day::{WorkPhase, hours_to_book};
use iced::widget::text::{Text, Wrapping};
use iced::widget::{Button, Container, Space, button, column, container, row, text};
use iced::{Alignment, Color, Element, Length};

pub(crate) fn view(state: &EasyHarvest) -> Element<'_, Message> {
    let header = date_header(state);
    let body = match state.entry_form.as_ref() {
        Some(form) => entry_form::view(state, form),
        None => entry_list::view(state),
    };

    // One part: what comes and goes here must not move the form, whose fields would lose their
    // focus.
    let mut above = column![];

    if state.impersonating.is_none() {
        above = above.push(hours_summary(state));
        above = above.push(work_day::view(state));
    }
    above = above.push(super::running_notice::view(state));

    if state.date_picker.open {
        above = above.push(date_picker::view(state));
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

    // Left label: how long you've actually been working.
    let (worked_text, font, worked_color) = if phase == WorkPhase::NotStarted {
        ("Not started".to_owned(), FONT_REGULAR, TEXT_MUTED)
    } else {
        let worked = format!("{} worked", h_mm(worked_h));
        (worked, FONT_MEDIUM, TEXT_PRIMARY)
    };
    let worked_label = text(worked_text).font(font).size(BODY).color(worked_color);

    let (booked_text, color) = if state.is_day_known() {
        booked_label(phase, worked_h, booked, booked_work)
    } else {
        // The place of the entries says why.
        (String::new(), TEXT_MUTED)
    };
    let right_label = field_label(booked_text).color(color);

    let labels = row![worked_label, Space::new().width(Length::Fill), right_label,]
        .align_y(Alignment::Center);

    let bar = expected.map(|expected| {
        // At least `expected`, or all worked time and vacation if longer.
        let target = (worked_h + booked - booked_work).max(expected);
        let share_of_target = |hours: f64| {
            if target > 0.0 {
                (hours / target).min(1.0)
            } else {
                1.0
            }
        };
        // The tick is the daily target, where more than that is worked.
        progress_bar_with_marker(share_of_target(booked), color, share_of_target(expected), 6)
    });
    strip(column![labels, bar].spacing(ITEM_GAP)).into()
}

/// What the booked hours are against the worked ones, and the colour of the text and the bar.
///
/// Only `booked_work`, the part without vacation, is compared. A day that is not over is no warning.
/// Without recorded work time there is nothing to compare with: the text is the sum, if any.
fn booked_label(phase: WorkPhase, worked: f64, booked: f64, booked_work: f64) -> (String, Color) {
    let to_book = hours_to_book(worked, booked_work);
    if phase == WorkPhase::NotStarted {
        let has_hours = booked >= 0.01;
        let sum = has_hours.then(|| format!("{} booked", h_mm(booked)));
        (sum.unwrap_or_default(), SUCCESS)
    } else if to_book > 0.0 {
        (format!("{} to book", h_mm(to_book)), DANGER)
    } else if to_book < 0.0 {
        (format!("{} overbooked", h_mm(-to_book)), WARNING)
    } else {
        ("All hours booked".to_owned(), SUCCESS)
    }
}

/// What Harvest says about an entry or the day.
fn status_badge(label: &str, color: Color) -> Container<'_, Message> {
    let border = iced::Border::default().color(color).width(1).rounded(4);
    let style = container::Style::from(with_alpha(color, 0.12)).border(border);
    let label = field_label(label).color(color).wrapping(Wrapping::None);
    container(label).style(move |_| style).padding([1, 6])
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
