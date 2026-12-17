pub mod app;
pub mod autostart;
pub mod harvest;
pub mod logging;
pub mod store;
#[cfg(not(target_os = "macos"))]
pub mod tray;
pub mod ui;

// Paths of the modules that moved to `easy_harvest_core`, until the shims go (ADR-0006).
pub use easy_harvest_core::holidays;
pub use easy_harvest_core::secret;
pub use easy_harvest_core::state;
pub use easy_harvest_core::stats;
pub use easy_harvest_core::time;
pub use easy_harvest_core::unsubmitted;

// Path of the module that moved to `easy_harvest_update`, until the shims go (ADR-0006).
pub use easy_harvest_update::installer as update_installer;
