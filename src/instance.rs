//! One running copy per user and computer. Two copies would show the same data folder and each
//! overwrite what the other shows.
//!
//! The guard is a lock of the operating system on a file beside the log folder, so it ends with
//! the process, also after a crash. The file itself stays and means nothing.

use std::fs::{File, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use easy_harvest_platform::tray;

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
    let Some(dir) = crate::logging::log_dir().and_then(|dir| Some(dir.parent()?.to_path_buf()))
    else {
        let reason = "this system names no folder for the lock file";
        return Instance::Only(Err(std::io::Error::other(reason)));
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

/// Where the user finds the copy that runs.
enum Reach {
    Icon,
    /// A Linux desktop can stop showing the icon while the window is hidden, for example when a
    /// GNOME extension is switched off.
    IconOfLinux,
    /// Without a tray the window is always open, because closing it ends the app.
    Window,
}

const fn already_running_text(reach: &Reach) -> &'static str {
    match reach {
        Reach::Icon => {
            "Easy Harvest is already running. Open it from its icon in the notification area."
        }
        Reach::IconOfLinux => {
            "Easy Harvest is already running. Open it from its icon in the notification area. If you cannot see its window, end the process easy_harvest and start it again."
        }
        Reach::Window => {
            "Easy Harvest is already running. Its window is open, perhaps hidden, minimized or behind another window."
        }
    }
}

const fn reach(has_tray: bool) -> Reach {
    if !has_tray {
        Reach::Window
    } else if cfg!(target_os = "linux") {
        Reach::IconOfLinux
    } else {
        Reach::Icon
    }
}

/// Tells the user that the app runs already.
pub fn show_already_running() {
    rfd::MessageDialog::new()
        .set_title("Easy Harvest")
        .set_description(already_running_text(&reach(tray::EXISTS)))
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_start_says_what_to_do_without_an_icon_on_linux() {
        let help = "If you cannot see its window, end the process easy_harvest and start it again.";
        assert!(already_running_text(&Reach::IconOfLinux).ends_with(help));
        assert!(!already_running_text(&Reach::Icon).contains(help));
    }

    #[test]
    fn a_second_start_names_no_icon_on_a_system_without_a_tray() {
        assert_eq!(
            already_running_text(&Reach::Window),
            "Easy Harvest is already running. Its window is open, perhaps hidden, minimized or behind another window."
        );
    }

    #[test]
    fn a_second_start_takes_its_text_from_whether_there_is_a_tray() {
        let without = already_running_text(&reach(false));
        assert!(
            without.ends_with("perhaps hidden, minimized or behind another window."),
            "{without}"
        );
        let with = already_running_text(&reach(true));
        assert!(
            with.contains("from its icon in the notification area"),
            "{with}"
        );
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
