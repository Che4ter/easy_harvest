#![cfg(test)]
//! The installer end to end, with real processes: this test binary plays the installed app.
//!
//! The test copies itself into a folder and starts the copy. The copy calls
//! `install_and_relaunch` with the bytes of a new version, which starts that version in turn. A
//! new version is this binary with a mark appended; the system's loader ignores the extra bytes.
//! What the copies print is dropped: one of them fails on purpose, which would read like a real
//! failure.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use easy_harvest_update::installer::{InstallError, install_and_relaunch, remove_replaced_version};

/// Set for the copies: the folder they work in.
const FOLDER: &str = "EASY_HARVEST_SELF_UPDATE_TEST";
/// Ends a new version that starts.
const GOOD: &[u8] = b"-good-version";
/// Ends a new version that fails at once.
const FAILING: &[u8] = b"-failing-version";

#[test]
fn an_update_is_installed_or_the_old_version_stays() {
    if let Some(folder) = std::env::var_os(FOLDER) {
        play_the_app(Path::new(&folder));
        return;
    }
    let this = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    let with_mark = |mark: &[u8]| [this.as_slice(), mark].concat();

    let good = with_mark(GOOD);
    let app = Installed::new(&this);
    assert_eq!(app.update(&good), "installed");
    assert!(app.bytes() == good, "the new version is not in place");
    assert!(app.folder().join("started").exists(), "it was not started");
    // Windows removes the replaced version at the next start.
    app.start();
    app.assert_no_leftovers();

    for (case, bytes) in [
        ("not a program", b"not a program".to_vec()),
        ("fails at once", with_mark(FAILING)),
    ] {
        let app = Installed::new(&this);
        let result = app.update(&bytes);
        assert!(result.starts_with("kept: "), "{case}: {result}");
        assert!(app.bytes() == this, "{case}: the old version is gone");
        app.assert_no_leftovers();
    }
}

/// What a copy does: a new version reports its start, the old one installs `new-version`.
fn play_the_app(folder: &Path) {
    let me = std::fs::read(std::env::current_exe().unwrap()).unwrap();
    assert!(!me.ends_with(FAILING), "this version fails on purpose");
    if me.ends_with(GOOD) {
        remove_replaced_version();
        std::fs::write(folder.join("started"), "").unwrap();
        return;
    }
    let new_version = std::fs::read(folder.join("new-version")).unwrap();
    let result = match install_and_relaunch(&new_version) {
        Ok(()) => "installed".to_owned(),
        Err(InstallError::NotAllowed) => "not allowed".to_owned(),
        Err(InstallError::ReplaceFailed(e)) => format!("kept: {e}"),
        Err(InstallError::RelaunchFailed(e)) => format!("broken: {e}"),
    };
    std::fs::write(folder.join("result"), result).unwrap();
}

/// An app folder, with a space in its path, as in `C:\Users\First Last`.
struct Installed {
    dir: tempfile::TempDir,
    exe: PathBuf,
}

impl Installed {
    fn new(bytes: &[u8]) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("easy harvest ")
            .tempdir()
            .unwrap();
        let app = dir.path().join("app");
        std::fs::create_dir(&app).unwrap();
        let exe = app.join(format!("easy_harvest{}", std::env::consts::EXE_SUFFIX));
        // `copy` keeps the executable bit of this binary.
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        assert!(std::fs::read(&exe).unwrap() == bytes);
        Self { dir, exe }
    }

    /// Notes between the processes; apart from the app's own folder.
    fn folder(&self) -> &Path {
        self.dir.path()
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(&self.exe).unwrap()
    }

    fn start(&self) {
        let status = Command::new(&self.exe)
            .env(FOLDER, self.folder())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "{status}");
    }

    fn update(&self, new_version: &[u8]) -> String {
        std::fs::write(self.folder().join("new-version"), new_version).unwrap();
        self.start();
        std::fs::read_to_string(self.folder().join("result")).unwrap()
    }

    fn assert_no_leftovers(&self) {
        let app = self.exe.parent().unwrap();
        let names: Vec<_> = std::fs::read_dir(app)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [self.exe.file_name().unwrap()]);
    }
}
