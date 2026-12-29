//! The names of the data files, for whoever has to know all of them.

/// The data files besides the months in `work_days/`. The first one says which format the others
/// have, so a folder that is copied gets it first.
pub(crate) const FILES: [&str; 9] = [
    "schema.json",
    "settings.json",
    "favorites.json",
    "templates.json",
    "overtime_adjustments.json",
    "project_budgets.json",
    "team_settings.json",
    "project_tracking_layout.json",
    "employment.json",
];

/// Whether `stem` is the name of a store without `.json` and with the mark of a copy behind it:
/// `settings-PC2`, in upper or lower case.
pub(crate) fn is_marked_store(stem: &str) -> bool {
    let mut stores = FILES.iter().filter_map(|file| file.strip_suffix(".json"));
    stores.any(|store| {
        stem.split_at_checked(store.len())
            .is_some_and(|(start, mark)| start.eq_ignore_ascii_case(store) && is_mark(mark))
    })
}

/// Whether `rest` is what a sync program puts behind a name. Every one of them begins it with a
/// space or a sign, so `settings2` is another name.
pub(crate) fn is_mark(rest: &str) -> bool {
    rest.chars()
        .next()
        .is_some_and(|first| !first.is_alphanumeric())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// A store that is missing here would be left behind when the data folder is changed.
    #[test]
    fn every_store_of_the_crate_is_listed() {
        let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stores = BTreeSet::new();
        for file in std::fs::read_dir(source).unwrap() {
            let file = file.unwrap().path();
            if file.is_dir() {
                continue;
            }
            let text = std::fs::read_to_string(file).unwrap();
            for line in text.lines().map(str::trim) {
                if line.contains("const FILE_NAME: ")
                    && let Some((_, name)) = line.split_once(" = ")
                {
                    stores.insert(name.trim_matches(['"', ';']).to_owned());
                }
            }
        }
        let listed: BTreeSet<_> = FILES.iter().map(ToString::to_string).collect();
        assert_eq!(listed, stores);
    }
}
