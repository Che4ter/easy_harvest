//! Every weight the app draws text with is one of the fonts that come with it.

use crate::app::FONTS;
use crate::ui::theme::{FONT_MEDIUM, FONT_REGULAR, FONT_SEMIBOLD};
use iced::Font;
use iced::advanced::graphics::text::cosmic_text::fontdb::Database;
use iced::advanced::graphics::text::to_attributes;

/// For a missing weight the system can have a font that looks different or is wider. Not
/// asked of the fonts of this computer, where Inter may be installed.
#[test]
fn every_weight_of_the_app_comes_with_it() {
    let mut bundled = Database::new();
    for font in FONTS {
        bundled.load_font_data(font.to_vec());
    }
    let is_bundled = |font: &Font| {
        let wanted = to_attributes(*font).weight;
        bundled.faces().any(|face| {
            let is_inter = face.families.iter().any(|(name, _)| name == "Inter");
            is_inter && face.weight == wanted
        })
    };
    for font in [FONT_REGULAR, FONT_MEDIUM, FONT_SEMIBOLD] {
        assert!(is_bundled(&font), "{font:?}");
    }
    let semibold = Font {
        weight: iced::font::Weight::Semibold,
        ..FONT_REGULAR
    };
    assert!(!is_bundled(&semibold), "then headings can have it");

    // Another weight in the code has to be in the list above.
    let theme = include_str!("../../../ui/theme.rs");
    assert_eq!(theme.matches("font::Weight::").count(), 3);
}
