//! Copies of the app's files that a sync program has put into the data folder, because two computers
//! had changed the same file. The app only names them.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{EasyHarvest, Topic};

#[cfg(test)]
mod tests;

/// The most names in the line.
const MOST_NAMES: usize = 3;

/// Which copies the user knows of, by their full path: another folder has other ones.
#[derive(Debug, Clone, Default)]
pub(super) struct KnownCopies {
    /// Those in the banner.
    told: Vec<PathBuf>,
    /// Those whose line the user has closed in this run.
    closed: BTreeSet<PathBuf>,
}

impl KnownCopies {
    /// The user has closed the line.
    pub(super) fn close(&mut self) {
        self.closed.extend(std::mem::take(&mut self.told));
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
    /// setup the folder may still be loading. A folder that cannot be listed changes nothing about its
    /// copies: the files in it have lines of their own.
    ///
    /// Synchronous in `update`: named exception to RSUI-08, as the look at the files beside it.
    pub(super) fn follow_conflict_copies(&mut self) {
        if self.is_setup_open() {
            return;
        }
        let data_dir = &self.settings.data_dir;
        let mut found = match easy_harvest_store::conflict_copies::find(data_dir) {
            Ok(found) => found,
            Err(e) => {
                tracing::debug!(error = %e, "could not look for conflict copies");
                let told = &self.notices.copies.told;
                if !told.iter().all(|copy| copy.starts_with(data_dir)) {
                    self.notices.remove(Topic::ConflictCopies);
                }
                return;
            }
        };
        let known = &mut self.notices.copies;
        // One that comes back after it was deleted is a new one.
        known.closed.retain(|copy| found.contains(copy));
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
