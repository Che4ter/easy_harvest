//! Every symbol of the user interface is in the fonts that come with the app.

use crate::app::FONTS;
use crate::app::drawn::fonts;
use std::collections::BTreeSet;
use std::path::Path;

/// The characters beyond ASCII in a line of code. A comment starts the line or follows a space,
/// unlike the slashes of a link.
fn symbols_of(line: &str) -> Vec<char> {
    let line = format!(" {}", line.trim_start());
    let code = line.split(" //").next().unwrap();
    let escaped = code.split("\\u{").skip(1).map(|rest| {
        let digits = rest.split('}').next().unwrap();
        char::from_u32(u32::from_str_radix(digits, 16).unwrap()).unwrap()
    });
    let all = code.chars().chain(escaped);
    all.filter(|c| !c.is_ascii()).collect()
}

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
            found.extend(
                symbols_of(line)
                    .into_iter()
                    .map(|c| (c, name.clone().into_owned())),
            );
        }
    }
}

#[test]
fn only_a_comment_may_have_any_symbol() {
    assert_eq!(
        symbols_of(r#"link("https://a.example/ → more \u{2212}")"#),
        ['→', '−']
    );
    for comment in ["    // a → b", "/// a → b", "let x = 1; // a → b"] {
        assert!(symbols_of(comment).is_empty(), "{comment}");
    }
}

/// A symbol of another font looks different on every computer, or is an empty box.
#[test]
fn the_fonts_of_the_app_have_every_symbol() {
    let mut found = BTreeSet::new();
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    symbols(&root.join("src"), &mut found);
    // Their texts are shown too, such as errors and the notice on unsubmitted weeks.
    for package in std::fs::read_dir(root.join("crates")).unwrap() {
        symbols(&package.unwrap().path().join("src"), &mut found);
    }
    for (symbol, file) in [('▶', "entry_list.rs"), ('–', "unsubmitted.rs")] {
        assert!(found.contains(&(symbol, file.to_owned())), "{found:?}");
    }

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
