//! Helpers shared by the ratchet tests (`mod common;`).

use std::fs;
use std::path::{Path, PathBuf};

/// The package roots below `root`: the root itself, then each directory in `crates/`, sorted.
pub(crate) fn package_dirs(root: &Path) -> Vec<PathBuf> {
    let mut packages = vec![root.to_path_buf()];
    if let Ok(crates) = fs::read_dir(root.join("crates")) {
        let mut members: Vec<PathBuf> = crates.filter_map(|e| e.ok().map(|e| e.path())).collect();
        members.sort();
        packages.extend(members.into_iter().filter(|m| m.is_dir()));
    }
    packages
}
