//! What the pages are made of: each word, control and surface that looks the same wherever it
//! stands. The sizes that pages need themselves are in `theme`.

mod bars;
mod controls;
mod surfaces;
mod words;

pub(crate) use bars::{progress_bar, progress_bar_with_marker, stacked_progress_bar};
pub(crate) use controls::{
    CONTROL_LINE, DELETE_CHIP_HEIGHT, DELETE_CHIP_WIDTH, Ground, delete_chip_btn, form_buttons,
    input, input_style, large_input, large_primary_btn, large_quiet_btn, nav_arrow_btn,
    outline_btn, outline_btn_style, outline_color, outlined, primary_btn, refresh_btn, small_btn,
    small_input, suggestion, tab, toggle, toggle_active_style, toggle_inactive_style, year_switch,
};
pub(crate) use surfaces::{
    accent_card, accent_chip_style, badge, card, dot, dropdown, inner_card, inner_row, list_row,
    low_row, page, raised_container_style, scrolled_dropdown, stat_chip, unseen_badge,
};
pub(crate) use words::{
    amount, body, caption, error_line, field_label, muted, name, section_heading,
};
