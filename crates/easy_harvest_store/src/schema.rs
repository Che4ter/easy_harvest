//! `schema.json` in the data folder: which format its files have.
//!
//! The folder is often synced between computers with different versions of the app. One that is too
//! old for the files writes nothing there, so each write looks at the number right before.

use std::io::Read as _;
use std::path::Path;

use serde_json::{Map, Value};

use super::tracked::Stored as _;
use super::{StoreError, employment, io};
use easy_harvest_core::state::employment::Employments;

/// The highest number this version can read. It rises with everything that an older version cannot
/// read or would damage, so that it stops writing. In `employment.json` that is another `origin` or
/// another kind of vacation of a figure, and vacation days per year that are no whole number. A new
/// field that an older version can ignore does not raise it: it stays in the file.
pub(crate) const SCHEMA: u32 = 1;

pub const FILE_NAME: &str = "schema.json";
/// The key of the number.
const VERSION: &str = "version";

/// The most bytes in which a number is looked for. The file of another program can have the same
/// name and any size.
///
/// This binds every later version: a larger file looks damaged to this one, which then offers to
/// replace it, also when its number is higher.
const MAX_BYTES: u64 = 4 << 10;
/// The most bytes that are copied before a damaged file is replaced.
const MAX_COPIED: u64 = 16 << 20;

/// The number of a folder, seen from this version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderSchema {
    /// That of this version, or none beside `employment.json`: a higher one may be on its way.
    Current,
    /// This version can read the files.
    Older(u32),
    /// This version writes nothing in the folder.
    Newer(u64),
    /// Neither the file nor `employment.json`: a new folder, or one of a version before both.
    Missing,
}

/// The file as read just now.
enum File {
    Missing,
    /// Everything in it, and its number.
    Whole(Map<String, Value>, u64),
    /// No number can be told from it.
    Damaged,
}

fn read_file(path: &Path) -> Result<File, StoreError> {
    Ok(read_start(path, MAX_BYTES)?.map_or(File::Missing, |contents| parse(&contents)))
}

/// What a file with these `contents` says.
fn parse(contents: &[u8]) -> File {
    if is_over(contents, MAX_BYTES) {
        return File::Damaged;
    }
    let fields = serde_json::from_slice::<Map<String, Value>>(contents).ok();
    let whole = fields.and_then(|fields| {
        let number = whole_number(fields.get(VERSION)?)?;
        Some(File::Whole(fields, number))
    });
    whole.unwrap_or(File::Damaged)
}

/// The file at `path`, `None` when there is none. Of one with more than `max` bytes it is only the
/// start, which [`is_over`] tells.
fn read_start(path: &Path, max: u64) -> Result<Option<Vec<u8>>, StoreError> {
    let mut contents = Vec::new();
    let read =
        std::fs::File::open(path).and_then(|file| file.take(max + 1).read_to_end(&mut contents));
    match read {
        Ok(_) => Ok(Some(contents)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(source) => {
            let path = path.to_path_buf();
            Err(StoreError::Read { path, source })
        }
    }
}

/// Whether [`read_start`] has found more than `max` bytes.
fn is_over(contents: &[u8], max: u64) -> bool {
    u64::try_from(contents.len()).map_or(true, |len| len > max)
}

/// The whole number in `value`. One that is too large for the type is told as its highest.
fn whole_number(value: &Value) -> Option<u64> {
    let is_huge = |number: f64| number >= 2_f64.powi(64) && number.is_finite();
    value
        .as_u64()
        .or_else(|| value.as_f64().is_some_and(is_huge).then_some(u64::MAX))
}

fn not_understood(path: &Path) -> StoreError {
    StoreError::NotUnderstood {
        path: path.to_path_buf(),
    }
}

/// The number of `data_dir`.
///
/// # Errors
///
/// - Returns [`StoreError::NotUnderstood`] when the file is damaged or holds no number.
/// - Returns [`StoreError::Read`] when it exists but cannot be read.
pub fn read(data_dir: &Path) -> Result<FolderSchema, StoreError> {
    let path = data_dir.join(FILE_NAME);
    match read_file(&path)? {
        File::Missing if employment::is_in(data_dir)? => Ok(FolderSchema::Current),
        File::Missing => Ok(FolderSchema::Missing),
        File::Whole(_, number) => Ok(match u32::try_from(number) {
            Ok(SCHEMA) => FolderSchema::Current,
            Ok(lower) if lower < SCHEMA => FolderSchema::Older(lower),
            _ => FolderSchema::Newer(number),
        }),
        File::Damaged => Err(not_understood(&path)),
    }
}

/// Refuses each write into a folder that this version must not write in. Asked before every write:
/// a sync program can bring a higher number at any time.
///
/// # Errors
///
/// - Returns [`StoreError::NewerFolder`] when the number is higher than [`SCHEMA`].
/// - As [`read`]: a number that cannot be told can be a higher one.
pub(crate) fn check(data_dir: &Path) -> Result<(), StoreError> {
    match read(data_dir)? {
        FolderSchema::Newer(found) => Err(StoreError::NewerFolder { found }),
        FolderSchema::Current | FolderSchema::Older(_) | FolderSchema::Missing => Ok(()),
    }
}

/// Writes `data` to the file `path` in `data_dir`: the one way for a file of the folder.
///
/// # Errors
///
/// - As [`check`]; nothing is written then.
/// - Returns [`StoreError::Write`] when the write failed.
pub(crate) fn write_file(data_dir: &Path, path: &Path, data: &str) -> Result<(), StoreError> {
    check(data_dir)?;
    write_file_if(path, data, &|| may_get_its_name(data_dir, path))
}

/// Asked when the new file `path` of `data_dir` is ready, right before it gets its name.
///
/// With `employment.json` a folder that has none and no number gets that of this version. So a
/// number without the file says that the file is missing.
///
/// # Errors
///
/// - As [`check`], and for `employment.json` as [`write()`].
pub(crate) fn may_get_its_name(data_dir: &Path, path: &Path) -> Result<(), StoreError> {
    if path.ends_with(Employments::FILE_NAME) {
        write(data_dir)
    } else {
        check(data_dir)
    }
}

/// Writes `data` to `path` if `may_write` allows it when all is ready.
pub(crate) fn write_file_if(
    path: &Path,
    data: &str,
    may_write: &dyn Fn() -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    io::atomic_write_if(path, data, may_write)
}

/// [`write_file_if`] for a file that was not there: one that has come meanwhile stays.
///
/// # Errors
///
/// - Returns the error of `may_write`.
/// - Returns [`StoreError::Write`] when the write failed, with the kind `AlreadyExists` when there
///   is something at `path` now.
pub(crate) fn write_new_file_if(
    path: &Path,
    data: &str,
    may_write: &dyn Fn() -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    io::create_if(path, data, may_write)
}

/// Gives `data_dir` the number of this version if it has a lower one, before anything else is written
/// there.
///
/// # Errors
///
/// - As [`write()`].
pub fn raise(data_dir: &Path) -> Result<(), StoreError> {
    match read(data_dir)? {
        FolderSchema::Current | FolderSchema::Missing => Ok(()),
        FolderSchema::Older(_) | FolderSchema::Newer(_) => write(data_dir),
    }
}

/// Gives `data_dir` the number of this version if it has a lower one, or none and no
/// `employment.json` either. What else is in the file stays.
///
/// # Errors
///
/// Nothing is written then:
///
/// - Returns [`StoreError::NewerFolder`] when the number is higher, and an error of [`read()`] when
///   it cannot be told. A damaged one is replaced only by [`replace_damaged`].
/// - Returns [`StoreError::FolderMissing`] when `data_dir` does not exist.
/// - Returns [`StoreError::Write`] when the write failed, also when a file has come meanwhile.
pub fn write(data_dir: &Path) -> Result<(), StoreError> {
    if !data_dir.is_dir() {
        return Err(StoreError::FolderMissing {
            path: data_dir.to_path_buf(),
        });
    }
    let path = data_dir.join(FILE_NAME);
    match read_file(&path)? {
        File::Missing if employment::is_in(data_dir)? => Ok(()),
        File::Missing => io::create(&path, &of_this_version(&path)?),
        File::Whole(_, found) if found > u64::from(SCHEMA) => {
            Err(StoreError::NewerFolder { found })
        }
        File::Whole(fields, number) if number < u64::from(SCHEMA) => {
            write_file(data_dir, &path, &with_number(&path, fields)?)
        }
        File::Whole(..) => Ok(()),
        File::Damaged => Err(not_understood(&path)),
    }
}

/// [`write()`], also over a number that is damaged: the user says that this version may write in the
/// folder. A copy of the damaged file stays beside it.
///
/// # Errors
///
/// - Returns [`StoreError::NoBackup`] when the damaged file is too large for a copy.
/// - As [`write()`].
pub fn replace_damaged(data_dir: &Path) -> Result<(), StoreError> {
    let path = data_dir.join(FILE_NAME);
    match read_start(&path, MAX_COPIED)? {
        Some(contents) if is_over(&contents, MAX_COPIED) => Err(StoreError::NoBackup { path }),
        Some(contents) if matches!(parse(&contents), File::Damaged) => {
            io::keep_copy(&path, &contents, io::CORRUPT)?;
            replace(data_dir, &path, &contents)
        }
        _ => write(data_dir),
    }
}

/// Gives `data_dir` the number of this version in place of a file with the `damaged` contents. With
/// any other contents the file has come meanwhile, and only [`write()`] says what is right.
fn replace(data_dir: &Path, path: &Path, damaged: &[u8]) -> Result<(), StoreError> {
    let is_the_same = || match read_start(path, MAX_COPIED)? {
        Some(found) if found == damaged => Ok(()),
        _ => Err(not_understood(path)),
    };
    match io::atomic_write_if(path, &of_this_version(path)?, &is_the_same) {
        Err(StoreError::NotUnderstood { .. }) => write(data_dir),
        replaced => replaced,
    }
}

/// The text of a new file with the number of this version.
pub(crate) fn of_this_version(path: &Path) -> Result<String, StoreError> {
    with_number(path, Map::new())
}

/// The text of the file with `fields` and the number of this version.
fn with_number(path: &Path, mut fields: Map<String, Value>) -> Result<String, StoreError> {
    fields.insert(VERSION.to_owned(), SCHEMA.into());
    io::to_json(path, &fields)
}

#[cfg(test)]
mod tests;
