//! `employment.json` in the data folder.

use std::path::{Path, PathBuf};

use super::io::{self, LoadProblem};
use super::tracked::{Stored, Tracked};
use super::{StoreError, schema};
use easy_harvest_core::state::employment::Employments;

impl Stored for Employments {
    const FILE_NAME: &'static str = "employment.json";
}

/// How [`load`] found `employment.json`.
#[derive(Debug)]
pub enum EmploymentFile {
    /// The file was read; the facts are its contents.
    Found,
    /// No file exists; there are no facts.
    Missing,
    /// The file exists but cannot be used; there are no facts.
    Unusable(LoadProblem),
}

/// Load the facts from `employment.json` in `data_dir`, and how the file was found.
///
/// No facts from an [`EmploymentFile::Unusable`] say nothing about anybody. Do not save them:
/// [`Tracked::save`] replaces a corrupt file after a backup, and what was entered would be gone from
/// the app without a word.
pub fn load(data_dir: &Path) -> (Tracked<Employments>, EmploymentFile) {
    match Tracked::load_existing(data_dir) {
        Ok(Some(facts)) => (facts, EmploymentFile::Found),
        Ok(None) => (Tracked::default(), EmploymentFile::Missing),
        Err(problem) => (Tracked::default(), EmploymentFile::Unusable(problem)),
    }
}

/// Whether `data_dir` has the file.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when that cannot be told.
pub fn is_in(data_dir: &Path) -> Result<bool, StoreError> {
    let path = data_dir.join(Employments::FILE_NAME);
    path.try_exists()
        .map_err(|source| StoreError::Read { path, source })
}

/// Keep a copy of `employment.json` in `data_dir`, for a setup that replaces what is in it. Returns
/// the copy, `None` when there is no file.
///
/// # Errors
///
/// - Returns [`StoreError::NewerFolder`] when `data_dir` has files of a newer version.
/// - Returns [`StoreError::Read`] when the file cannot be read.
/// - Returns [`StoreError::Write`] when the copy cannot be made.
pub fn back_up(data_dir: &Path) -> Result<Option<PathBuf>, StoreError> {
    schema::check(data_dir)?;
    let path = data_dir.join(Employments::FILE_NAME);
    let contents = io::read(&path)?;
    contents
        .map(|contents| io::keep_copy(&path, contents.as_bytes(), "before-setup"))
        .transpose()
}

#[cfg(test)]
mod tests;
