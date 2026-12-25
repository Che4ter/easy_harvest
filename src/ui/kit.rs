//! What the pages are made of: each word, control and surface that looks the same wherever it
//! stands. The sizes that pages need themselves are in `theme`.

mod controls;
mod surfaces;
mod words;

pub(crate) use controls::{
    accent_btn_style, ghost_btn_style, input_style, outline_btn_style, refresh_btn, tab,
    toggle_active_style, toggle_inactive_style, year_switch,
};
pub(crate) use surfaces::{
    card_style, card_style_bordered, list_row, list_row_style, page, raised_container_style,
    stat_chip,
};
pub(crate) use words::{amount, caption, field_label, muted, name, section_heading};
