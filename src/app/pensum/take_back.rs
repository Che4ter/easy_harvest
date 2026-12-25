//! Taking back what the first save of a change over two files wrote, when the second one fails.

use std::collections::BTreeSet;

use super::adopt::Changer;
use super::{EasyHarvest, HistorySaveError};
use easy_harvest_core::state::pensum_history::PensumHistory;
use easy_harvest_store::Replaced;
use easy_harvest_store::io::LoadProblem;

/// What a saved change replaced in the history file; nothing when it changed nothing.
#[derive(Debug, Default)]
pub(in crate::app) struct HistoryBefore(Option<Box<Replaced<PensumHistory>>>);

impl From<Replaced<PensumHistory>> for HistoryBefore {
    fn from(replaced: Replaced<PensumHistory>) -> Self {
        Self(Some(Box::new(replaced)))
    }
}

impl EasyHarvest {
    /// Takes back the change of the history that `before` is of, in the file and in memory: only
    /// what this app changed, not what the save had found from other computers. The one way to do
    /// it: an entry copied before the save knows nothing of them. When that fails too, the banner
    /// says why, and the change stays in both.
    ///
    /// The save of the second file can find out that a member was removed and remove their entry. An
    /// entry the first save had changed comes back here, so it is removed again. One that was not
    /// in the file before that save is from another computer, whose team file follows, and stays.
    pub(in crate::app) fn take_back(&mut self, before: HistoryBefore) {
        let (HistoryBefore(Some(replaced)), Ok(history)) = (before, &mut self.pensum.history)
        else {
            return;
        };
        self.pensum.last_change = Changer::App;
        let found = replaced.value().members.keys();
        let removed: BTreeSet<_> = found
            .filter(|id| !history.members.contains_key(id))
            .copied()
            .collect();
        let taken_back = history.take_back(&self.settings.data_dir, *replaced);
        let saved = taken_back.map_err(HistorySaveError::from).map(|corrupt| {
            let problem = corrupt.map(LoadProblem::Corrupt);
            self.notices.add_problems(problem);
        });
        self.warn_history_not_saved(saved);
        if !removed.is_empty() {
            self.remove_entries_of(removed);
        }
    }
}
