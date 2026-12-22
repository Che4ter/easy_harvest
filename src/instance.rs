//! One running copy per user and computer. Two copies would show the same data folder and each
//! overwrite what the other shows.
//!
//! The guard is a lock of the operating system on a file beside the log folder, so it ends with
//! the process, also after a crash. The file itself stays and means nothing.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

/// How long a start waits for the lock. After an update the replaced version watches the new one
/// for three seconds before it quits (`installer::START_WATCH`), so this is clearly longer.
const WAIT: Duration = Duration::from_secs(8);

/// The pause between two attempts.
const PAUSE: Duration = Duration::from_millis(100);

/// The outcome of a start.
#[derive(Debug)]
pub enum Instance {
    /// No other copy runs. Keep it until the program ends; `None` when this system cannot lock
    /// the file, which must not keep the app from starting.
    Only(Option<File>),
    /// Another copy runs.
    Second,
}

/// Claims to be the only copy of this user on this computer, waiting a few seconds for another
/// one that is about to quit.
#[must_use]
pub fn claim() -> Instance {
    let Some(dir) = crate::logging::log_dir().and_then(|dir| Some(dir.parent()?.to_path_buf()))
    else {
        return Instance::Only(None);
    };
    claim_in(&dir, WAIT)
}

/// [`claim`] with the lock file in `dir`, waiting at most `wait`.
fn claim_in(dir: &Path, wait: Duration) -> Instance {
    let opened = easy_harvest_store::io::create_dir(dir)
        .map_err(std::io::Error::other)
        .and_then(|()| {
            File::options()
                .create(true)
                .truncate(false)
                .write(true)
                .open(dir.join("instance.lock"))
        });
    let file = match opened {
        Ok(file) => file,
        Err(e) => {
            tracing::warn!(error = %e, "no guard against a second running copy");
            return Instance::Only(None);
        }
    };
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Instance::Only(Some(file)),
            Err(TryLockError::WouldBlock) if started.elapsed() < wait => {
                std::thread::park_timeout(PAUSE);
            }
            Err(TryLockError::WouldBlock) => return Instance::Second,
            Err(TryLockError::Error(e)) => {
                tracing::warn!(error = %e, "no guard against a second running copy");
                return Instance::Only(None);
            }
        }
    }
}

/// Tells the user that the app runs already.
pub fn show_already_running() {
    rfd::MessageDialog::new()
        .set_title("Easy Harvest")
        .set_description(
            "Easy Harvest is already running. Open it from its icon in the notification area.",
        )
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_copy_is_refused_until_the_first_ends() {
        let dir = tempfile::tempdir().unwrap();
        let first = claim_in(dir.path(), Duration::ZERO);
        assert!(matches!(first, Instance::Only(Some(_))), "{first:?}");
        let second = claim_in(dir.path(), Duration::ZERO);
        assert!(matches!(second, Instance::Second), "{second:?}");
        drop(first);
        // The file is still there: only the lock counts.
        assert!(dir.path().join("instance.lock").exists());
        // Waits, because a process another test starts right now holds the lock until its exec.
        let next = claim_in(dir.path(), Duration::from_secs(30));
        assert!(matches!(next, Instance::Only(Some(_))), "{next:?}");
    }

    #[test]
    fn a_start_waits_for_the_replaced_version_to_quit() {
        let dir = tempfile::tempdir().unwrap();
        let replaced = claim_in(dir.path(), Duration::ZERO);
        let path = dir.path().to_path_buf();
        let (tell, told) = std::sync::mpsc::channel();
        let relaunched = std::thread::spawn(move || {
            tell.send(()).unwrap();
            claim_in(&path, Duration::from_secs(30))
        });
        told.recv().unwrap();
        drop(replaced);
        assert!(matches!(
            relaunched.join().unwrap(),
            Instance::Only(Some(_))
        ));
    }

    #[test]
    fn a_folder_that_cannot_hold_the_lock_does_not_stop_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        assert!(matches!(
            claim_in(&file, Duration::ZERO),
            Instance::Only(None)
        ));
    }
}
