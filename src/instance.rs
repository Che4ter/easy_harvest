//! One running copy per user and computer. Two copies would show the same data folder and each
//! overwrite what the other shows.
//!
//! The guard is a lock of the operating system on a file beside the log folder, so it ends with
//! the process, also after a crash. The file itself stays and means nothing.

#[cfg(target_os = "linux")]
use iced::futures::channel::mpsc::{UnboundedReceiver, unbounded};
use std::fs::{File, TryLockError};
#[cfg(target_os = "linux")]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// How long a start waits for the lock. After an update the replaced version watches the new one
/// for three seconds before it quits (`installer::START_WATCH`), so this is clearly longer.
const WAIT: Duration = Duration::from_secs(8);

/// The pause between two attempts.
const PAUSE: Duration = Duration::from_millis(100);

/// The outcome of a start.
#[derive(Debug)]
pub enum Instance {
    /// No other copy runs. Keep the lock until the program ends. Without one, because this system
    /// cannot lock the file, the app starts all the same; the log has not started yet, so the
    /// error is for whoever starts it.
    Only(Result<File, std::io::Error>),
    /// Another copy runs.
    Second,
}

/// Claims to be the only copy of this user on this computer, waiting a few seconds for another
/// one that is about to quit.
#[must_use]
pub fn claim() -> Instance {
    let Some(dir) = lock_dir() else {
        let reason = "this system names no folder for the lock file";
        return Instance::Only(Err(std::io::Error::other(reason)));
    };
    claim_in(&dir, WAIT)
}

/// The folder of the lock file, beside the log folder.
fn lock_dir() -> Option<PathBuf> {
    Some(crate::logging::log_dir()?.parent()?.to_path_buf())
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
        Err(e) => return Instance::Only(Err(e)),
    };
    let started = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Instance::Only(Ok(file)),
            Err(TryLockError::WouldBlock) if started.elapsed() < wait => {
                std::thread::park_timeout(PAUSE);
            }
            Err(TryLockError::WouldBlock) => return Instance::Second,
            Err(TryLockError::Error(e)) => return Instance::Only(Err(e)),
        }
    }
}

/// The socket beside the lock on which the running copy hears of a second start.
#[cfg(target_os = "linux")]
const SOCKET: &str = "instance.sock";

/// The second starts from now on. Linux only: there the desktop can stop showing tray icons while
/// the window is hidden, and nothing else would bring it back.
///
/// # Errors
///
/// The error of the system when it names no folder for the socket or refuses it, or the thread.
#[cfg(target_os = "linux")]
pub fn second_starts() -> std::io::Result<UnboundedReceiver<()>> {
    let dir = lock_dir().ok_or(std::io::ErrorKind::NotFound)?;
    listen_in(&dir)
}

/// [`second_starts`] with the socket in `dir`. Only for the copy that holds the lock.
#[cfg(target_os = "linux")]
fn listen_in(dir: &Path) -> std::io::Result<UnboundedReceiver<()>> {
    let path = dir.join(SOCKET);
    // The lock says that no other copy runs, so this one was left by a copy that has ended.
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    let listener = UnixListener::bind(path)?;
    let (tell, starts) = unbounded();
    std::thread::Builder::new()
        .name("second-start".into())
        .spawn(move || {
            // Nothing is read: that somebody connects says it all.
            for start in listener.incoming() {
                if start.is_err() || tell.unbounded_send(()).is_err() {
                    break;
                }
            }
        })?;
    Ok(starts)
}

/// Asks the running copy to show its window. Returns whether it listens.
#[must_use]
pub fn show_running_copy() -> bool {
    #[cfg(target_os = "linux")]
    return lock_dir().is_some_and(|dir| tell_running_copy(&dir));
    #[cfg(not(target_os = "linux"))]
    return false;
}

#[cfg(target_os = "linux")]
fn tell_running_copy(dir: &Path) -> bool {
    UnixStream::connect(dir.join(SOCKET)).is_ok()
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

    #[cfg(target_os = "linux")]
    #[tokio::test]
    async fn the_running_copy_hears_of_every_second_start() {
        use iced::futures::StreamExt as _;
        let dir = tempfile::tempdir().unwrap();
        assert!(!tell_running_copy(dir.path()), "nobody listens");
        for _ in 0..2 {
            // The second time the socket of a copy that has ended is still there.
            let mut starts = listen_in(dir.path()).unwrap();
            for _ in 0..2 {
                assert!(tell_running_copy(dir.path()));
                let heard = tokio::time::timeout(Duration::from_secs(10), starts.next());
                assert_eq!(heard.await.unwrap(), Some(()));
            }
        }
    }

    #[test]
    fn a_second_copy_is_refused_until_the_first_ends() {
        let dir = tempfile::tempdir().unwrap();
        let first = claim_in(dir.path(), Duration::ZERO);
        assert!(matches!(first, Instance::Only(Ok(_))), "{first:?}");
        let second = claim_in(dir.path(), Duration::ZERO);
        assert!(matches!(second, Instance::Second), "{second:?}");
        drop(first);
        // The file is still there: only the lock counts.
        assert!(dir.path().join("instance.lock").exists());
        // Waits, because a process another test starts right now holds the lock until its exec.
        let next = claim_in(dir.path(), Duration::from_secs(30));
        assert!(matches!(next, Instance::Only(Ok(_))), "{next:?}");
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
        assert!(matches!(relaunched.join().unwrap(), Instance::Only(Ok(_))));
    }

    #[test]
    fn a_folder_that_cannot_hold_the_lock_does_not_stop_the_start() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file");
        std::fs::write(&file, "x").unwrap();
        let started = claim_in(&file, Duration::ZERO);
        assert!(matches!(started, Instance::Only(Err(_))), "{started:?}");
    }
}
