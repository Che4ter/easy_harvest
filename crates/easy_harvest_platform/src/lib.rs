//! The OS integration (ADR-0006): the autostart entry and the system tray.
//!
//! Both have the same interface on every system. Neither module names iced: the app maps the
//! tray's events to its messages.

pub mod autostart;
pub mod tray;
