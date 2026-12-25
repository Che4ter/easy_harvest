//! The app's fonts, colour palette and sizes, shared by every view and the iced theme.

use iced::font::Family;
use iced::{Color, Font, Padding};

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

/// Return `c` with its alpha channel replaced by `a`.
pub(crate) fn with_alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

// ── Sizes ────────────────────────────────────────────────────────────────────

/// Captions, field labels and the labels of most buttons.
pub(crate) const SMALL: f32 = 12.0;
pub(crate) const BODY: f32 = 13.0;
pub(crate) const HEADING: f32 = 14.0;
/// The year or the day a page shows.
pub(crate) const TITLE: f32 = 18.0;
/// The figures a page is about.
pub(crate) const FIGURE: f32 = 20.0;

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
/// Between the lines of one text.
pub(crate) const LINE_GAP: f32 = 2.0;
/// Between a mark and its word, and between the buttons of one choice.
pub(crate) const SMALL_GAP: f32 = 4.0;
/// Between things that belong together: the lines of a form, the buttons of a row.
pub(crate) const ITEM_GAP: f32 = 8.0;
/// A field for a day that shares its line; all of "DD.MM.YYYY" fits.
pub(crate) const DATE_FIELD_WIDTH: f32 = 110.0;
