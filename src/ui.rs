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

pub(crate) use theme::{
    ACCENT, BACKGROUND, DANGER, FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD, SUCCESS, SURFACE,
    SURFACE_HOVER, SURFACE_RAISED, TEXT_MUTED, TEXT_PRIMARY, WARNING,
};

pub(crate) use amount::{Decimals, is_negative, signed, unsigned};
use amount::{balance_color, is_nothing};
use iced::widget::{Space, button, column, container, row, stack, text, text_input};
use iced::{Alignment, Border, Color, Element, Length, Padding};

use crate::app::Message;

// ── Layout constants ────────────────────────────────────────────────────────

/// Page padding with 0 on the bottom: for pages whose last element is not a card/row
/// that could touch the window edge (otherwise use `PAGE_PADDING_END`).
pub(crate) const PAGE_PADDING: Padding = Padding {
    top: 12.0,
    right: 12.0,
    bottom: 0.0,
    left: 12.0,
};
/// Page padding for a page whose content ends the scroll area: the bottom
/// keeps the last block off the window edge.
pub(crate) const PAGE_PADDING_END: Padding = Padding {
    bottom: 12.0,
    ..PAGE_PADDING
};
/// Standard section gap between major content blocks.
pub(crate) const SECTION_GAP: f32 = 12.0;
/// Standard gap between list rows.
pub(crate) const LIST_ROW_SPACING: f32 = 4.0;
/// Spacing between a field label and its input in paired `column![label, input]` patterns.
pub(crate) const FORM_FIELD_GAP: f32 = 4.0;

// ── Date helpers ─────────────────────────────────────────────────────────────

/// Format decimal hours as `h:mm` (e.g. 6.6 → "6:36", -0.25 → "-0:15").
pub(crate) fn fmt_hm(hours: f64) -> String {
    let sign = if hours < 0.0 { "-" } else { "" };
    let total_mins = easy_harvest_core::state::work_day::hours_to_minutes(hours.abs());
    let h = total_mins / 60;
    let m = total_mins % 60;
    format!("{sign}{h}:{m:02}")
}

pub(crate) fn month_name(m: u32) -> &'static str {
    match m {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

pub fn month_abbr(m: u32) -> &'static str {
    match m {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

// ── Time helpers ──────────────────────────────────────────────────────────────

/// Convert decimal hours to "H:MM" string (e.g. 2.5 → "2:30").
/// Always non-negative; delegates to `fmt_hm` which handles the arithmetic.
pub(crate) fn format_hhmm(hours: f64) -> String {
    fmt_hm(hours)
}

/// Parse a time string that is either "H:MM" or a decimal number.
/// Returns `None` if the value is ≤ 0, not finite or unparseable.
pub(crate) fn parse_hours(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    if let Some((h, m)) = s.split_once(':') {
        let h: f64 = h.parse().ok()?;
        let m: f64 = m.parse().ok()?;
        if !(0.0..60.0).contains(&m) {
            return None;
        }
        let v = h + m / 60.0;
        return (v > 0.0 && v.is_finite()).then_some(v);
    }
    let v: f64 = s.parse().ok()?;
    (v > 0.0 && v.is_finite()).then_some(v)
}

// ── Shared style functions ────────────────────────────────────────────────────

/// Return `c` with its alpha channel replaced by `a`.
pub(crate) fn with_alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

pub(crate) fn field_label<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(label)
        .font(FONT_MEDIUM)
        .size(12)
        .color(TEXT_MUTED)
        .into()
}

pub(crate) fn caption<'a>(content: impl std::fmt::Display) -> iced::widget::Text<'a> {
    text(content.to_string())
        .font(FONT_REGULAR)
        .size(12)
        .color(TEXT_MUTED)
}

/// Standard `SURFACE_RAISED` container background with the given corner radius.
pub(crate) fn raised_container_style(radius: f32) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) fn input_style(theme: &iced::Theme, status: text_input::Status) -> text_input::Style {
    let palette = theme.extended_palette();
    let base = text_input::default(theme, status);
    text_input::Style {
        background: iced::Background::Color(BACKGROUND),
        border: Border {
            color: if matches!(status, text_input::Status::Focused { .. }) {
                ACCENT
            } else {
                palette.background.strong.color
            },
            width: 1.5,
            radius: 8.0.into(),
        },
        value: base.value,
        placeholder: base.placeholder,
        selection: base.selection,
        icon: base.icon,
    }
}

pub(crate) fn accent_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.85,
        button::Status::Pressed => 0.7,
        _ => 1.0,
    };
    button::Style {
        background: Some(iced::Background::Color(with_alpha(ACCENT, alpha))),
        text_color: Color::WHITE,
        border: Border {
            radius: 8.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

// ── Shared widgets ────────────────────────────────────────────────────────────

pub(crate) fn ghost_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(iced::Background::Color(match status {
            button::Status::Hovered => Color {
                r: SURFACE_RAISED.r + 0.04,
                g: SURFACE_RAISED.g + 0.04,
                b: SURFACE_RAISED.b + 0.04,
                a: 1.0,
            },
            _ => Color::TRANSPARENT,
        })),
        text_color: TEXT_MUTED,
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Completely transparent button — no border, no bg, no padding side-effects.
pub(crate) fn plain_btn_style(_: &iced::Theme, _: button::Status) -> button::Style {
    button::Style {
        background: None,
        ..Default::default()
    }
}

/// Track behind every progress bar: raised surface plus a faint outline so an
/// empty (0 %) bar is still visible on card backgrounds.
fn bar_track_style(radius: iced::border::Radius) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        border: Border {
            color: with_alpha(TEXT_MUTED, 0.35),
            width: 1.0,
            radius,
        },
        ..Default::default()
    }
}

/// Thousandths of a bar, for `FillPortion`: `fraction * 1000` truncated and
/// clamped to `0..=1000` (infinity gives 1000); NaN gives 0.
fn permille(fraction: f64) -> u16 {
    // `Duration` is the std route from a non-negative `f64` to an integer
    // without an `as` cast; `as_secs` truncates.
    std::time::Duration::try_from_secs_f64((fraction * 1000.0).clamp(0.0, 1000.0))
        .map_or(0, |d| u16::try_from(d.as_secs()).unwrap_or(1000))
}

/// A proportional progress bar built from two `FillPortion` containers.
///
/// `pct` — fill fraction in `[0.0, 1.0]`.
/// `bar_color` — colour of the filled segment.
/// `height` — track height in logical pixels.
pub(crate) fn progress_bar(pct: f64, bar_color: Color, height: u16) -> Element<'static, Message> {
    let fill_portions = permille(pct);
    let empty_portions = 1000u16.saturating_sub(fill_portions);
    let radius = (f32::from(height) / 2.0).into();

    let fill: Element<Message> = if fill_portions > 0 {
        container(Space::new())
            .style(move |_: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(bar_color)),
                border: Border {
                    radius,
                    ..Default::default()
                },
                ..Default::default()
            })
            .width(Length::FillPortion(fill_portions))
            .height(f32::from(height))
            .into()
    } else {
        Space::new()
            .width(Length::FillPortion(1))
            .height(Length::FillPortion(1))
            .into()
    };

    let empty: Element<Message> = if empty_portions > 0 {
        container(Space::new())
            .style(move |_: &iced::Theme| container::Style {
                background: Some(iced::Background::Color(SURFACE_RAISED)),
                border: Border {
                    radius,
                    ..Default::default()
                },
                ..Default::default()
            })
            .width(Length::FillPortion(empty_portions))
            .height(f32::from(height))
            .into()
    } else {
        Space::new()
            .width(Length::FillPortion(1))
            .height(Length::FillPortion(1))
            .into()
    };

    container(row![fill, empty].spacing(0))
        .style(move |_| bar_track_style(radius))
        .width(Length::Fill)
        .height(f32::from(height))
        .into()
}

/// Per-person segment colours of stacked budget bars, in segment order.
/// Chosen to read on the dark surfaces and stay distinct from `DANGER`.
pub(crate) const SPLIT_PALETTE: [Color; 4] = [
    Color {
        r: 0.376,
        g: 0.647,
        b: 0.980,
        a: 1.0,
    }, // sky blue
    Color {
        r: 0.655,
        g: 0.545,
        b: 0.980,
        a: 1.0,
    }, // violet
    Color {
        r: 0.176,
        g: 0.831,
        b: 0.749,
        a: 1.0,
    }, // teal
    Color {
        r: 0.984,
        g: 0.749,
        b: 0.141,
        a: 1.0,
    }, // amber
];

/// Colour of the aggregated "Others" segment — muted grey.
pub(crate) const OTHERS_COLOR: Color = Color {
    r: 0.420,
    g: 0.447,
    b: 0.525,
    a: 1.0,
};

/// A progress bar made of several coloured segments laid out left to right.
///
/// `segments` — `(fraction of the whole bar, colour)`; fractions are clamped
/// so they sum to at most 1. The remaining track uses the same empty style as
/// [`progress_bar`].
pub(crate) fn stacked_progress_bar(
    segments: &[(f64, Color)],
    height: u16,
) -> Element<'static, Message> {
    let r = f32::from(height) / 2.0;
    let mut used: u16 = 0;
    let mut parts: Vec<(u16, Color)> = Vec::with_capacity(segments.len());
    for &(fraction, color) in segments {
        let portions = permille(fraction).min(1000 - used);
        if portions > 0 {
            parts.push((portions, color));
            used += portions;
        }
    }
    let last = parts.len().saturating_sub(1);
    let mut cells: Vec<Element<Message>> = parts
        .into_iter()
        .enumerate()
        .map(|(i, (portions, color))| {
            let left = if i == 0 { r } else { 0.0 };
            let right = if i == last { r } else { 0.0 };
            let radius = iced::border::Radius {
                top_left: left,
                top_right: right,
                bottom_right: right,
                bottom_left: left,
            };
            container(Space::new())
                .style(move |_: &iced::Theme| container::Style {
                    background: Some(iced::Background::Color(color)),
                    border: Border {
                        radius,
                        ..Default::default()
                    },
                    ..Default::default()
                })
                .width(Length::FillPortion(portions))
                .height(f32::from(height))
                .into()
        })
        .collect();
    let empty_portions = 1000 - used;
    if empty_portions > 0 {
        cells.push(
            Space::new()
                .width(Length::FillPortion(empty_portions))
                .height(f32::from(height))
                .into(),
        );
    }

    container(iced::widget::Row::with_children(cells).spacing(0))
        .style(move |_| bar_track_style(r.into()))
        .width(Length::Fill)
        .height(f32::from(height))
        .into()
}

/// Small muted outline chip, e.g. "Manual" next to a card title.
pub(crate) fn badge<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    badge_in(label, TEXT_MUTED)
}

/// [`badge`] that takes its place without being seen.
pub(crate) fn unseen_badge<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    badge_in(label, Color::TRANSPARENT)
}

fn badge_in<'a>(label: impl text::IntoFragment<'a>, color: Color) -> Element<'a, Message> {
    container(text(label).font(FONT_MEDIUM).size(11).color(color))
        .style(move |_: &iced::Theme| container::Style {
            border: Border {
                color: with_alpha(color, color.a * 0.5),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .padding([1, 6])
        .into()
}

/// Like [`progress_bar`] but with a thin vertical tick at `marker_pct` to show
/// a secondary threshold (e.g. the daily expected-hours target on a booking bar).
///
/// The tick is rendered as a 2 px white overlay using a `stack`.
pub(crate) fn progress_bar_with_marker(
    pct: f64,
    bar_color: Color,
    marker_pct: f64,
    height: u16,
) -> Element<'static, Message> {
    let base = progress_bar(pct, bar_color, height);

    // Only draw the tick when the marker falls strictly inside the bar
    // (no tick at 0 % or 100 % — it would be invisible or redundant).
    let marker_pct = marker_pct.clamp(0.0, 1.0);
    if marker_pct <= 0.01 || marker_pct >= 0.99 {
        return base;
    }

    // Split the overlay row into left-space / 2px-tick / right-space using
    // FillPortion.  The 2 px tick is fixed-width, so the portions distribute
    // the remaining width — good enough for a visual indicator.
    let left_p = permille(marker_pct);
    let right_p = 1000u16.saturating_sub(left_p);

    let tick: Element<Message> = container(Space::new())
        .style(|_: &iced::Theme| container::Style {
            background: Some(iced::Background::Color(Color {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.45,
            })),
            ..Default::default()
        })
        .width(2)
        .height(f32::from(height))
        .into();

    let overlay: Element<Message> = row![
        Space::new().width(Length::FillPortion(left_p)),
        tick,
        Space::new().width(Length::FillPortion(right_p)),
    ]
    .into();

    stack![base, overlay].width(Length::Fill).into()
}

/// The height a row keeps free for [`delete_chip_btn`], also when it has none.
pub(crate) const DELETE_CHIP_HEIGHT: f32 = 21.0;

/// Small "×" delete button with DANGER hover.
pub(crate) fn delete_chip_btn(msg: Message) -> Element<'static, Message> {
    button(text("×").font(FONT_MEDIUM).size(13).color(TEXT_MUTED))
        .style(|_, status| button::Style {
            background: Some(iced::Background::Color(match status {
                button::Status::Hovered => with_alpha(DANGER, 0.15),
                _ => Color::TRANSPARENT,
            })),
            text_color: match status {
                button::Status::Hovered => DANGER,
                _ => TEXT_MUTED,
            },
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .padding([2, 7])
        .on_press(msg)
        .into()
}

pub(crate) fn suggestion_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => SURFACE_HOVER,
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(iced::Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            radius: 4.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

// ── Shared button styles ─────────────────────────────────────────────────────

pub(crate) fn outline_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let hovered = matches!(status, button::Status::Hovered);
    button::Style {
        background: Some(iced::Background::Color(if hovered {
            Color {
                r: SURFACE_RAISED.r + 0.03,
                g: SURFACE_RAISED.g + 0.03,
                b: SURFACE_RAISED.b + 0.03,
                a: 1.0,
            }
        } else {
            Color::TRANSPARENT
        })),
        text_color: TEXT_MUTED,
        border: Border {
            color: SURFACE_RAISED,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    }
}

pub(crate) fn danger_btn_style(_: &iced::Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.85,
        button::Status::Pressed => 0.7,
        _ => 1.0,
    };
    button::Style {
        background: Some(iced::Background::Color(with_alpha(DANGER, alpha))),
        text_color: Color::WHITE,
        border: Border {
            radius: 6.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) fn toggle_active_style(radius: f32) -> button::Style {
    button::Style {
        background: Some(iced::Background::Color(ACCENT)),
        text_color: Color::WHITE,
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

pub(crate) fn toggle_inactive_style(radius: f32) -> button::Style {
    button::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        text_color: TEXT_MUTED,
        border: Border {
            radius: radius.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

// ── Button factories ─────────────────────────────────────────────────────────

/// Regular primary — `FONT_SEMIBOLD` 13, white on accent, padding [8, 18].
pub(crate) fn primary_btn<'a>(label: impl text::IntoFragment<'a>) -> button::Button<'a, Message> {
    button(text(label).font(FONT_SEMIBOLD).size(13).color(Color::WHITE))
        .style(accent_btn_style)
        .padding([8, 18])
}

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

/// Navigation arrow — `FONT_MEDIUM` 14, `TEXT_MUTED`, ghost bg, padding [4, 10].
pub(crate) fn nav_arrow_btn(glyph: &str) -> button::Button<'_, Message> {
    button(text(glyph).font(FONT_MEDIUM).size(14).color(TEXT_MUTED))
        .style(ghost_btn_style)
        .padding([4, 10])
}

/// Refresh button — `FONT_MEDIUM` 13, `TEXT_MUTED`, ghost bg, padding [4, 10].
pub(crate) fn refresh_btn(label: &str) -> button::Button<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(13).color(TEXT_MUTED))
        .style(ghost_btn_style)
        .padding([4, 10])
}

/// Outline button — `FONT_MEDIUM` 13, `TEXT_MUTED`, bordered, padding [9, 16].
pub(crate) fn outline_btn(label: &str) -> button::Button<'_, Message> {
    button(text(label).font(FONT_MEDIUM).size(13).color(TEXT_MUTED))
        .style(outline_btn_style)
        .padding([9, 16])
}

/// Compact outline button — `FONT_MEDIUM` 12, `TEXT_MUTED`, bordered, padding [8, 12].
pub(crate) fn outline_btn_sm<'a>(
    label: impl text::IntoFragment<'a>,
) -> button::Button<'a, Message> {
    button(text(label).font(FONT_MEDIUM).size(12).color(TEXT_MUTED))
        .style(outline_btn_style)
        .padding([8, 12])
}

/// [`outline_btn_sm`] with a border that is visible on a card.
pub(crate) fn card_btn_sm<'a>(label: impl text::IntoFragment<'a>) -> button::Button<'a, Message> {
    on_card(outline_btn_sm(label))
}

/// [`card_btn_sm`] with a label of `width`, for a button that takes the place of another one.
pub(crate) fn card_btn_sm_wide(label: &str, width: f32) -> button::Button<'_, Message> {
    let label = text(label).font(FONT_MEDIUM).size(12).color(TEXT_MUTED);
    on_card(button(label.width(width).align_x(Alignment::Center)).padding([8, 12]))
}

fn on_card(button: button::Button<'_, Message>) -> button::Button<'_, Message> {
    button.style(|theme, status| {
        let style = outline_btn_style(theme, status);
        let border = style.border.color(with_alpha(TEXT_MUTED, 0.5));
        button::Style { border, ..style }
    })
}

/// Section heading — `FONT_SEMIBOLD` 14, `TEXT_PRIMARY`.
pub(crate) fn section_heading<'a>(title: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(title)
        .font(FONT_SEMIBOLD)
        .size(14)
        .color(TEXT_PRIMARY)
        .into()
}

/// Suggestion dropdown container style — SURFACE bg, 8px radius, 1px border.
pub(crate) fn dropdown_container_style(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE)),
        border: Border {
            radius: 8.0.into(),
            color: Color {
                r: 0.165,
                g: 0.180,
                b: 0.231,
                a: 1.0,
            },
            width: 1.0,
        },
        ..Default::default()
    }
}

/// Card container style — `SURFACE_RAISED` bg, rounded.
///
/// Nothing has a shadow: without a graphics card it is drawn wrongly
/// (`tests/software_renderer.rs`).
pub(crate) fn card_style(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        border: Border {
            radius: 10.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

/// Card style with an additional coloured border — used for highlighted form cards.
pub(crate) fn card_style_bordered(border_color: Color) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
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

/// List row container style — `SURFACE_RAISED` bg, 8px radius.
pub(crate) fn list_row_style(_: &iced::Theme) -> container::Style {
    container::Style {
        background: Some(iced::Background::Color(SURFACE_RAISED)),
        border: Border {
            radius: 8.0.into(),
            ..Default::default()
        },
        ..Default::default()
    }
}

// ── Shared widget builders ───────────────────────────────────────────────────

/// A compact stats chip with a coloured value, subtitle, and muted label.
pub(crate) fn stat_chip(
    label: &str,
    value: String,
    subtitle: String,
    color: Color,
) -> Element<'_, Message> {
    container(
        column![
            text(value).font(FONT_SEMIBOLD).size(20).color(color),
            text(subtitle).font(FONT_REGULAR).size(12).color(color),
            caption(label),
        ]
        .spacing(2)
        .align_x(Alignment::Center),
    )
    .style(|_| raised_container_style(8.0))
    .padding([10, 16])
    .center_x(Length::Fill)
    .into()
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // --- permille ---

    #[test]
    fn permille_truncates_and_clamps() {
        assert_eq!(permille(0.0), 0);
        assert_eq!(permille(0.0005), 0);
        assert_eq!(permille(0.0015), 1);
        assert_eq!(permille(0.5), 500);
        assert_eq!(permille(1.0), 1000);
        assert_eq!(permille(7.5), 1000);
        assert_eq!(permille(-0.3), 0);
        assert_eq!(permille(f64::NAN), 0);
        assert_eq!(permille(f64::INFINITY), 1000);
    }

    // --- format_hhmm ---

    #[test]
    fn format_hhmm_whole_hours() {
        assert_eq!(format_hhmm(0.0), "0:00");
        assert_eq!(format_hhmm(1.0), "1:00");
        assert_eq!(format_hhmm(8.0), "8:00");
    }

    #[test]
    fn format_hhmm_half_hours() {
        assert_eq!(format_hhmm(0.5), "0:30");
        assert_eq!(format_hhmm(2.5), "2:30");
    }

    #[test]
    fn format_hhmm_quarter_hours() {
        assert_eq!(format_hhmm(1.25), "1:15");
        assert_eq!(format_hhmm(1.75), "1:45");
    }

    #[test]
    fn format_hhmm_arbitrary_decimals() {
        // 7.75h = 7:45
        assert_eq!(format_hhmm(7.75), "7:45");
        // 0.1h = 6 minutes
        assert_eq!(format_hhmm(0.1), "0:06");
    }

    #[test]
    fn format_hhmm_large_values() {
        assert_eq!(format_hhmm(12.0), "12:00");
        assert_eq!(format_hhmm(100.5), "100:30");
    }

    // --- parse_hours ---

    #[test]
    fn parse_hours_decimal() {
        assert_eq!(parse_hours("2.5"), Some(2.5));
        assert_eq!(parse_hours("8"), Some(8.0));
        assert_eq!(parse_hours("0.25"), Some(0.25));
    }

    #[test]
    fn parse_hours_comma_decimal() {
        assert_eq!(parse_hours("2,5"), Some(2.5));
        assert_eq!(parse_hours("7,75"), Some(7.75));
    }

    #[test]
    fn parse_hours_hhmm_format() {
        assert_eq!(parse_hours("2:30"), Some(2.5));
        assert_eq!(parse_hours("1:15"), Some(1.25));
        assert_eq!(parse_hours("0:45"), Some(0.75));
        assert_eq!(parse_hours("8:00"), Some(8.0));
    }

    #[test]
    fn parse_hours_trims_whitespace() {
        assert_eq!(parse_hours("  2.5  "), Some(2.5));
        assert_eq!(parse_hours(" 1:30 "), Some(1.5));
    }

    #[test]
    fn parse_hours_rejects_zero_and_negative() {
        assert_eq!(parse_hours("0"), None);
        assert_eq!(parse_hours("0.0"), None);
        assert_eq!(parse_hours("-1"), None);
        assert_eq!(parse_hours("0:00"), None);
    }

    #[test]
    fn parse_hours_rejects_invalid_minutes() {
        assert_eq!(parse_hours("1:60"), None);
        assert_eq!(parse_hours("1:99"), None);
        assert_eq!(parse_hours("1:-5"), None);
    }

    #[test]
    fn parse_hours_rejects_garbage() {
        assert_eq!(parse_hours("abc"), None);
        assert_eq!(parse_hours(""), None);
        assert_eq!(parse_hours("::"), None);
        assert_eq!(parse_hours("1:2:3"), None);
        assert_eq!(parse_hours("é:30"), None);
        assert_eq!(parse_hours("1:é"), None);
        assert_eq!(parse_hours("é"), None);
    }

    #[test]
    fn parse_hours_roundtrip_with_format() {
        // format_hhmm(2.5) = "2:30", parse_hours("2:30") = 2.5
        let original = 2.5;
        let formatted = format_hhmm(original);
        let parsed = parse_hours(&formatted).unwrap();
        assert!((parsed - original).abs() < 1e-9);
    }

    #[test]
    fn parse_hours_sub_hour_hhmm() {
        // h=0, valid minutes — should return fractional hours, not be rejected
        assert_eq!(parse_hours("0:30"), Some(0.5));
        assert_eq!(parse_hours("0:15"), Some(0.25));
        assert_eq!(parse_hours("0:01"), Some(1.0 / 60.0));
    }

    // --- fmt_hm negative values ---

    #[test]
    fn fmt_hm_negative() {
        assert_eq!(fmt_hm(-2.5), "-2:30");
        assert_eq!(fmt_hm(-0.25), "-0:15");
        assert_eq!(fmt_hm(-8.0), "-8:00");
    }

    #[test]
    fn fmt_hm_positive_unchanged() {
        // Positive values must not get a sign prefix.
        assert_eq!(fmt_hm(1.5), "1:30");
        assert_eq!(fmt_hm(0.0), "0:00");
    }
}
