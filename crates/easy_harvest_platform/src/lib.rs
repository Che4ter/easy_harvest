//! The OS integration (ADR-0006): the autostart entry and the system tray.
//!
//! `tray` is compiled everywhere except macOS. Neither module names iced: the app maps the
//! tray's events to its messages.

pub mod autostart;
#[cfg(not(target_os = "macos"))]
pub mod tray;
