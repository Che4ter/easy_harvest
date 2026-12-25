//! What the pages are made of: each word, control and surface that looks the same wherever it
//! stands. The sizes that pages need themselves are in `theme`.

mod bars;
mod controls;
mod surfaces;
mod words;

pub(crate) use bars::{progress_bar, progress_bar_with_marker, stacked_progress_bar};
pub(crate) use controls::{
    CONTROL_LINE, DELETE_CHIP_HEIGHT, Ground, accent_btn_style, delete_chip_btn, form_buttons,
    ghost_btn_style, input, input_style, nav_arrow_btn, outline_btn, outline_btn_style,
    outline_color, outlined, primary_btn, refresh_btn, small_btn, suggestion, suggestion_btn_style,
    tab, toggle, toggle_active_style, toggle_inactive_style, year_switch,
};
pub(crate) use surfaces::{
    accent_card, accent_chip_style, badge, card, card_style, dropdown, dropdown_container_style,
    inner_card, inner_row, list_row, list_row_style, low_row, page, raised_container_style,
    scrolled_dropdown, stat_chip, unseen_badge,
};
pub(crate) use words::{
    amount, body, caption, error_line, field_label, muted, name, section_heading,
};
