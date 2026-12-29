//! Copies of the app's files that a sync program has put into the data folder, because two computers
//! had changed the same file. The app only names them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use easy_harvest_store::StoreError;

use super::{EasyHarvest, Topic};

#[cfg(test)]
mod tests;

/// The most names in the line.
const MOST_NAMES: usize = 3;

/// Which copies the user knows of, by their full path: another folder has other ones.
#[derive(Debug, Clone, Default)]
pub(super) struct KnownCopies {
    /// Those that are there and not closed, sorted by name. The line names the first of them.
    told: Vec<PathBuf>,
    /// Those whose line the user has closed in this run.
    closed: BTreeSet<PathBuf>,
}

impl KnownCopies {
    /// The user has closed the line, and knows only of those it has named.
    pub(super) fn close(&mut self) {
        let named = self.told.len().min(MOST_NAMES);
        self.closed.extend(self.told.drain(..named));
    }

    /// Those that lie in one of `folders`.
    fn known_in(&self, folders: &[&Path]) -> Vec<PathBuf> {
        let known = self.told.iter().chain(&self.closed);
        known
            .filter(|copy| copy.parent().is_some_and(|dir| folders.contains(&dir)))
            .cloned()
            .collect()
    }
}

/// The line about `copies`, which are in `data_dir`.
fn line_about(copies: &[PathBuf], data_dir: &Path) -> String {
    let name = |copy: &PathBuf| {
        let name = copy.strip_prefix(data_dir).unwrap_or(copy);
        // One line of the banner, whatever the name holds.
        let name = name.display().to_string();
        name.replace(char::is_control, "?")
    };
    let names: Vec<_> = copies.iter().take(MOST_NAMES).map(name).collect();
    let names = names.join(", ");
    if copies.len() == 1 {
        return format!(
            "The app does not read this copy of a file in the data folder: {names}. A sync program makes one when two computers change the same file. Compare it with the file of the app, enter here what is missing, then delete the copy."
        );
    }
    let more = match copies.len().saturating_sub(MOST_NAMES) {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!(
        "The app does not read these copies of files in the data folder: {names}{more}. A sync program makes them when two computers change the same file. Compare them with the files of the app, enter here what is missing, then delete the copies."
    )
}

impl EasyHarvest {
    /// Names the copies in the data folder until they are gone or the user closes the line. In the
    /// setup the folder may still be loading. What is known of the copies in a folder that cannot be
    /// listed stays.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as the look at the files beside it.
    pub(super) fn follow_conflict_copies(&mut self) {
        if self.is_setup_open() {
            return;
        }
        let data_dir = &self.settings.data_dir;
        let look = easy_harvest_store::conflict_copies::find(data_dir);
        for e in &look.not_listed {
            tracing::debug!(error = %e, "could not look for conflict copies");
        }
        let not_listed: Vec<_> = look
            .not_listed
            .iter()
            .filter_map(StoreError::path)
            .collect();
        let known = &mut self.notices.copies;
        let mut found = look.copies;
        found.extend(known.known_in(&not_listed));
        found.sort();
        // One that comes back after it was deleted is a new one.
        known
            .closed
            .retain(|copy| found.binary_search(copy).is_ok());
        found.retain(|copy| !known.closed.contains(copy));
        if found.is_empty() {
            self.notices.remove(Topic::ConflictCopies);
        } else {
            let line = line_about(&found, data_dir);
            if !self.notices.is_told(Topic::ConflictCopies, &line) {
                self.notices.tell(Topic::ConflictCopies, line);
            }
        }
        self.notices.copies.told = found;
    }
}
