//! The app's fonts and colour palette, shared by every view and the iced theme.

use iced::font::Family;
use iced::{Color, Font};

// ── Fonts ────────────────────────────────────────────────────────────────────

pub(crate) const FONT_REGULAR: Font = Font {
    family: Family::Name("Inter"),
    weight: iced::font::Weight::Normal,
    stretch: iced::font::Stretch::Normal,
    style: iced::font::Style::Normal,
};

pub(crate) const FONT_MEDIUM: Font = Font {
    family: Family::Name("Inter"),
    weight: iced::font::Weight::Medium,
    stretch: iced::font::Stretch::Normal,
    style: iced::font::Style::Normal,
};

/// Headings and figures. The same weight as [`FONT_MEDIUM`]: Inter comes with the app in two
/// weights, and for one that is missing Windows takes a font of its own.
pub(crate) const FONT_SEMIBOLD: Font = Font {
    family: Family::Name("Inter"),
    weight: iced::font::Weight::Medium,
    stretch: iced::font::Stretch::Normal,
    style: iced::font::Style::Normal,
};

// ── Palette ──────────────────────────────────────────────────────────────────

/// Harvest orange accent used throughout the UI.
pub(crate) const ACCENT: Color = Color {
    r: 1.0,
    g: 0.49,
    b: 0.0,
    a: 1.0,
};

pub(crate) const SURFACE: Color = Color {
    r: 0.122,
    g: 0.133,
    b: 0.173,
    a: 1.0,
};

pub(crate) const SURFACE_RAISED: Color = Color {
    r: 0.165,
    g: 0.180,
    b: 0.231,
    a: 1.0,
};

pub(crate) const SURFACE_HOVER: Color = Color {
    r: 0.200,
    g: 0.215,
    b: 0.270,
    a: 1.0,
};

pub(crate) const TEXT_PRIMARY: Color = Color {
    r: 0.886,
    g: 0.898,
    b: 0.933,
    a: 1.0,
};

pub(crate) const TEXT_MUTED: Color = Color {
    r: 0.529,
    g: 0.557,
    b: 0.647,
    a: 1.0,
};

pub(crate) const SUCCESS: Color = Color {
    r: 0.369,
    g: 0.820,
    b: 0.545,
    a: 1.0,
};

pub(crate) const DANGER: Color = Color {
    r: 0.957,
    g: 0.357,
    b: 0.412,
    a: 1.0,
};

/// Amber warning — used for "almost there" progress states.
pub(crate) const WARNING: Color = Color {
    r: 0.961,
    g: 0.620,
    b: 0.043,
    a: 1.0,
};

/// Root background — the darkest layer behind all content.
pub(crate) const BACKGROUND: Color = Color {
    r: 0.100,
    g: 0.110,
    b: 0.145,
    a: 1.0,
};
