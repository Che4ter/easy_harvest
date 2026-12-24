//! The system tray. Every system has a [`Tray`]; on macOS there is none to start ([`EXISTS`]).

use std::sync::mpsc::RecvTimeoutError;

#[cfg(not(target_os = "macos"))]
mod icon;
#[cfg(target_os = "macos")]
mod none;

#[cfg(not(target_os = "macos"))]
pub use icon::Tray;
#[cfg(target_os = "macos")]
pub use none::Tray;

/// Whether the app can have a tray icon on this system. Where it cannot, [`Tray::start`] fails with
/// [`TrayError::NoTray`].
pub const EXISTS: bool = cfg!(not(target_os = "macos"));

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayAction {
    ToggleWindow,
    StartDay,
    StartBreak,
    EndBreak,
    EndDay,
    ResumeDay,
    Quit,
}

/// What [`Tray::next_event`] wakes up for while the tray runs.
#[derive(Debug)]
pub enum TrayEvent {
    /// The user picked a tray menu item or clicked the icon.
    Action(TrayAction),
    /// The desktop shows tray icons now.
    HostFound,
    /// The desktop shows no tray icons. It can start to at any time.
    HostGone,
    /// The app signalled a work-phase change; the caller sets the new phase.
    PhaseChanged,
    /// The tray thread has ended and the icon with it: no other event comes any more.
    Ended,
}

/// Why the tray thread could not start.
///
/// Each variant's text is what is logged for a failed start.
#[derive(Debug, thiserror::Error)]
pub enum TrayError {
    /// GTK, which the Linux tray needs, cannot be initialised.
    #[cfg(target_os = "linux")]
    #[error("GTK init failed")]
    GtkInit,
    /// The embedded tray icon pixels are rejected.
    #[cfg(not(target_os = "macos"))]
    #[error("Icon error: {0}")]
    Icon(#[source] tray_icon::BadIcon),
    /// The platform refuses to create the tray icon.
    #[cfg(not(target_os = "macos"))]
    #[error("TrayIcon build error: {0}")]
    Build(#[source] tray_icon::Error),
    /// The OS thread that owns the tray icon cannot be spawned.
    #[error("Thread spawn error: {0}")]
    ThreadSpawn(#[source] std::io::Error),
    /// The tray thread did not report back within 5 seconds, or ended first.
    #[error("Tray init timed out")]
    InitTimedOut(#[source] RecvTimeoutError),
    /// The app has no tray icon on this system.
    #[error("no tray on this system")]
    NoTray,
}
