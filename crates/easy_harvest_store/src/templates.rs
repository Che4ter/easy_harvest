//! `templates.json` in the data folder.

use std::path::Path;

use super::io::LoadProblem;
use super::tracked::{Stored, Tracked};
use easy_harvest_core::state::templates::Templates;

impl Stored for Templates {
    const FILE_NAME: &'static str = "templates.json";
}

/// Load the templates from `templates.json` in `data_dir`, or empty ones when the file is missing or
/// cannot be used; the second value says why it cannot.
pub fn load(data_dir: &Path) -> (Tracked<Templates>, Option<LoadProblem>) {
    Tracked::load(data_dir, None)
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
        Tracked::from(t).save(dir.path()).unwrap();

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
        Tracked::from(t).save(dir.path()).unwrap();

        let mut t2 = Templates::default();
        t2.entries.push(EntryTemplate {
            label: "New".into(),
            project_id: 2,
            task_id: 2,
            hours: String::new(),
            notes: String::new(),
        });
        let mut saved = load(dir.path()).0;
        *saved = t2;
        saved.save(dir.path()).unwrap();

        let loaded = load(dir.path()).0;
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].label, "New");
    }
}
