//! macOS: the app has no tray icon there.

use std::future::{Ready, ready};

use tokio::sync::Notify;

use super::{TrayError, TrayEvent};
use easy_harvest_core::state::work_day::WorkPhase;

/// Without a variant, because none can be started.
#[derive(Debug)]
pub enum Tray {}

impl Tray {
    /// # Errors
    ///
    /// - [`TrayError::NoTray`], always.
    pub fn start(_initial_phase: Option<WorkPhase>) -> Ready<Result<Self, TrayError>> {
        ready(Err(TrayError::NoTray))
    }

    pub fn next_event(&mut self, _phase_changed: &Notify) -> Ready<TrayEvent> {
        match *self {}
    }

    pub fn set_phase(&self, _phase: Option<WorkPhase>) {
        match *self {}
    }
}
