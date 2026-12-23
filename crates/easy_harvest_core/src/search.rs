//! The search in a list: every word must occur, in any order, whatever its case and accents.

/// The words typed into a search field.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Search {
    words: Vec<String>,
}

/// The texts of one item of the list, made ready for a [`Search`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchText(String);

impl Search {
    /// The words of `query`; none, when nothing or only spaces were typed.
    #[must_use]
    pub fn new(query: &str) -> Self {
        Self {
            words: query.split_whitespace().map(plain).collect(),
        }
    }

    /// Whether nothing is searched for, so that everything matches.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// Whether every word occurs in `text`.
    #[must_use]
    pub fn matches(&self, text: &SearchText) -> bool {
        self.words.iter().all(|word| text.0.contains(word))
    }
}

impl SearchText {
    /// The text of all `parts`; a word is found only within one of them.
    #[must_use]
    pub fn new<'a>(parts: impl IntoIterator<Item = &'a str>) -> Self {
        // No word holds a line break.
        Self(parts.into_iter().map(|part| plain(part) + "\n").collect())
    }
}

/// `text` in lower case and without accents.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    for c in text.chars().flat_map(char::to_lowercase) {
        match base_letters(c) {
            Some(letters) => plain.push_str(letters),
            // An accent as a character of its own.
            None if ('\u{300}'..='\u{36f}').contains(&c) => {}
            None => plain.push(c),
        }
    }
    plain
}

/// The letters below the accents of a lower-case Latin letter; `None` for any other character.
fn base_letters(c: char) -> Option<&'static str> {
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' | 'ǎ' | 'ạ'..='ặ' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'ĉ' | 'ċ' | 'č' => "c",
        'ď' | 'đ' => "d",
        'è'..='ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' | 'ẹ'..='ệ' => "e",
        'ĝ' | 'ğ' | 'ġ' | 'ģ' => "g",
        'ĥ' | 'ħ' => "h",
        'ì'..='ï' | 'ĩ' | 'ī' | 'ĭ' | 'į' | 'ı' | 'ỉ' | 'ị' => "i",
        'ĵ' => "j",
        'ķ' => "k",
        'ĺ' | 'ļ' | 'ľ' | 'ł' => "l",
        'ñ' | 'ń' | 'ņ' | 'ň' => "n",
        'ò'..='ö' | 'ø' | 'ō' | 'ŏ' | 'ő' | 'ơ' | 'ọ'..='ợ' => "o",
        'œ' => "oe",
        'ŕ' | 'ŗ' | 'ř' => "r",
        'ś' | 'ŝ' | 'ş' | 'š' | 'ș' => "s",
        'ß' => "ss",
        'ţ' | 'ť' | 'ŧ' | 'ț' => "t",
        'ù'..='ü' | 'ũ' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' | 'ư' | 'ụ'..='ự' => "u",
        'ŵ' => "w",
        'ý' | 'ÿ' | 'ŷ' | 'ỳ'..='ỹ' => "y",
        'ź' | 'ż' | 'ž' => "z",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finds(query: &str, parts: &[&str]) -> bool {
        Search::new(query).matches(&SearchText::new(parts.iter().copied()))
    }

    #[test]
    fn upper_and_lower_case_do_not_matter() {
        assert!(finds("CHAMBER", &["Test Chamber 17"]));
        assert!(finds("glados", &["GLaDOS"]));
    }

    #[test]
    fn accents_do_not_matter_on_either_side() {
        for (query, text) in [
            ("zurich", "Zürich"),
            ("Zürich", "ZURICH"),
            // The accent as a character of its own.
            ("zurich", "Zu\u{308}rich"),
            ("Zu\u{308}rich", "Zürich"),
            ("geneve", "Genève"),
            ("cafe", "CAFÉ"),
            ("strasse", "Straße"),
            ("istanbul", "İstanbul"),
            ("nguyen", "Nguyễn"),
            ("coeur", "Cœur"),
        ] {
            assert!(finds(query, &[text]), "{query} in {text}");
        }
        assert!(!finds("zurich", &["Zug"]));
    }

    #[test]
    fn every_word_must_occur_in_any_order_and_in_any_part() {
        let parts = ["Test Chamber 17", "Aperture Science"];
        assert!(finds("17 aperture test", &parts));
        assert!(finds("  17\taperture ", &parts));
        assert!(!finds("17 aperture mesa", &parts));
    }

    #[test]
    fn a_word_does_not_reach_from_one_part_into_the_next() {
        assert!(!finds(
            "17aperture",
            &["Test Chamber 17", "Aperture Science"]
        ));
    }

    #[test]
    fn nothing_but_spaces_finds_everything() {
        assert!(Search::new(" \t").is_empty());
        assert!(!Search::new(" a ").is_empty());
        assert!(finds("  ", &["Test Chamber 17"]));
        assert!(finds("", &[]));
    }
}
