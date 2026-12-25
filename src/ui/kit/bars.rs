//! Bars that show how much of something is used.

use iced::widget::{Row, Space, container, row, stack};
use iced::{Border, Color, Element, Length};

use crate::app::Message;
use crate::ui::theme::{SURFACE_RAISED, TEXT_MUTED, with_alpha};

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

/// A bar of which `pct`, from 0 to 1, is filled.
pub(crate) fn progress_bar(pct: f64, bar_color: Color, height: u16) -> Element<'static, Message> {
    stacked_progress_bar(&[(pct, bar_color)], height)
}

/// A progress bar made of several coloured segments laid out left to right.
///
/// `segments` — `(fraction of the whole bar, colour)`; fractions are clamped
/// so they sum to at most 1. Nothing is painted over the rest of the track, or its outline would
/// be gone.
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

    container(Row::with_children(cells).spacing(0))
        .style(move |_| bar_track_style(r.into()))
        .width(Length::Fill)
        .height(f32::from(height))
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
