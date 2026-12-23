//! Replaces the running executable and can put the previous one back.
//!
//! The new file is written and synced next to the executable first; the executable itself is
//! only ever renamed, and every failure leaves it, or puts it back, at its path. The previous
//! version stays beside it as `<name>.old` until the new one has shown that it works.

use std::ffi::OsString;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Where the previous version is kept: `<name>.old` in the executable's folder.
pub(crate) fn previous_path(exe: &Path) -> PathBuf {
    let mut name = exe.file_name().map_or_else(OsString::new, OsString::from);
    name.push(".old");
    exe.with_file_name(name)
}

/// Puts `bytes` in place of `exe` and keeps the previous version at [`previous_path`].
pub(crate) fn replace(exe: &Path, bytes: &[u8]) -> io::Result<()> {
    let previous = previous_path(exe);
    remove_if_present(&previous)?;
    let staged = stage(exe, bytes)?;
    let swapped = swap(exe, &staged, &previous);
    if swapped.is_err() {
        remove_logged(&staged);
    }
    swapped
}

/// Puts the previous version back in place of `exe`.
pub(crate) fn roll_back(exe: &Path) -> io::Result<()> {
    std::fs::rename(previous_path(exe), exe)
}

/// Deletes the previous version if there is one; a failure is logged only.
pub(crate) fn remove_previous(exe: &Path) {
    if let Err(e) = remove_if_present(&previous_path(exe)) {
        tracing::warn!(error = %e, "could not remove the previous version");
    }
}

/// Writes `bytes` to a new file next to `exe`, with its permissions, synced to disk.
///
/// `create_new` never follows a link or opens a file someone else put there.
fn stage(exe: &Path, bytes: &[u8]) -> io::Result<PathBuf> {
    let permissions = exe.metadata()?.permissions();
    let staged = exe.with_file_name(format!(".easy_harvest-update-{}.tmp", std::process::id()));
    remove_if_present(&staged)?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&staged)?;
    let written = file
        .write_all(bytes)
        .and_then(|()| file.set_permissions(permissions))
        .and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = written {
        remove_logged(&staged);
        return Err(e);
    }
    Ok(staged)
}

/// Unix replaces the path in one step, so the executable is never missing.
#[cfg(unix)]
fn swap(exe: &Path, staged: &Path, previous: &Path) -> io::Result<()> {
    std::fs::copy(exe, previous)?;
    std::fs::rename(staged, exe).inspect_err(|_| remove_logged(previous))
}

/// Windows cannot overwrite a running executable, only rename it.
#[cfg(not(unix))]
fn swap(exe: &Path, staged: &Path, previous: &Path) -> io::Result<()> {
    swap_by_renaming(exe, staged, previous)
}

/// Moves `exe` to `previous` and `staged` to `exe`; if the second step fails, `exe` is put back.
#[cfg(any(test, not(unix)))]
fn swap_by_renaming(exe: &Path, staged: &Path, previous: &Path) -> io::Result<()> {
    std::fs::rename(exe, previous)?;
    let Err(e) = std::fs::rename(staged, exe) else {
        return Ok(());
    };
    if let Err(back) = std::fs::rename(previous, exe) {
        return Err(not_put_back(&e, &back, previous));
    }
    Err(e)
}

#[cfg(any(test, not(unix)))]
fn not_put_back(e: &io::Error, back: &io::Error, previous: &Path) -> io::Error {
    // Not the kind of `back`: a lack of rights would be told as if nothing had changed.
    io::Error::other(format!(
        "{e}; the previous version could not be put back ({back}) and is at {}",
        previous.display()
    ))
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn remove_logged(path: &Path) {
    if let Err(e) = remove_if_present(path) {
        tracing::warn!(error = %e, "could not remove a file of the failed update");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("easy_harvest.exe");
        std::fs::write(&exe, b"old").unwrap();
        (dir, exe)
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn replace_keeps_the_previous_version_beside_the_new_one() {
        let (dir, exe) = installed();
        replace(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(previous_path(&exe)).unwrap(), b"old");
        assert_eq!(
            files(dir.path()),
            ["easy_harvest.exe", "easy_harvest.exe.old"]
        );
    }

    #[test]
    fn roll_back_restores_the_previous_version() {
        let (dir, exe) = installed();
        replace(&exe, b"new").unwrap();
        roll_back(&exe).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(files(dir.path()), ["easy_harvest.exe"]);
    }

    #[test]
    fn a_second_replace_overwrites_the_kept_version() {
        let (_dir, exe) = installed();
        replace(&exe, b"new").unwrap();
        replace(&exe, b"newer").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"newer");
        assert_eq!(std::fs::read(previous_path(&exe)).unwrap(), b"new");
    }

    /// The failure that used to leave the install path empty on Windows.
    #[test]
    fn a_failed_second_rename_puts_the_executable_back() {
        let (dir, exe) = installed();
        let missing = dir.path().join("missing.tmp");
        let err = swap_by_renaming(&exe, &missing, &previous_path(&exe)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(files(dir.path()), ["easy_harvest.exe"]);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_cannot_be_replaced_leaves_no_copy_behind() {
        let (dir, exe) = installed();
        let missing = dir.path().join("missing.tmp");
        swap(&exe, &missing, &previous_path(&exe)).unwrap_err();
        assert_eq!(std::fs::read(&exe).unwrap(), b"old");
        assert_eq!(files(dir.path()), ["easy_harvest.exe"]);
    }

    /// The path of the only copy has to reach the user, whatever kept it from its place.
    #[test]
    fn a_program_that_is_missing_now_is_no_lack_of_rights() {
        let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
        let e = not_put_back(&denied(), &denied(), Path::new("apps/easy_harvest.exe.old"));
        assert_ne!(e.kind(), io::ErrorKind::PermissionDenied);
        assert!(e.to_string().contains("easy_harvest.exe.old"), "{e}");
    }

    #[test]
    fn swap_by_renaming_replaces_and_keeps_the_previous_version() {
        let (dir, exe) = installed();
        let staged = dir.path().join("staged.tmp");
        std::fs::write(&staged, b"new").unwrap();
        swap_by_renaming(&exe, &staged, &previous_path(&exe)).unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(previous_path(&exe)).unwrap(), b"old");
    }

    #[cfg(unix)]
    #[test]
    fn staging_keeps_the_mode_and_never_writes_through_a_link() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, exe) = installed();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o750)).unwrap();
        let victim = dir.path().join("victim");
        std::fs::write(&victim, b"keep").unwrap();
        let name = format!(".easy_harvest-update-{}.tmp", std::process::id());
        std::os::unix::fs::symlink(&victim, dir.path().join(name)).unwrap();

        replace(&exe, b"new").unwrap();

        assert_eq!(std::fs::read(&victim).unwrap(), b"keep");
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let mode = exe.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
    }
}
