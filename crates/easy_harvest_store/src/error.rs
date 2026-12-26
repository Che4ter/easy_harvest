use std::path::{Path, PathBuf};

/// What is wrong with a file that is whole and that this version does not understand.
const NOT_UNDERSTOOD: &str =
    "a newer version of Easy Harvest wrote it, or it was changed by hand. Update the app";

/// A failure of the persistence layer.
///
/// `Display` is the cause's text, without the path, so the banners keep
/// their wording; [`StoreError::path`] returns the file for the log.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The file exists but cannot be read.
    #[error("{source}")]
    Read {
        /// The file that could not be read.
        path: PathBuf,
        /// The I/O failure.
        #[source]
        source: std::io::Error,
    },
    /// Creating the directory, writing, syncing or renaming the file failed.
    #[error("{source}")]
    Write {
        /// The file or directory the operation was on.
        path: PathBuf,
        /// The I/O failure.
        #[source]
        source: std::io::Error,
    },
    /// The file is whole, but holds something this version does not know. Without the error of the
    /// parser, which can quote the file.
    #[error("{NOT_UNDERSTOOD}")]
    NotUnderstood {
        /// The file, which is left as it is.
        path: PathBuf,
    },
    /// The data folder has files of a newer version, see [`super::schema`]. Nothing is written there.
    #[error(
        "a newer version of Easy Harvest on another computer has changed the files in this folder. Update the app"
    )]
    NewerFolder {
        /// The number of the folder.
        found: u64,
    },
    /// The file was there earlier in this session. It is not written anew before
    /// [`super::MISSING_WAIT`] is over.
    #[error(
        "its file is missing, it may still be syncing. Try again in a minute. If it is still missing then, it is written anew with what you see here."
    )]
    Missing {
        /// The missing file.
        path: PathBuf,
    },
    /// The value cannot be turned into JSON.
    #[error("{source}")]
    Serialize {
        /// The file the value was meant for.
        path: PathBuf,
        /// The serialisation failure.
        #[source]
        source: serde_json::Error,
    },
    /// One file of the data-folder migration could not be copied.
    #[error("{source}")]
    Copy {
        /// The file that was copied.
        from: PathBuf,
        /// The destination.
        to: PathBuf,
        /// The I/O failure.
        #[source]
        source: std::io::Error,
    },
    /// The data folder does not exist (a drive or network share that is not connected). It is
    /// never created by a save, which would hide the real one.
    #[error(
        "the data folder {path} is not available. Connect its drive or start the sync program, then try again",
        path = path.display()
    )]
    FolderMissing {
        /// The folder.
        path: PathBuf,
    },
    /// The file is damaged and no copy of it could be kept, so it is not replaced.
    #[error(
        "the existing file is damaged and could not be backed up. Check the free space and the permissions of its folder, then try again"
    )]
    NoBackup {
        /// The damaged file.
        path: PathBuf,
    },
    /// The copy in the new data folder differs from the original.
    #[error("the copy is not complete")]
    NotCopied {
        /// The copy.
        path: PathBuf,
    },
    /// A month whose file could not be read at load time is never written.
    #[error(
        "not saving {year}-{month:02}: the existing file could not be read earlier in this session"
    )]
    NotLoaded {
        /// Year of the month.
        year: i32,
        /// Month number, 1 to 12.
        month: u32,
    },
    /// As [`Self::NotLoaded`], for a file that is [`Self::NotUnderstood`].
    #[error("not saving {year}-{month:02}: {NOT_UNDERSTOOD}")]
    MonthNotUnderstood {
        /// Year of the month.
        year: i32,
        /// Month number, 1 to 12.
        month: u32,
    },
}

impl StoreError {
    /// The file the failed operation was on; `None` when no file was involved.
    #[must_use]
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Read { path, .. }
            | Self::Write { path, .. }
            | Self::NotUnderstood { path }
            | Self::Missing { path }
            | Self::Serialize { path, .. }
            | Self::FolderMissing { path }
            | Self::NoBackup { path }
            | Self::NotCopied { path } => Some(path),
            Self::Copy { from, .. } => Some(from),
            Self::NewerFolder { .. } | Self::NotLoaded { .. } | Self::MonthNotUnderstood { .. } => {
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io() -> std::io::Error {
        std::io::Error::other("disk on fire")
    }

    #[test]
    fn display_is_the_cause_and_never_the_path() {
        let path = PathBuf::from("/data/secret-folder/settings.json");
        let errors = [
            StoreError::Read {
                path: path.clone(),
                source: io(),
            },
            StoreError::Write {
                path: path.clone(),
                source: io(),
            },
            StoreError::Copy {
                from: path.clone(),
                to: path,
                source: io(),
            },
        ];
        for e in &errors {
            assert_eq!(e.to_string(), "disk on fire");
        }
        let source = serde_json::from_str::<i32>("x").unwrap_err();
        let expected = source.to_string();
        let serialize = StoreError::Serialize {
            path: PathBuf::from("/data/secret-folder/x.json"),
            source,
        };
        assert_eq!(serialize.to_string(), expected);
    }

    #[test]
    fn not_loaded_text_is_unchanged() {
        let e = StoreError::NotLoaded {
            year: 2026,
            month: 4,
        };
        assert_eq!(
            e.to_string(),
            "not saving 2026-04: the existing file could not be read earlier in this session"
        );
    }

    #[test]
    fn path_names_the_file_of_the_operation() {
        let p = PathBuf::from("/a/b.json");
        let read = StoreError::Read {
            path: p.clone(),
            source: io(),
        };
        assert_eq!(read.path(), Some(p.as_path()));
        let copy = StoreError::Copy {
            from: p.clone(),
            to: PathBuf::from("/c/d.json"),
            source: io(),
        };
        assert_eq!(copy.path(), Some(p.as_path()));
        assert_eq!(
            StoreError::NotLoaded {
                year: 2026,
                month: 1
            }
            .path(),
            None
        );
    }
}
