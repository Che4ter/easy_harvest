//! File I/O of the persisted data.
//!
//! The load of a store and the save that applies only this session's changes (`tracked`), the
//! atomic write and tolerant load (`io`), `StoreError`, the
//! data-folder pointer (`bootstrap`) and the API token storage (`token`). The data types
//! themselves live in `easy_harvest_core::state`.

pub mod bootstrap;
pub mod cache;
pub mod conflict_copies;
pub mod employment;
pub mod error;
mod file_mark;
mod files;
pub mod io;
pub mod leftovers;
mod merge;
pub mod migrate;
pub mod persistence;
#[cfg(unix)]
pub mod rights;
pub mod schema;
pub mod settings;
mod stored;
mod taken_back;
pub mod token;
pub mod tracked;

pub use error::StoreError;
pub use file_mark::MISSING_WAIT;
pub use tracked::{NotTakenOver, Seen, Tracked};
