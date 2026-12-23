//! File I/O of the persisted data.
//!
//! `load` per store and the save that applies only this session's changes (`tracked`), the
//! atomic write and tolerant load (`io`), `StoreError`, the
//! data-folder pointer (`bootstrap`) and the API token storage (`token`). The data types
//! themselves live in `easy_harvest_core::state`.

pub mod bootstrap;
pub mod cache;
pub mod error;
pub mod favorites;
mod files;
pub mod io;
pub mod leftovers;
mod merge;
pub mod migrate;
pub mod overtime_adjustments;
pub mod pensum_history;
pub mod persistence;
pub mod project_budgets;
pub mod project_tracking_layout;
#[cfg(unix)]
pub mod rights;
pub mod settings;
pub mod team;
pub mod templates;
pub mod token;
pub mod tracked;

pub use error::StoreError;
pub use tracked::{NotTakenOver, Seen, Tracked};
