//! Every symbol of the user interface is in the fonts that come with the app.

use crate::app::FONTS;
use crate::app::drawn::fonts;
use std::collections::BTreeSet;
use std::path::Path;

/// The characters beyond ASCII in the code below `dir`, without comments and test files, and
/// where each is.
fn symbols(dir: &Path, found: &mut BTreeSet<(char, String)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if name.starts_with("tests") {
            continue;
        }
        if path.is_dir() {
            symbols(&path, found);
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let code = source.split("#[cfg(test)]\nmod tests {").next().unwrap();
        for line in code.lines() {
            let line = line.split("//").next().unwrap();
            let escaped = line.split("\\u{").skip(1).map(|rest| {
                let digits = rest.split('}').next().unwrap();
                char::from_u32(u32::from_str_radix(digits, 16).unwrap()).unwrap()
            });
            let beyond = line.chars().chain(escaped).filter(|c| !c.is_ascii());
            found.extend(beyond.map(|c| (c, name.clone().into_owned())));
        }
    }
}

/// A symbol of another font looks different on every computer, or is an empty box.
#[test]
fn the_fonts_of_the_app_have_every_symbol() {
    let mut found = BTreeSet::new();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    symbols(&source, &mut found);
    assert!(found.iter().any(|(c, _)| *c == '▶'), "{found:?}");

    // Not held during the assertion: a failure would take the other tests of a view with it.
    let missing: Vec<_> = {
        let mut fonts = fonts();
        let fonts = fonts.raw();
        let inter: Vec<_> = fonts
            .db()
            .faces()
            .filter(|face| face.families.iter().any(|(name, _)| name == "Inter"))
            .map(|face| (face.id, face.weight))
            .collect();
        assert!(inter.len() >= FONTS.len());
        inter
            .into_iter()
            .flat_map(|(id, weight)| {
                let font = fonts.get_font(id, weight).unwrap();
                let characters = font.as_swash().charmap();
                let missing = found.iter().filter(move |(c, _)| characters.map(*c) == 0);
                missing.cloned().collect::<Vec<_>>()
            })
            .collect()
    };
    assert!(missing.is_empty(), "{missing:?}");
}
