//! Where this copy of the app is installed: whether it may look for updates and can replace itself.

use std::io;
use std::path::{Path, PathBuf};

/// A file of this name beside the program file, or beside the macOS bundle, switches updates off,
/// whatever it holds. It is for an IT department that installs the app and its new versions itself.
pub(crate) const UPDATES_OFF: &str = "updates-off";

/// The program file of an installed app.
#[derive(Debug, Clone)]
pub struct Installation {
    program: PathBuf,
}

impl Installation {
    /// The running app. Ask at the start: once another program has replaced the file, Linux no
    /// longer names its path.
    ///
    /// # Errors
    ///
    /// Returns the system's error if it does not name the program file or the file is gone.
    pub fn current() -> io::Result<Self> {
        let program = std::env::current_exe()?.canonicalize()?;
        Ok(Self { program })
    }

    /// The app whose program file is `program`.
    pub const fn at(program: PathBuf) -> Self {
        Self { program }
    }

    pub(crate) fn program(&self) -> &Path {
        &self.program
    }

    /// Whether `UPDATES_OFF` lies in the folder of the app.
    ///
    /// A file that cannot be looked at counts as there: only a missing one leaves updates on.
    pub fn updates_are_off(&self) -> bool {
        let Some(folder) = self.folder() else {
            return false;
        };
        let found = folder.join(UPDATES_OFF).symlink_metadata();
        !matches!(found, Err(e) if e.kind() == io::ErrorKind::NotFound)
    }

    /// The folder the app lies in, which an update has to write to: the program's, or the one
    /// around its macOS bundle (`Name.app/Contents/MacOS/program`).
    fn folder(&self) -> Option<&Path> {
        let folder = self.program.parent()?;
        let bundle = folder
            .ends_with("Contents/MacOS")
            .then(|| folder.ancestors().nth(2))
            .flatten()
            .filter(|bundle| {
                bundle
                    .extension()
                    .is_some_and(|extension| extension == "app")
            });
        bundle.map_or(Some(folder), Path::parent)
    }

    /// Whether an update could be put in place, tried with a file that is removed again.
    pub fn can_replace_itself(&self) -> bool {
        let Some(folder) = self.folder() else {
            return false;
        };
        let tried = create_and_remove(&folder.join(test_file_name()));
        if let Err(e) = &tried {
            tracing::info!(error = %e, "this copy cannot replace itself");
        }
        tried.is_ok()
    }
}

/// Another name each time: two users of one folder must not meet at the same file.
fn test_file_name() -> String {
    format!(".easy_harvest-write-test-{:016x}", crate::random_number())
}

/// Never opens a file that is there already.
fn create_and_remove(file: &Path) -> io::Result<()> {
    // Closed at once: Windows removes no open file.
    drop(
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(file)?,
    );
    std::fs::remove_file(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(program: &str) -> (tempfile::TempDir, Installation) {
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join(program);
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, "program").unwrap();
        (dir, Installation::at(program))
    }

    #[test]
    fn a_file_beside_the_program_switches_updates_off() {
        let (dir, app) = installed("easy_harvest");
        assert!(!app.updates_are_off());
        let marker = dir.path().join(UPDATES_OFF);
        for content in ["", "managed by IT"] {
            std::fs::write(&marker, content).unwrap();
            assert!(app.updates_are_off(), "{content:?}");
        }
        std::fs::remove_file(&marker).unwrap();
        assert!(!app.updates_are_off());
    }

    /// A file inside the bundle would break its signature, and a new version would remove it.
    #[test]
    fn beside_an_app_bundle_the_file_counts_and_inside_it_does_not() {
        let (dir, app) = installed("Easy Harvest.app/Contents/MacOS/easy_harvest");
        std::fs::write(app.program.with_file_name(UPDATES_OFF), "").unwrap();
        assert!(!app.updates_are_off());
        std::fs::write(dir.path().join(UPDATES_OFF), "").unwrap();
        assert!(app.updates_are_off());
    }

    /// What it points to may be out of reach for the user.
    #[cfg(unix)]
    #[test]
    fn a_link_without_a_target_counts_as_the_file() {
        let (dir, app) = installed("easy_harvest");
        std::os::unix::fs::symlink("missing", dir.path().join(UPDATES_OFF)).unwrap();
        assert!(app.updates_are_off());
    }

    /// It may be there, and an IT that put it there does not want a request to GitHub.
    #[cfg(unix)]
    #[test]
    fn a_file_that_cannot_be_looked_at_counts_as_there() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, app) = installed("easy_harvest");
        let mode = |mode| {
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o000);
        let are_off = app.updates_are_off();
        mode(0o700);
        assert!(are_off);
    }

    #[test]
    fn a_writable_folder_can_be_updated_and_keeps_no_trace_of_the_test() {
        let (dir, app) = installed("easy_harvest");
        assert!(app.can_replace_itself());
        assert!(app.can_replace_itself());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_file_of_the_user_is_never_touched_by_the_test() {
        assert_ne!(test_file_name(), test_file_name());
        let (dir, _app) = installed("easy_harvest");
        let theirs = dir.path().join("theirs");
        std::fs::write(&theirs, "keep").unwrap();
        create_and_remove(&theirs).unwrap_err();
        assert_eq!(std::fs::read(&theirs).unwrap(), b"keep");
    }

    #[test]
    fn a_folder_that_takes_no_file_cannot_be_updated() {
        let dir = tempfile::tempdir().unwrap();
        let app = Installation::at(dir.path().join("missing").join("easy_harvest"));
        assert!(!app.can_replace_itself());
    }

    #[cfg(unix)]
    #[test]
    fn a_write_protected_folder_cannot_be_updated() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, app) = installed("easy_harvest");
        let mode = |mode| {
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(mode)).unwrap();
        };
        mode(0o500);
        let can_replace_itself = app.can_replace_itself();
        mode(0o700);
        assert!(!can_replace_itself);
    }

    /// On macOS the whole bundle is replaced, so the folder around it counts.
    #[test]
    fn the_folder_of_an_app_bundle_is_the_one_around_it() {
        for (program, folder) in [
            ("apps/Easy Harvest.app/Contents/MacOS/easy_harvest", "apps"),
            ("apps/easy_harvest", "apps"),
            ("tools/Contents/MacOS/easy_harvest", "tools/Contents/MacOS"),
        ] {
            let app = Installation::at(program.into());
            assert_eq!(app.folder(), Some(Path::new(folder)), "{program}");
        }
    }
}
