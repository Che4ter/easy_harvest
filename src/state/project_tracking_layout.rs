use std::path::Path;

use serde::{Deserialize, Serialize};

/// Identifies a card on the Projects page: a Harvest-managed project or a
/// manual budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id")]
pub enum CardKey {
    Harvest(i64),
    Manual(u64),
}

/// Persisted card order and hidden set for the Projects page.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectTrackingLayout {
    #[serde(default)]
    pub order: Vec<CardKey>,
    #[serde(default)]
    pub hidden: Vec<CardKey>,
}

const FILE_NAME: &str = "project_tracking_layout.json";

impl ProjectTrackingLayout {
    pub fn load(data_dir: &Path) -> Self {
        crate::store::io::try_load_json::<Self>(&data_dir.join(FILE_NAME)).unwrap_or_default()
    }

    /// Persist the layout to `project_tracking_layout.json` in `data_dir`.
    ///
    /// # Errors
    ///
    /// - Returns [`crate::store::StoreError::Write`] from creating the directory or the atomic write of the file, or [`crate::store::StoreError::Serialize`] when the value cannot be turned into JSON.
    pub fn save(&self, data_dir: &Path) -> Result<(), crate::store::StoreError> {
        crate::store::io::create_dir(data_dir)?;
        let path = data_dir.join(FILE_NAME);
        let json = crate::store::io::to_json(&path, self)?;
        crate::store::io::atomic_write(&path, &json)
    }

    /// Present keys in stored order, followed by the remaining present keys
    /// sorted by name (case-insensitive).
    pub fn ordered(&self, present: &[(CardKey, String)]) -> Vec<CardKey> {
        let mut result: Vec<CardKey> = Vec::with_capacity(present.len());
        for key in &self.order {
            if present.iter().any(|(k, _)| k == key) && !result.contains(key) {
                result.push(*key);
            }
        }
        let mut rest: Vec<&(CardKey, String)> = present
            .iter()
            .filter(|(k, _)| !result.contains(k))
            .collect();
        rest.sort_by_key(|(_, name)| name.to_lowercase());
        result.extend(rest.into_iter().map(|(k, _)| *k));
        result
    }

    /// Drops keys not in `present` from `order` and `hidden`.
    pub fn prune(&mut self, present: &[CardKey]) {
        self.order.retain(|k| present.contains(k));
        self.hidden.retain(|k| present.contains(k));
    }

    /// Sets `order = current`, moves the card at `from` to insertion slot `to`
    /// (0..=len, measured on the list before removal), then re-inserts keys
    /// of the previous order absent from `current` (e.g. other years' budgets
    /// or managed cards not loaded yet): each goes right after the nearest
    /// earlier key of the previous order that is still in the list (at the
    /// front if none), so they keep their positions and relative order.
    pub fn move_card(&mut self, current: &[CardKey], from: usize, to: usize) {
        let previous = std::mem::take(&mut self.order);
        self.order = current.to_vec();
        let len = self.order.len();
        if from < len && to <= len && to != from && to != from + 1 {
            let key = self.order.remove(from);
            let insert_at = if to > from { to - 1 } else { to };
            self.order.insert(insert_at, key);
        }
        for (i, key) in previous.iter().enumerate() {
            if current.contains(key) || self.order.contains(key) {
                continue;
            }
            let insert_at = previous
                .iter()
                .take(i)
                .rev()
                .find_map(|k| self.order.iter().position(|o| o == k))
                .map_or(0, |pos| pos + 1);
            self.order.insert(insert_at, *key);
        }
    }

    pub fn set_hidden(&mut self, key: CardKey, hidden: bool) {
        if hidden {
            if !self.hidden.contains(&key) {
                self.hidden.push(key);
            }
        } else {
            self.hidden.retain(|k| *k != key);
        }
    }

    pub fn is_hidden(&self, key: CardKey) -> bool {
        self.hidden.contains(&key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use CardKey::{Harvest as H, Manual as M};

    fn named(items: &[(CardKey, &str)]) -> Vec<(CardKey, String)> {
        items.iter().map(|(k, n)| (*k, n.to_string())).collect()
    }

    #[test]
    fn new_cards_append_sorted() {
        let layout = ProjectTrackingLayout {
            order: vec![M(2), H(1)],
            hidden: vec![],
        };
        let present = named(&[
            (H(1), "zeta"),
            (M(2), "Alpha"),
            (H(3), "beta"),
            (M(4), "Apple"),
        ]);
        assert_eq!(layout.ordered(&present), vec![M(2), H(1), M(4), H(3)]);
    }

    #[test]
    fn stale_keys_ignored_in_ordered() {
        let layout = ProjectTrackingLayout {
            order: vec![H(9), M(2), H(1)],
            hidden: vec![],
        };
        let present = named(&[(H(1), "a"), (M(2), "b")]);
        assert_eq!(layout.ordered(&present), vec![M(2), H(1)]);
    }

    #[test]
    fn prune_removes_stale() {
        let mut layout = ProjectTrackingLayout {
            order: vec![H(9), M(2), H(1)],
            hidden: vec![H(9), M(2)],
        };
        layout.prune(&[M(2), H(1)]);
        assert_eq!(layout.order, vec![M(2), H(1)]);
        assert_eq!(layout.hidden, vec![M(2)]);
    }

    #[test]
    fn move_card_down() {
        let mut layout = ProjectTrackingLayout::default();
        layout.move_card(&[H(1), H(2), H(3)], 0, 3);
        assert_eq!(layout.order, vec![H(2), H(3), H(1)]);
    }

    #[test]
    fn move_card_up() {
        let mut layout = ProjectTrackingLayout::default();
        layout.move_card(&[H(1), H(2), H(3)], 2, 0);
        assert_eq!(layout.order, vec![H(3), H(1), H(2)]);
    }

    #[test]
    fn move_card_keeps_absent_keys() {
        let mut layout = ProjectTrackingLayout {
            order: vec![M(7), H(2), H(9), H(1)],
            hidden: vec![],
        };
        layout.move_card(&[H(1), H(2), H(3)], 2, 0);
        // M(7) had no earlier key: front. H(9) followed H(2): right after it.
        assert_eq!(layout.order, vec![M(7), H(3), H(1), H(2), H(9)]);
    }

    #[test]
    fn move_card_keeps_other_years_positions() {
        // 2026 shows H1, M26, H2; in 2025 (H1, H2, M25) M25 moves to the top.
        let mut layout = ProjectTrackingLayout {
            order: vec![H(1), M(26), H(2)],
            hidden: vec![],
        };
        layout.move_card(&[H(1), H(2), M(25)], 2, 0);
        assert_eq!(layout.order, vec![M(25), H(1), M(26), H(2)]);
        let present_2026 = named(&[(H(1), "a"), (H(2), "b"), (M(26), "c")]);
        assert_eq!(layout.ordered(&present_2026), vec![H(1), M(26), H(2)]);
    }

    #[test]
    fn move_card_keeps_consecutive_absent_keys_together() {
        let mut layout = ProjectTrackingLayout {
            order: vec![M(8), M(9), H(1), M(5), M(6), H(2)],
            hidden: vec![],
        };
        layout.move_card(&[H(1), H(2)], 1, 0);
        assert_eq!(layout.order, vec![M(8), M(9), H(2), H(1), M(5), M(6)]);
    }

    #[test]
    fn move_card_noop_same_slot() {
        let mut layout = ProjectTrackingLayout::default();
        layout.move_card(&[H(1), H(2), H(3)], 1, 1);
        assert_eq!(layout.order, vec![H(1), H(2), H(3)]);
        layout.move_card(&[H(1), H(2), H(3)], 1, 2);
        assert_eq!(layout.order, vec![H(1), H(2), H(3)]);
    }

    #[test]
    fn hide_unhide_roundtrip() {
        let mut layout = ProjectTrackingLayout::default();
        assert!(!layout.is_hidden(H(1)));
        layout.set_hidden(H(1), true);
        layout.set_hidden(H(1), true);
        assert_eq!(layout.hidden, vec![H(1)]);
        assert!(layout.is_hidden(H(1)));
        assert!(!layout.is_hidden(M(1)));
        layout.set_hidden(H(1), false);
        assert!(!layout.is_hidden(H(1)));
        assert!(layout.hidden.is_empty());
    }

    #[test]
    fn save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let layout = ProjectTrackingLayout {
            order: vec![M(2), H(1)],
            hidden: vec![H(1)],
        };
        layout.save(dir.path()).unwrap();
        assert_eq!(ProjectTrackingLayout::load(dir.path()), layout);
    }

    #[test]
    fn corrupt_file_loads_default() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(FILE_NAME), "{not json").unwrap();
        assert_eq!(
            ProjectTrackingLayout::load(dir.path()),
            ProjectTrackingLayout::default()
        );
    }
}
