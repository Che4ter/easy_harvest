//! A file that the app has just written where none was, and removes again because the save it belongs
//! to has failed. The caller has checked the number of the folder ([`crate::schema::check`]).

use std::path::Path;

use super::{StoreError, io};

/// Removes the file `path` when it holds `ours`. A file with anything else is from another computer
/// and stays. Returns whether `ours` is gone.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when the file cannot be read.
/// - Returns [`StoreError::Write`] when it cannot be moved or removed.
pub(crate) fn remove(path: &Path, ours: &str) -> Result<bool, StoreError> {
    match io::read(path)? {
        None => return Ok(true),
        Some(found) if found != ours => return Ok(false),
        Some(_) => {}
    }
    // A sync program can replace the file at any moment. What was moved aside is known for sure.
    let aside = path.with_extension("json.taken-back");
    std::fs::rename(path, &aside).map_err(|source| StoreError::Write {
        path: path.to_path_buf(),
        source,
    })?;
    remove_or_put_back(&aside, path, ours)
}

/// Removes the file that was moved from `path` to `aside` when it holds `ours`, else puts it back.
/// Returns whether it is removed.
fn remove_or_put_back(aside: &Path, path: &Path, ours: &str) -> Result<bool, StoreError> {
    let found = io::read(aside);
    if matches!(&found, Ok(Some(found)) if found == ours) {
        std::fs::remove_file(aside).map_err(|source| StoreError::Write {
            path: path.to_path_buf(),
            source,
        })?;
        return Ok(true);
    }
    // Also a file that cannot be read: aside, nobody would look for it.
    put_back(aside, path)?;
    found.map(|_| false)
}

/// Moves `aside` back to `path`. A file that has arrived there meanwhile is newer and stays; the
/// one aside is then kept as a copy beside it.
fn put_back(aside: &Path, path: &Path) -> Result<(), StoreError> {
    match io::rename_new(aside, path) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        moved => {
            return moved.map_err(|source| StoreError::Write {
                path: path.to_path_buf(),
                source,
            });
        }
    }
    let copy = io::keep_as_copy(aside, path, "other-computer")?;
    tracing::warn!(copy = %copy.display(), "a newer file arrived, the one before is kept");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Between moving a file aside and putting it back the next one can arrive.
    #[test]
    fn a_file_that_is_put_back_replaces_no_newer_one() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pensum_history.json");
        let aside = dir.path().join("pensum_history.json.taken-back");
        std::fs::write(&file, "GLaDOS").unwrap();
        // The second one is no text.
        for (contents, name) in [
            (&b"Wheatley"[..], "pensum_history.json.other-computer"),
            (&[0xff, 0xfe], "pensum_history.json.other-computer-2"),
        ] {
            std::fs::write(&aside, contents).unwrap();
            put_back(&aside, &file).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "GLaDOS");
            assert!(!aside.exists());
            assert_eq!(std::fs::read(dir.path().join(name)).unwrap(), contents);
        }
    }

    /// No text at all, as from a file that is only half there.
    #[test]
    fn a_file_that_cannot_be_read_is_not_left_aside() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pensum_history.json");
        let aside = dir.path().join("pensum_history.json.taken-back");
        std::fs::write(&aside, [0xff, 0xfe]).unwrap();
        remove_or_put_back(&aside, &file, "ours").unwrap_err();
        assert_eq!(std::fs::read(&file).unwrap(), [0xff, 0xfe]);
        assert!(!aside.exists());
    }
}
