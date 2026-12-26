//! A data file can be a link that the user made, for example into a folder they keep under version
//! control. A save changes what it leads to, and the link stays.
#![cfg(test)]
#![cfg(unix)]

use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};

use easy_harvest_core::state::settings::Settings;
use easy_harvest_store::settings::save;
use tempfile::TempDir;

/// A data folder whose `settings.json` leads to `shared.json` in another folder.
fn linked() -> (TempDir, Settings, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let elsewhere = dir.path().join("dotfiles");
    std::fs::create_dir(&elsewhere).unwrap();
    let settings = Settings::new(dir.path().join("data"));
    std::fs::create_dir(&settings.data_dir).unwrap();
    let link = settings.data_dir.join("settings.json");
    // Relative, as most people make them.
    symlink("../dotfiles/shared.json", &link).unwrap();
    (dir, settings, link, elsewhere.join("shared.json"))
}

fn count(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn a_save_through_a_link_changes_its_target_and_keeps_the_link() {
    let (_dir, settings, link, shared) = linked();
    std::fs::write(&shared, "{}").unwrap();
    std::fs::set_permissions(&shared, std::fs::Permissions::from_mode(0o640)).unwrap();

    save(&settings).unwrap();

    assert!(link.is_symlink());
    let text = std::fs::read_to_string(&shared).unwrap();
    assert!(text.contains("account_id"), "{text}");
    let mode = shared.metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640, "the user chose who can read it");
    assert_eq!(count(shared.parent().unwrap()), 1, "no temporary file");
    assert_eq!(count(&settings.data_dir), 1);
}

/// The drive it leads to is not mounted, or the file is still syncing.
#[test]
fn a_link_that_leads_nowhere_is_not_replaced() {
    let (_dir, settings, link, shared) = linked();
    save(&settings).unwrap_err();
    assert!(link.is_symlink());
    assert!(!shared.exists());
    assert_eq!(count(&settings.data_dir), 1);
}
