//! What the renderer for computers without a usable graphics card (`iced_tiny_skia`) cannot draw.
//!
//! It draws only the changed parts of the window again and clips everything to them, except
//! shadows: each redraw puts the whole translucent shadow once more over what is already there,
//! also under the card and outside its scroll area. Rows darken, traces of closed cards stay.

use std::fs;
use std::path::Path;

/// Whether a line of code names a shadow, however it is set. A comment starts the line or follows
/// a space, unlike the slashes of a link.
fn has_shadow(line: &str) -> bool {
    let line = format!(" {}", line.to_lowercase());
    line.split(" //").next().unwrap().contains("shadow")
}

/// `<file>:<line>` of every shadow in the sources below `dir`.
fn shadows(dir: &Path, found: &mut Vec<String>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            shadows(&path, found);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            let source = fs::read_to_string(&path).unwrap();
            for (index, line) in source.lines().enumerate() {
                if has_shadow(line) {
                    found.push(format!("{}:{}", path.display(), index + 1));
                }
            }
        }
    }
}

#[test]
fn nothing_has_a_shadow() {
    let mut found = Vec::new();
    shadows(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
        &mut found,
    );
    assert!(
        found.is_empty(),
        "without a graphics card a shadow darkens its card with every redraw:\n{}",
        found.join("\n")
    );
}

#[test]
fn a_shadow_is_found_however_it_is_written() {
    for code in [
        "shadow: Shadow::default(),",
        "    style.shadow.color = Color::BLACK;",
        "    let card = card.shadow(soft);",
        "    Style { shadow, ..style }",
        r#"    link("https://aperture.example").shadow(soft)"#,
    ] {
        assert!(has_shadow(code), "{code}");
    }
    for comment in [
        "// no shadow",
        "    /// No shadow.",
        "let x = 1; // no shadow",
    ] {
        assert!(!has_shadow(comment), "{comment}");
    }
}
