//! Whether this session has seen a file, and since when it is missing. A sync tool takes a file away
//! for a moment, and it may come back with what another computer has changed.

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::StoreError;

/// How long a file that was there has to be missing before a save writes it anew. A guess: a sync
/// tool that replaces a file is done in seconds.
pub const MISSING_WAIT: Duration = Duration::from_secs(60);

/// What this session knows of a file. Clones share since when it is missing: a change is tried on a
/// copy of the store, which is dropped when the save is refused.
#[derive(Debug, Clone, Default)]
pub(crate) struct FileMark(Option<Arc<Mutex<Option<Instant>>>>);

impl FileMark {
    /// The file was there just now.
    pub(crate) fn seen() -> Self {
        Self(Some(Arc::default()))
    }

    pub(crate) fn is_seen(&self) -> bool {
        self.0.is_some()
    }

    /// The file is there: when it goes away again, the wait begins anew.
    pub(crate) fn found(&self) {
        if let Some(missing_since) = &self.0 {
            *missing_since.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    /// Whether the file at `path`, which is missing at `now`, may be written anew.
    ///
    /// # Errors
    ///
    /// - Returns [`StoreError::Missing`] when it was there and is missing for less than
    ///   [`MISSING_WAIT`], counted from the first of these errors, which told the user.
    pub(crate) fn may_start_anew(&self, path: &Path, now: Instant) -> Result<(), StoreError> {
        let Some(missing_since) = &self.0 else {
            return Ok(());
        };
        let since = *missing_since
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(now);
        if now.saturating_duration_since(since) < MISSING_WAIT {
            return Err(StoreError::Missing {
                path: path.to_path_buf(),
            });
        }
        Ok(())
    }

    /// The file is missing since `since`.
    #[cfg(test)]
    pub(crate) fn miss_since(&self, since: Instant) {
        *self.0.as_ref().unwrap().lock().unwrap() = Some(since);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_that_was_there_is_waited_for() {
        let (path, now) = (Path::new("a.json"), Instant::now());
        FileMark::default().may_start_anew(path, now).unwrap();

        let mark = FileMark::seen();
        // The copy that is changed counts from the same moment.
        let copy = mark.clone();
        let refused = copy.may_start_anew(path, now).unwrap_err();
        assert!(matches!(refused, StoreError::Missing { .. }));
        let almost = now + Duration::from_secs(59);
        mark.may_start_anew(path, almost).unwrap_err();
        mark.may_start_anew(path, now + MISSING_WAIT).unwrap();

        // It came back meanwhile, and is away again.
        copy.found();
        mark.may_start_anew(path, now + MISSING_WAIT).unwrap_err();
    }
}
