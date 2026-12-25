mod amount;
pub(crate) mod billable_view;
pub(crate) mod bookings_view;
mod carryover_view;
mod connect_view;
pub(crate) mod data_folder_view;
mod day_check;
pub(crate) mod day_view;
mod delete_question;
mod extra_vacation_view;
mod kit;
mod member_card_view;
mod pensum_view;
mod project_picker;
pub(crate) mod project_tracking_view;
mod running_notice;
mod search_field;
pub(crate) mod settings_view;
mod setup_view;
mod start_view;
pub(crate) mod stats_view;
pub(crate) mod team_view;
mod templates_view;
mod theme;
pub(crate) mod update_channel_view;
mod vacation_tasks_view;
pub(crate) mod vacation_view;

pub(crate) use kit::{
    CONTROL_LINE, Ground, accent_btn_style, badge, caption, card_style, card_style_bordered,
    delete_chip_btn, dropdown_container_style, field_label, ghost_btn_style, input, input_style,
    list_row_style, nav_arrow_btn, outline_btn, outline_btn_style, outline_color, primary_btn,
    progress_bar_with_marker, refresh_btn, section_heading, suggestion_btn_style, toggle,
    toggle_active_style, toggle_inactive_style,
};
pub(crate) use theme::{
    ACCENT, BACKGROUND, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, FORM_FIELD_GAP, ITEM_GAP,
    LINE_GAP, LIST_ROW_SPACING, PAGE_PADDING, PAGE_PADDING_END, SECTION_GAP, SUCCESS, SURFACE,
    SURFACE_HOVER, SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY, WARNING, with_alpha,
};

use amount::balance_color;
use iced::widget::{button, container, text};
use iced::{Alignment, Border, Color};

use crate::app::Message;

// ── Shared widgets ────────────────────────────────────────────────────────────

/// Completely transparent button — no border, no bg, no padding side-effects.
pub(crate) fn plain_btn_style(_: &iced::Theme, _: button::Status) -> button::Style {
    button::Style {
        background: None,
        ..Default::default()
    }
}

// ── Button factories ─────────────────────────────────────────────────────────
// For the pages that do not take their controls from `kit` yet.

/// Large primary — `FONT_SEMIBOLD` 14, white on accent, padding [10, 20].
pub(crate) fn primary_btn_lg(label: &str) -> button::Button<'_, Message> {
    button(text(label).font(FONT_SEMIBOLD).size(14).color(Color::WHITE))
        .style(accent_btn_style)
        .padding([10, 20])
}

/// Compact ghost — `FONT_MEDIUM` 12, custom color, transparent bg, padding [3, 8].
pub(crate) fn compact_ghost_btn(label: &str, color: Color) -> button::Button<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(12).color(color))
        .style(ghost_btn_style)
        .padding([3, 8])
}

/// Large ghost — `FONT_MEDIUM` 14, `TEXT_MUTED`, padding [10, 16].
pub(crate) fn ghost_btn_lg(label: &str) -> button::Button<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(14).color(TEXT_MUTED))
        .style(ghost_btn_style)
        .padding([10, 16])
}

/// [`outline_btn`] on the page.
pub(crate) fn outline_btn_sm<'a>(
    label: impl text::IntoFragment<'a>,
) -> button::Button<'a, Message> {
    outline_btn(label, Ground::Page)
}

/// [`outline_btn`] on a card.
pub(crate) fn card_btn_sm<'a>(label: impl text::IntoFragment<'a>) -> button::Button<'a, Message> {
    outline_btn(label, Ground::Card)
}

/// [`card_btn_sm`] with a label of `width`, for a button that takes the place of another one.
pub(crate) fn card_btn_sm_wide(label: &str, width: f32) -> button::Button<'_, Message> {
    let label = text(label).font(FONT_MEDIUM).size(12).color(TEXT_MUTED);
    let label = label.line_height(CONTROL_LINE).width(width);
    on_card(button(label.align_x(Alignment::Center)).padding([8, 12]))
}

pub(crate) fn on_card(button: button::Button<'_, Message>) -> button::Button<'_, Message> {
    button.style(|theme, status| {
        let style = outline_btn_style(theme, status);
        let border = style.border.color(outline_color(Ground::Card));
        button::Style { border, ..style }
    })
}

/// Accent-tinted chip container — ACCENT background and border at the given opacity levels.
pub(crate) fn accent_chip_style(bg_alpha: f32, border_alpha: f32) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(with_alpha(ACCENT, bg_alpha))),
        border: Border {
            color: with_alpha(ACCENT, border_alpha),
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

/// Flat `SURFACE` strip with a subtle `SURFACE_RAISED` border — used for day-view
/// progress/work-day panels.
pub(crate) fn strip_style(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE)),
        border: Border {
            color: SURFACE_RAISED,
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}
