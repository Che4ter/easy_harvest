//! `templates.json` in the data folder.

use std::path::Path;

use super::StoreError;
use super::io::CorruptFile;
use easy_harvest_core::state::templates::Templates;

/// Load the templates from `templates.json` in `data_dir`, or the defaults when the file is
/// missing or corrupt.
///
/// The second value is the corrupt-file report when the file was corrupt.
pub fn load(data_dir: &Path) -> (Templates, Option<CorruptFile>) {
    let path = data_dir.join("templates.json");
    super::io::load_or_default(&path)
}

/// Persist the templates to `templates.json` in `data_dir`.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] from creating the directory or the atomic write of the file, or [`StoreError::Serialize`] when the value cannot be turned into JSON.
pub fn save(templates: &Templates, data_dir: &Path) -> Result<(), StoreError> {
    super::io::create_dir(data_dir)?;
    let path = data_dir.join("templates.json");
    let json = super::io::to_json(&path, templates)?;
    super::io::atomic_write(&path, &json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use easy_harvest_core::state::templates::EntryTemplate;

    #[test]
    fn load_returns_empty_for_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let t = load(dir.path()).0;
        assert!(t.entries.is_empty());
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = Templates::default();
        t.entries.push(EntryTemplate {
            label: "Travel Luzern-Olten".into(),
            project_id: 42,
            task_id: 7,
            hours: "1:30".into(),
            notes: "Return ticket".into(),
        });
        t.entries.push(EntryTemplate {
            label: "Weekly sync".into(),
            project_id: 10,
            task_id: 3,
            hours: String::new(),
            notes: String::new(),
        });
        save(&t, dir.path()).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.entries.len(), 2);
        assert_eq!(loaded.entries[0].label, "Travel Luzern-Olten");
        assert_eq!(loaded.entries[0].project_id, 42);
        assert_eq!(loaded.entries[0].hours, "1:30");
        assert_eq!(loaded.entries[1].label, "Weekly sync");
        assert!(loaded.entries[1].notes.is_empty());
    }

    #[test]
    fn save_overwrites_previous_content() {
        let dir = tempfile::tempdir().unwrap();
        let mut t = Templates::default();
        t.entries.push(EntryTemplate {
            label: "Old".into(),
            project_id: 1,
            task_id: 1,
            hours: String::new(),
            notes: String::new(),
        });
        save(&t, dir.path()).unwrap();

        let mut t2 = Templates::default();
        t2.entries.push(EntryTemplate {
            label: "New".into(),
            project_id: 2,
            task_id: 2,
            hours: String::new(),
            notes: String::new(),
        });
        save(&t2, dir.path()).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].label, "New");
    }
}
