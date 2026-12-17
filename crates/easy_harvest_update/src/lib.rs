//! The self-update (ADR-0006): the release check and the installer.
//!
//! The crate reads no `env!`: the app passes its own version and repository URL, so every
//! request names the app's version and not this crate's.

pub mod installer;
pub mod release;

/// The `User-Agent` of every request: the app's name and the version the app passed.
fn user_agent(app_version: &str) -> String {
    format!("easy-harvest/{app_version}")
}
