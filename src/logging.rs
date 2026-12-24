//! The log file: setup, location, run-time switch-off and the panic hook (ADR-0004).
//!
//! The log is local to the machine. It is never written into the data folder,
//! which syncs between machines, so [`Logging`] checks the resolved directory
//! against the data folder before and after the settings load. Call sites log
//! identifiers and counts only: no token, password, body or URL with a secret.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tracing::level_filters::LevelFilter;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::fmt::MakeWriter;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{Layer, fmt, registry};

/// Daily log files kept: two weeks cover the time between a problem and its
/// bug report, and the files stay small because the app logs little.
pub(crate) const LOG_FILES_KEPT: usize = 14;

/// The notice `error_banner` shows when the log folder is inside the data folder.
pub(crate) const LOGGING_OFF_NOTICE: &str =
    "Logging is off: the log folder is inside the data folder.";

/// The operating system families that keep their logs in different places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Os {
    Linux,
    Windows,
    Mac,
}

impl Os {
    /// The family this binary was built for.
    #[must_use]
    pub(crate) const fn current() -> Self {
        if cfg!(target_os = "windows") {
            Self::Windows
        } else if cfg!(target_os = "macos") {
            Self::Mac
        } else {
            Self::Linux
        }
    }
}

/// The log directory for `os` from the OS directories `dirs` reports, or
/// `None` when the one this OS needs is unknown.
///
/// Linux uses the state directory, Windows the local data directory (not the
/// roaming one), macOS the cache directory (it has no state directory, and its
/// local data directory is the parent of the default data directory).
#[must_use]
pub(crate) fn log_dir_for(
    os: Os,
    state_dir: Option<PathBuf>,
    data_local_dir: Option<PathBuf>,
    cache_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    let base = match os {
        Os::Linux => state_dir,
        Os::Windows => data_local_dir,
        Os::Mac => cache_dir,
    }?;
    Some(base.join("easy_harvest").join("logs"))
}

/// The log directory of this machine.
#[must_use]
pub(crate) fn log_dir() -> Option<PathBuf> {
    log_dir_for(
        Os::current(),
        dirs::state_dir(),
        dirs::data_local_dir(),
        dirs::cache_dir(),
    )
}

/// Whether `log_dir` is `data_dir` or lies under it.
///
/// Compares the paths as given and with symlinks resolved. A path that does
/// not exist yet (the log folder on first run) is resolved through its nearest
/// existing ancestor. On Windows the comparison ignores case.
#[must_use]
pub(crate) fn is_inside(log_dir: &Path, data_dir: &Path) -> bool {
    fn resolved(path: &Path) -> PathBuf {
        let mut rest = Vec::new();
        let mut head = path;
        loop {
            if let Ok(real) = head.canonicalize() {
                return rest.iter().rev().fold(real, |acc, c| acc.join(c));
            }
            match (head.parent(), head.file_name()) {
                (Some(parent), Some(name)) => {
                    rest.push(name.to_os_string());
                    head = parent;
                }
                _ => return path.to_path_buf(),
            }
        }
    }
    fn folded(path: PathBuf) -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(path.to_string_lossy().to_ascii_lowercase())
        } else {
            path
        }
    }
    folded(log_dir.to_path_buf()).starts_with(folded(data_dir.to_path_buf()))
        || folded(resolved(log_dir)).starts_with(folded(resolved(data_dir)))
}

/// A writer factory that drops everything once its switch is turned off.
#[derive(Debug, Clone)]
pub(crate) struct Switchable<M> {
    inner: M,
    on: Arc<AtomicBool>,
}

impl<M> Switchable<M> {
    /// Wraps `inner`; writes go through while `on` holds `true`.
    #[must_use]
    pub(crate) const fn new(inner: M, on: Arc<AtomicBool>) -> Self {
        Self { inner, on }
    }
}

/// The writer [`Switchable`] hands out.
#[derive(Debug)]
pub(crate) enum Gated<W> {
    On(W),
    Off,
}

impl<W: io::Write> io::Write for Gated<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::On(w) => w.write(buf),
            Self::Off => Ok(buf.len()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::On(w) => w.flush(),
            Self::Off => Ok(()),
        }
    }
}

impl<'a, M: MakeWriter<'a>> MakeWriter<'a> for Switchable<M> {
    type Writer = Gated<M::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        if self.on.load(Ordering::Relaxed) {
            Gated::On(self.inner.make_writer())
        } else {
            Gated::Off
        }
    }
}

/// The running log setup: where the file is and whether it is still written.
#[derive(Debug)]
pub(crate) struct Logging {
    dir: Option<PathBuf>,
    on: Arc<AtomicBool>,
    /// The log folder is inside the data folder: the notice is due.
    inside_data_dir: bool,
    /// Why no log was started, unless it is for that reason.
    failed: Option<LogError>,
}

/// Why there is no log. `Display` is the text for the settings page.
#[derive(Debug, thiserror::Error)]
enum LogError {
    #[error("the system names no folder for it")]
    NoFolder,
    #[error("{0}")]
    Folder(#[source] easy_harvest_store::StoreError),
    #[error("{0}")]
    File(#[source] tracing_appender::rolling::InitError),
    #[error("another one is set up already")]
    Taken(#[source] tracing_subscriber::util::TryInitError),
}

impl Logging {
    /// Starts logging to the log directory, unless that is inside `data_dir`
    /// (the data folder from the bootstrap config) or cannot be written. Never
    /// panics: without a file the app runs without a log.
    #[must_use]
    pub(crate) fn start(data_dir: &Path) -> Self {
        Self::start_in(log_dir(), data_dir)
    }

    /// [`Self::start`] with the log directory given.
    pub(crate) fn start_in(dir: Option<PathBuf>, data_dir: &Path) -> Self {
        let on = Arc::new(AtomicBool::new(false));
        let inside_data_dir = dir.as_deref().is_some_and(|d| is_inside(d, data_dir));
        let failed = if inside_data_dir {
            None
        } else {
            dir.as_deref()
                .ok_or(LogError::NoFolder)
                .and_then(|dir| install(dir, Arc::clone(&on)))
                .err()
        };
        on.store(!inside_data_dir && failed.is_none(), Ordering::Relaxed);
        Self {
            dir,
            on,
            inside_data_dir,
            failed,
        }
    }

    /// The line for the settings page when no log could be started.
    #[must_use]
    pub(crate) fn problem(&self) -> Option<String> {
        let reason = self.failed.as_ref()?;
        let place = self
            .dir
            .as_ref()
            .map_or_default(|dir| format!(" in {}", dir.display()));
        let reason = reason.to_string();
        Some(format!(
            "There is no log file{place}: {}.",
            reason.trim_end_matches('.')
        ))
    }

    /// Checks the log directory against the data folder the settings name and
    /// switches the log off if it lies inside. Returns the notice to show when
    /// the log is off for that reason (now or at the first check).
    pub(crate) fn check_data_dir(&mut self, data_dir: &Path) -> Option<&'static str> {
        if self.dir.as_deref().is_some_and(|d| is_inside(d, data_dir)) {
            self.inside_data_dir = true;
            self.on.store(false, Ordering::Relaxed);
        }
        self.inside_data_dir.then_some(LOGGING_OFF_NOTICE)
    }
}

/// Sets up the global subscriber and the panic hook.
///
/// # Errors
///
/// - [`LogError::Folder`] or [`LogError::File`] if the folder or the log file cannot be created.
/// - [`LogError::Taken`] if a subscriber is already set.
fn install(dir: &Path, on: Arc<AtomicBool>) -> Result<(), LogError> {
    // The appender prunes old files before it creates the directory, and on a
    // missing one prints an error to stderr: create the directory first.
    easy_harvest_store::io::create_dir(dir).map_err(LogError::Folder)?;
    let appender = tracing_appender::rolling::RollingFileAppender::builder()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("easy_harvest")
        .filename_suffix("log")
        .max_log_files(LOG_FILES_KEPT)
        .build(dir)
        .map_err(LogError::File)?;
    // A blocking writer loses nothing at exit.
    let writer = Switchable::new(appender, on);
    let layer = fmt::layer()
        .with_writer(writer)
        .with_ansi(false)
        .with_filter(targets());
    registry().with(layer).try_init().map_err(LogError::Taken)?;
    install_panic_hook();
    Ok(())
}

/// `easy_harvest` at `info`, every other target at `warn`.
fn targets() -> Targets {
    Targets::new()
        .with_target("easy_harvest", LevelFilter::INFO)
        .with_default(LevelFilter::WARN)
}

/// Logs a panic at `error` with its message, location and thread, then runs
/// the hook that was installed before.
fn install_panic_hook() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(ToString::to_string)
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let location = info.location().map(ToString::to_string);
        tracing::error!(
            thread = thread.name().unwrap_or("<unnamed>"),
            location = location.as_deref().unwrap_or("<unknown>"),
            "panic: {message}"
        );
        previous(info);
    }));
}

/// A buffer a test subscriber writes into.
#[cfg(test)]
pub(crate) mod capture {
    use std::io;
    use std::sync::{Arc, LazyLock, Mutex};

    use tracing::Dispatch;
    use tracing::subscriber::NoSubscriber;
    use tracing_subscriber::fmt::MakeWriter;

    #[derive(Clone, Default)]
    pub(crate) struct Buffer(pub(crate) Arc<Mutex<Vec<u8>>>);

    pub(crate) struct BufferWriter(Arc<Mutex<Vec<u8>>>);

    impl io::Write for BufferWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.lock().expect("lock").extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Buffer {
        type Writer = BufferWriter;
        fn make_writer(&'a self) -> BufferWriter {
            BufferWriter(Arc::clone(&self.0))
        }
    }

    /// A second registered subscriber. With only one, `tracing` decides whether a log line is
    /// wanted by the thread that reaches it first; a parallel test would turn it off for all.
    static SECOND: LazyLock<Dispatch> = LazyLock::new(|| Dispatch::new(NoSubscriber::default()));

    /// Runs `f` under a subscriber that writes every event into a buffer and
    /// returns the text written.
    pub(crate) fn capture_log(f: impl FnOnce()) -> String {
        LazyLock::force(&SECOND);
        let buffer = Buffer::default();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(buffer.clone())
            .with_ansi(false)
            .finish();
        tracing::subscriber::with_default(subscriber, f);
        let bytes = buffer.0.lock().expect("lock").clone();
        String::from_utf8(bytes).expect("log is utf-8")
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::capture::Buffer;
    use super::*;

    macro_rules! p {
        ($s:expr) => {
            Some(PathBuf::from($s))
        };
    }

    #[test]
    fn log_dir_per_os_uses_the_matching_directory() {
        let (state, local, cache) = (p!("/state"), p!("/local"), p!("/cache"));
        assert_eq!(
            log_dir_for(Os::Linux, state.clone(), local.clone(), cache.clone()),
            p!("/state/easy_harvest/logs")
        );
        assert_eq!(
            log_dir_for(Os::Windows, state.clone(), local.clone(), cache.clone()),
            p!("/local/easy_harvest/logs")
        );
        assert_eq!(
            log_dir_for(Os::Mac, state, local, cache),
            p!("/cache/easy_harvest/logs")
        );
    }

    #[test]
    fn log_dir_is_none_when_the_needed_directory_is_unknown() {
        // Only the directory of the OS counts: macOS has no state directory.
        assert_eq!(log_dir_for(Os::Mac, None, p!("/l"), None), None);
        assert_eq!(log_dir_for(Os::Linux, None, p!("/l"), p!("/c")), None);
        assert_eq!(log_dir_for(Os::Windows, p!("/s"), None, p!("/c")), None);
    }

    #[test]
    fn is_inside_covers_equal_under_and_outside() {
        let data = Path::new("/data/sync");
        assert!(is_inside(Path::new("/data/sync"), data));
        assert!(is_inside(Path::new("/data/sync/logs"), data));
        assert!(!is_inside(Path::new("/data/other/logs"), data));
        assert!(!is_inside(Path::new("/data"), data));
        // A sibling that only shares a name prefix is not inside.
        assert!(!is_inside(Path::new("/data/sync2/logs"), data));
    }

    #[cfg(unix)]
    #[test]
    fn is_inside_resolves_a_symlinked_parent_of_a_missing_log_dir() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let data = tmp.path().join("data");
        std::fs::create_dir(&data).expect("mkdir");
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&data, &link).expect("symlink");
        // The log folder does not exist yet, as on first run.
        assert!(is_inside(&link.join("logs").join("x"), &data));
        assert!(!is_inside(&tmp.path().join("other").join("logs"), &data));
    }

    #[test]
    fn start_inside_the_data_dir_does_not_install_and_gives_the_notice() {
        let mut logging = Logging::start_in(p!("/data/sync/logs"), Path::new("/data/sync"));
        assert!(!logging.on.load(Ordering::Relaxed));
        assert_eq!(
            logging.check_data_dir(Path::new("/elsewhere")),
            Some(LOGGING_OFF_NOTICE)
        );
        assert_eq!(logging.problem(), None, "the notice says it");
    }

    #[test]
    fn start_without_a_log_dir_does_not_install_and_gives_no_notice() {
        let mut logging = Logging::start_in(None, Path::new("/data/sync"));
        assert!(!logging.on.load(Ordering::Relaxed));
        assert_eq!(logging.check_data_dir(Path::new("/data/sync")), None);
        assert_eq!(
            logging.problem().as_deref(),
            Some("There is no log file: the system names no folder for it.")
        );
    }

    #[test]
    fn unwritable_log_directory_does_not_panic() {
        let tmp = tempfile::tempdir().expect("tempdir");
        let file = tmp.path().join("a_file");
        std::fs::write(&file, b"x").expect("write");
        // A directory below a regular file can never be created.
        let logs = file.join("logs");
        let logging = Logging::start_in(Some(logs.clone()), Path::new("/data/sync"));
        assert!(!logging.on.load(Ordering::Relaxed));
        let told = logging.problem().unwrap();
        assert!(told.starts_with("There is no log file in "), "{told}");
        assert!(told.contains(&logs.display().to_string()), "{told}");
    }

    /// Names the missing log directory the child test installs into.
    const FIRST_RUN_DIR: &str = "EASY_HARVEST_TEST_FIRST_RUN_LOG_DIR";

    /// The child half of [`install_on_a_missing_directory_creates_it_quietly`]:
    /// it sets the global subscriber, so it runs alone in its own process.
    #[test]
    #[ignore = "child process of install_on_a_missing_directory_creates_it_quietly"]
    fn install_on_a_missing_directory_child() {
        // Run by hand with `--ignored` and no parent: nothing to do.
        let Some(dir) = std::env::var_os(FIRST_RUN_DIR).map(PathBuf::from) else {
            return;
        };
        install(&dir, Arc::new(AtomicBool::new(true))).unwrap();
        assert!(dir.is_dir());
    }

    #[test]
    fn install_on_a_missing_directory_creates_it_quietly() {
        let tmp = tempfile::tempdir().expect("tempdir");
        // First run: neither the log folder nor its parent exists yet.
        let dir = tmp.path().join("state").join("logs");
        let out = std::process::Command::new(std::env::current_exe().expect("test binary"))
            .args([
                "--exact",
                "logging::tests::install_on_a_missing_directory_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(FIRST_RUN_DIR, &dir)
            .output()
            .expect("run the child test");
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(out.status.success(), "{stdout}\n{stderr}");
        assert!(stdout.contains("1 passed"), "{stdout}");
        assert!(dir.is_dir());
        assert_eq!(stderr.trim(), "", "install wrote to stderr");
    }

    #[test]
    fn switchable_writer_drops_writes_once_off() {
        let buffer = Buffer::default();
        let on = Arc::new(AtomicBool::new(true));
        let switchable = Switchable::new(buffer.clone(), Arc::clone(&on));

        switchable.make_writer().write_all(b"kept ").expect("write");
        on.store(false, Ordering::Relaxed);
        let mut off = switchable.make_writer();
        assert_eq!(off.write(b"dropped").expect("write"), 7);
        off.flush().expect("flush");

        assert_eq!(*buffer.0.lock().expect("lock"), b"kept ");
    }

    #[test]
    fn check_data_dir_switches_off_and_returns_the_notice() {
        let mut logging = Logging {
            dir: p!("/data/sync/logs"),
            on: Arc::new(AtomicBool::new(true)),
            inside_data_dir: false,
            failed: None,
        };
        assert_eq!(logging.check_data_dir(Path::new("/elsewhere")), None);
        assert!(logging.on.load(Ordering::Relaxed));

        assert_eq!(
            logging.check_data_dir(Path::new("/data/sync")),
            Some(LOGGING_OFF_NOTICE)
        );
        assert!(!logging.on.load(Ordering::Relaxed));
    }

    /// The first thread to reach a log line has no subscriber, as in a parallel test.
    #[test]
    fn a_line_another_thread_reached_first_is_captured() {
        fn line() {
            tracing::warn!("reached twice");
        }
        let log = super::capture::capture_log(|| {
            std::thread::spawn(line).join().expect("thread");
            line();
        });
        assert_eq!(log.matches("reached twice").count(), 1, "{log}");
    }

    #[test]
    fn filter_keeps_info_for_the_app_and_warn_for_others() {
        let buffer = Buffer::default();
        let subscriber = registry().with(
            fmt::layer()
                .with_writer(buffer.clone())
                .with_ansi(false)
                .with_filter(targets()),
        );
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "easy_harvest::x", "app info");
            tracing::info!(target: "reqwest", "dep info");
            tracing::warn!(target: "reqwest", "dep warn");
        });
        let out = String::from_utf8(buffer.0.lock().expect("lock").clone()).expect("utf8");
        assert!(out.contains("app info"), "{out}");
        assert!(!out.contains("dep info"), "{out}");
        assert!(out.contains("dep warn"), "{out}");
    }
}
