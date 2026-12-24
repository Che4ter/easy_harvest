use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Vacation days given once, or taken away when negative.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtraVacation {
    pub id: u64,
    pub days: f64,
    pub note: String,
}

/// One person's extra vacation days by the year they count in.
///
/// It has the shape of the overtime adjustments, because the merge of two computers' files gives
/// entries with equal ids in `next_id` and `years` their own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ExtraVacationDays {
    pub next_id: u64,
    pub years: BTreeMap<i32, Vec<ExtraVacation>>,
}

impl ExtraVacationDays {
    /// Whether it never had an entry; then it is left out of the file.
    pub(crate) fn is_unused(&self) -> bool {
        self.next_id == 0 && self.years.is_empty()
    }

    pub fn of_year(&self, year: i32) -> &[ExtraVacation] {
        self.years.get(&year).map_or(&[], Vec::as_slice)
    }

    /// The days of all entries of `year`.
    pub fn total(&self, year: i32) -> f64 {
        self.of_year(year).iter().map(|entry| entry.days).sum()
    }

    /// The year of the entry with this id.
    pub fn year_of(&self, id: u64) -> Option<i32> {
        let mut years = self.years.iter();
        let found = years.find(|(_, entries)| entries.iter().any(|entry| entry.id == id));
        found.map(|(&year, _)| year)
    }

    pub fn add(&mut self, year: i32, days: f64, note: String) {
        let id = self.next_id;
        self.next_id += 1;
        let entries = self.years.entry(year).or_default();
        entries.push(ExtraVacation { id, days, note });
    }

    /// Removes the entry and returns whether there was one. An emptied year stays: without its
    /// key a save would also remove what another computer added there.
    pub fn remove(&mut self, id: u64) -> bool {
        for entries in self.years.values_mut() {
            if let Some(at) = entries.iter().position(|entry| entry.id == id) {
                entries.remove(at);
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(entries: &[(i32, f64)]) -> ExtraVacationDays {
        let mut list = ExtraVacationDays::default();
        for &(year, days) in entries {
            list.add(year, days, "gift".into());
        }
        list
    }

    #[test]
    fn entries_get_running_ids_and_add_up_per_year() {
        let list = list(&[(2027, 5.0), (2027, -1.5), (2026, 2.0)]);
        let ids = |year| -> Vec<u64> { list.of_year(year).iter().map(|e| e.id).collect() };
        assert_eq!((ids(2027), ids(2026)), (vec![0, 1], vec![2]));
        assert_eq!(list.next_id, 3);
        assert_eq!(list.total(2027), 3.5);
        assert_eq!(list.total(2025), 0.0);
        assert!(list.of_year(2025).is_empty());
        assert_eq!((list.year_of(1), list.year_of(2)), (Some(2027), Some(2026)));
        assert_eq!(list.year_of(3), None);
    }

    #[test]
    fn an_emptied_year_stays_as_an_empty_list() {
        let mut list = list(&[(2027, 5.0), (2027, -1.5), (2026, 2.0)]);
        assert!(list.remove(2));
        assert!(list.years[&2026].is_empty());
        assert!(!list.remove(7), "nobody has this id");
        assert!(list.remove(0));
        assert_eq!(list.total(2027), -1.5);
    }

    #[test]
    fn only_a_list_that_never_had_an_entry_is_unused() {
        let mut list = ExtraVacationDays::default();
        assert!(list.is_unused());
        list.add(2027, 5.0, "gift".into());
        assert!(!list.is_unused());
        assert!(list.remove(0));
        assert!(!list.is_unused());
    }
}
