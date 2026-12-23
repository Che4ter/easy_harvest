//! The lines of the red banner, one for each thing that can go wrong.

use std::fmt::Display;

use super::EasyHarvest;
use super::startup::{remove_banner_lines, replace_banner_line};

#[cfg(test)]
mod tests;

/// Notes in `banner` how something ended. A failure is the line "`what`: cause" in the place of an
/// earlier one of the same thing, and a success removes that line. The other lines stay.
pub(super) fn note_outcome<T, E: Display>(
    banner: &mut Option<String>,
    what: &str,
    result: &Result<T, E>,
) {
    let start = format!("{what}: ");
    let is_same = |line: &str| line.starts_with(&start);
    match result {
        Ok(_) => remove_banner_lines(banner, is_same),
        Err(e) => {
            let cause = e.to_string().lines().collect::<Vec<_>>().join(" ");
            replace_banner_line(banner, is_same, &format!("{start}{cause}"));
        }
    }
}

impl EasyHarvest {
    /// [`note_outcome`] in the banner of the app.
    pub(super) fn note_outcome<T, E: Display>(&mut self, what: &str, result: &Result<T, E>) {
        note_outcome(&mut self.error_banner, what, result);
    }
}
