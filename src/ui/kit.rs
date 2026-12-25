//! What the pages are made of: each word, control and surface that looks the same wherever it
//! stands. The sizes that pages need themselves are in `theme`.

mod controls;
mod surfaces;
mod words;

pub(crate) use controls::{
    CONTROL_LINE, Ground, accent_btn_style, form_buttons, ghost_btn_style, input, input_style,
    nav_arrow_btn, outline_btn, outline_btn_style, outline_color, primary_btn, refresh_btn, tab,
    toggle, toggle_active_style, toggle_inactive_style, year_switch,
};
pub(crate) use surfaces::{
    accent_card, card, card_style, card_style_bordered, list_row, list_row_style, low_row, page,
    raised_container_style, stat_chip,
};
pub(crate) use words::{
    amount, body, caption, error_line, field_label, muted, name, section_heading,
};
