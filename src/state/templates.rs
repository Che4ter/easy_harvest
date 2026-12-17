use std::path::Path;

use serde::{Deserialize, Serialize};

/// A saved entry template for quickly booking common tasks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EntryTemplate {
    /// Short display name shown on the quick-select chip (e.g. "Travel Luzern-Olten").
    pub label: String,
    pub project_id: i64,
    pub task_id: i64,
    /// Default hours string (e.g. "1:30").  Empty string = no default.
    pub hours: String,
    /// Pre-filled notes.
    pub notes: String,
}

/// Number of template chips shown in the entry form; the rest go into a list.
pub const MAX_TEMPLATE_CHIPS: usize = 8;

/// Splits templates (in stored order) into the chips shown directly and the
/// overflow that goes into the "More" list.
pub fn split_chips(entries: &[EntryTemplate]) -> (&[EntryTemplate], &[EntryTemplate]) {
    entries.split_at(entries.len().min(MAX_TEMPLATE_CHIPS))
}

/// An overflow template in the "More" list; `idx` indexes `Templates::entries`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TemplateChoice {
    pub idx: usize,
    pub label: String,
}

/// The template index; consumes the choice (what `combo_box` hands over).
impl From<TemplateChoice> for usize {
    fn from(choice: TemplateChoice) -> Self {
        choice.idx
    }
}

impl std::fmt::Display for TemplateChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// Collection of entry templates, persisted to `<data_dir>/templates.json`.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Templates {
    pub entries: Vec<EntryTemplate>,
}

impl Templates {
    /// The second value is the corrupt-file report when the file was corrupt.
    pub fn load(data_dir: &Path) -> (Self, Option<crate::store::io::CorruptFile>) {
        let path = data_dir.join("templates.json");
        crate::store::io::load_or_default(&path)
    }

    /// Persist the templates to `templates.json` in `data_dir`.
    ///
    /// # Errors
    ///
    /// - Returns [`crate::store::StoreError::Write`] from creating the directory or the atomic write of the file, or [`crate::store::StoreError::Serialize`] when the value cannot be turned into JSON.
    pub fn save(&self, data_dir: &Path) -> Result<(), crate::store::StoreError> {
        crate::store::io::create_dir(data_dir)?;
        let path = data_dir.join("templates.json");
        let json = crate::store::io::to_json(&path, self)?;
        crate::store::io::atomic_write(&path, &json)
    }

    /// Swaps the template at `idx` with its predecessor. Returns `false`
    /// (and changes nothing) for the first template or an invalid index.
    pub fn move_up(&mut self, idx: usize) -> bool {
        if idx == 0 || idx >= self.entries.len() {
            return false;
        }
        self.entries.swap(idx - 1, idx);
        true
    }

    /// Swaps the template at `idx` with its successor. Returns `false`
    /// (and changes nothing) for the last template or an invalid index.
    pub fn move_down(&mut self, idx: usize) -> bool {
        if idx + 1 >= self.entries.len() {
            return false;
        }
        self.entries.swap(idx, idx + 1);
        true
    }

    /// The templates past the visible chips, for the "More" list.
    pub fn overflow_choices(&self) -> Vec<TemplateChoice> {
        let (visible, overflow) = split_chips(&self.entries);
        overflow
            .iter()
            .enumerate()
            .map(|(i, t)| TemplateChoice {
                idx: visible.len() + i,
                label: t.label.clone(),
            })
            .collect()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_returns_empty_for_missing_file() {
        let dir = tempfile::tempdir().unwrap();
        let t = Templates::load(dir.path()).0;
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
        t.save(dir.path()).unwrap();

        let loaded = Templates::load(dir.path()).0;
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
        t.save(dir.path()).unwrap();

        let mut t2 = Templates::default();
        t2.entries.push(EntryTemplate {
            label: "New".into(),
            project_id: 2,
            task_id: 2,
            hours: String::new(),
            notes: String::new(),
        });
        t2.save(dir.path()).unwrap();

        let loaded = Templates::load(dir.path()).0;
        assert_eq!(loaded.entries.len(), 1);
        assert_eq!(loaded.entries[0].label, "New");
    }

    fn named(n: usize) -> Templates {
        let mut t = Templates::default();
        for i in 1..=n {
            t.entries.push(EntryTemplate {
                label: format!("T{i}"),
                project_id: i64::try_from(i).unwrap(),
                task_id: 1,
                hours: String::new(),
                notes: String::new(),
            });
        }
        t
    }

    fn labels(entries: &[EntryTemplate]) -> Vec<&str> {
        entries.iter().map(|e| e.label.as_str()).collect()
    }

    #[test]
    fn move_up_swaps_with_previous() {
        let mut t = named(3);
        assert!(t.move_up(2));
        assert_eq!(labels(&t.entries), ["T1", "T3", "T2"]);
    }

    #[test]
    fn move_down_swaps_with_next() {
        let mut t = named(3);
        assert!(t.move_down(0));
        assert_eq!(labels(&t.entries), ["T2", "T1", "T3"]);
    }

    #[test]
    fn first_cannot_move_up_and_last_cannot_move_down() {
        let mut t = named(3);
        assert!(!t.move_up(0));
        assert!(!t.move_down(2));
        assert!(!t.move_down(7));
        assert_eq!(labels(&t.entries), ["T1", "T2", "T3"]);
    }

    #[test]
    fn eight_templates_have_no_overflow() {
        let t = named(MAX_TEMPLATE_CHIPS);
        let (visible, overflow) = split_chips(&t.entries);
        assert_eq!(visible.len(), 8);
        assert!(overflow.is_empty());
        assert!(t.overflow_choices().is_empty());
    }

    #[test]
    fn ten_templates_overflow_holds_nine_and_ten_in_order() {
        let t = named(10);
        let (visible, overflow) = split_chips(&t.entries);
        assert_eq!(
            labels(visible),
            ["T1", "T2", "T3", "T4", "T5", "T6", "T7", "T8"]
        );
        assert_eq!(labels(overflow), ["T9", "T10"]);
        let choices = t.overflow_choices();
        assert_eq!(choices.iter().map(|c| c.idx).collect::<Vec<_>>(), [8, 9]);
        assert_eq!(choices[1].to_string(), "T10");
    }
}
