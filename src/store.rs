//! File I/O of the persisted data.
//!
//! `load`/`save` per store, the atomic write and tolerant load (`io`), `StoreError`, the
//! data-folder pointer (`bootstrap`) and the API token storage (`token`). The data types
//! themselves live in `state`.

pub mod bootstrap;
pub mod error;
pub mod io;
pub mod persistence;
pub mod settings;
pub mod token;

pub use error::StoreError;
