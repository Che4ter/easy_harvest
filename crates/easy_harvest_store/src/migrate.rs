//! Changing the data folder: whether a folder holds data already, and copying the data files
//! into one that does not. No existing file is ever overwritten.

use std::path::{Path, PathBuf};

use super::files::FILES;
use super::io;
use super::leftovers::is_temp_name;
use super::{StoreError, token};

const WORK_DAYS: &str = "work_days";

/// What else the app makes in its folder, beside backups and temporary files.
const OTHERS: [&str; 3] = [WORK_DAYS, "cache", token::LEGACY_FILE];

/// What the system puts into a folder by itself.
const OF_THE_SYSTEM: [&str; 3] = ["desktop.ini", "Thumbs.db", ".DS_Store"];

/// Whether the app makes files of this `name`: a store, its backup (`settings.json.corrupt-2`), a
/// temporary file, or one of [`OTHERS`].
pub(crate) fn is_own_name(name: &str) -> bool {
    OTHERS.contains(&name) || FILES.iter().any(|file| name.starts_with(file)) || is_temp_name(name)
}

/// Whether the system puts files of this `name` into folders.
pub(crate) fn is_of_the_system(name: &str) -> bool {
    OF_THE_SYSTEM.iter().any(|s| s.eq_ignore_ascii_case(name))
}

/// Whether `dir` is in use for something else: it holds files, and none of this app. A folder that
/// a sync program is still filling can hold no data yet, but already an empty `work_days/`.
#[must_use]
pub fn is_used_otherwise(dir: &Path) -> bool {
    let Ok(mut names) = names_in(dir) else {
        return false;
    };
    names.retain(|name| !is_of_the_system(name));
    !names.is_empty() && !names.iter().any(|name| is_own_name(name))
}

/// Whether the app has been in `dir` before: it made something there, if only an empty
/// `work_days/`.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when that cannot be told because the folder cannot be read.
pub fn was_used(dir: &Path) -> Result<bool, StoreError> {
    let names = names_in(dir).map_err(|source| StoreError::Read {
        path: dir.to_path_buf(),
        source,
    })?;
    Ok(names.iter().any(|name| is_own_name(name)))
}

/// The names of the files and folders in `dir`.
fn names_in(dir: &Path) -> std::io::Result<Vec<String>> {
    std::fs::read_dir(dir)?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect()
}

/// Whether `a` and `b` are the same folder, also through a link or in another spelling.
#[must_use]
pub fn is_same_folder(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Whether `dir` holds data of this app: its settings, one of its stores or a month of work days.
///
/// # Errors
///
/// - Returns [`StoreError::Read`] when that cannot be told because the folder cannot be read.
pub fn holds_data(dir: &Path) -> Result<bool, StoreError> {
    let read = |path: &Path| {
        let path = path.to_path_buf();
        |source| StoreError::Read { path, source }
    };
    for name in FILES {
        let file = dir.join(name);
        if file.try_exists().map_err(read(&file))? {
            return Ok(true);
        }
    }
    Ok(month_files(&dir.join(WORK_DAYS))?
        .iter()
        .any(|file| file.extension().is_some_and(|ext| ext == "json")))
}

/// The files in the `work_days` folder `dir`; none when it does not exist.
fn month_files(dir: &Path) -> Result<Vec<PathBuf>, StoreError> {
    let read = |source| StoreError::Read {
        path: dir.to_path_buf(),
        source,
    };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(read(e)),
    };
    let mut files = Vec::new();
    for entry in entries {
        let path = entry.map_err(read)?.path();
        if path.is_file() && path.extension().is_none_or(|ext| ext != "tmp") {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// What [`create_writable`] and the copies after it created, so that a move that fails later can take it back.
#[derive(Debug, Default)]
#[must_use = "a move that fails later has to call `undo`"]
pub struct Copied {
    files: Vec<PathBuf>,
    folders: Vec<PathBuf>,
}

impl Copied {
    /// Creates `dir`, remembering the folders that did not exist before.
    fn create_dir(&mut self, dir: &Path) -> Result<(), StoreError> {
        let new: Vec<PathBuf> = dir
            .ancestors()
            .take_while(|d| !d.exists())
            .map(Path::to_path_buf)
            .collect();
        // Remembered first: a failure can leave some of them behind.
        self.folders.extend(new.into_iter().rev());
        io::create_dir(dir)
    }

    /// Removes the copies and the folders created for them, as far as they are empty then. The
    /// copies would count as data of their own when the user tries again.
    pub fn undo(self) {
        for file in self.files {
            if let Err(e) = std::fs::remove_file(&file)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(path = %file.display(), error = %e, "could not remove a copied file");
            }
        }
        for folder in self.folders.iter().rev() {
            if let Err(e) = std::fs::remove_dir(folder) {
                tracing::info!(path = %folder.display(), error = %e, "a new folder was kept");
            }
        }
    }
}

/// Creates `dir` with its parents, if it does not exist, and checks that files can be created in
/// it. What it returns takes the copies then.
///
/// # Errors
///
/// - Returns [`StoreError::Write`] when one of the two fails; new folders are removed again then.
pub fn create_writable(dir: &Path) -> Result<Copied, StoreError> {
    let mut created = Copied::default();
    let result = created
        .create_dir(dir)
        .and_then(|()| io::check_writable(dir));
    match result {
        Ok(()) => Ok(created),
        Err(e) => {
            created.undo();
            Err(e)
        }
    }
}

/// A file whose copy waits under a temporary name.
struct Waiting {
    from: PathBuf,
    copy: PathBuf,
    to: PathBuf,
}

impl Copied {
    /// Copies the data files from `old_dir` to `new_dir` and reads each copy back. Files that do
    /// not exist in the old location are skipped, and so is `cache/`, which is downloaded again.
    ///
    /// They get their names only when all of them are there: a copy that is cut off in the middle
    /// leaves temporary files, which are no data ([`holds_data`]), and not half a folder.
    ///
    /// # Errors
    ///
    /// - Returns every [`StoreError`] when a file could not be read or copied; what was copied is removed again then. A file that exists in `new_dir` is such an error, it is never overwritten.
    pub fn add_data_files(
        mut self,
        old_dir: &Path,
        new_dir: &Path,
    ) -> Result<Self, Vec<StoreError>> {
        let mut errors = Vec::new();
        let mut waiting = Vec::new();
        for name in FILES {
            waiting.extend(self.copy_aside(&old_dir.join(name), &new_dir.join(name), &mut errors));
        }
        let new_months = new_dir.join(WORK_DAYS);
        match month_files(&old_dir.join(WORK_DAYS)) {
            Ok(files) if files.is_empty() => {}
            Ok(files) => match self.create_dir(&new_months) {
                Ok(()) => {
                    for file in &files {
                        let name = file.file_name().unwrap_or_default();
                        waiting.extend(self.copy_aside(file, &new_months.join(name), &mut errors));
                    }
                }
                Err(e) => errors.push(e),
            },
            Err(e) => errors.push(e),
        }
        if errors.is_empty() {
            for file in waiting {
                self.name(file, &mut errors);
            }
        }
        if errors.is_empty() {
            Ok(self)
        } else {
            self.undo();
            Err(errors)
        }
    }

    /// Copies one file if it exists, for [`Self::name`]; a failure is added to `errors`.
    fn copy_aside(
        &mut self,
        from: &Path,
        to: &Path,
        errors: &mut Vec<StoreError>,
    ) -> Option<Waiting> {
        let copied = match std::fs::read(from) {
            Ok(data) => io::write_beside(to, &data).map(|copy| (data, copy)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(e) => Err(e),
        };
        let (data, copy) = copied
            .map_err(|source| errors.push(copy_error(from, to, source)))
            .ok()?;
        self.files.push(copy.clone());
        if !std::fs::read(&copy).is_ok_and(|copy| copy == data) {
            errors.push(StoreError::NotCopied {
                path: to.to_path_buf(),
            });
        }
        Some(Waiting {
            from: from.to_path_buf(),
            copy,
            to: to.to_path_buf(),
        })
    }

    /// Gives a copy its name. Refuses a file that is there, also one that came after the folder was
    /// looked at (FS-01).
    fn name(&mut self, file: Waiting, errors: &mut Vec<StoreError>) {
        match io::rename_new(&file.copy, &file.to) {
            Ok(()) => self.files.push(file.to),
            Err(source) => errors.push(copy_error(&file.from, &file.to, source)),
        }
    }
}

fn copy_error(from: &Path, to: &Path, source: std::io::Error) -> StoreError {
    StoreError::Copy {
        from: from.to_path_buf(),
        to: to.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy_data_files(old_dir: &Path, new_dir: &Path) -> Result<Copied, Vec<StoreError>> {
        let created = create_writable(new_dir).map_err(|e| vec![e])?;
        created.add_data_files(old_dir, new_dir)
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    /// Also a folder where only the copy of a history is left.
    #[test]
    fn a_copy_of_the_history_is_a_file_of_the_app() {
        let tmp = tempfile::tempdir().unwrap();
        let history = tmp.path().join("pensum_history.json");
        write(&history, "{}");
        let copy = crate::pensum_history::back_up(tmp.path()).unwrap();
        assert!(copy.is_some());
        std::fs::remove_file(history).unwrap();
        assert!(was_used(tmp.path()).unwrap());
        assert!(!is_used_otherwise(tmp.path()));
    }

    #[test]
    fn copies_every_store_and_month() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("a").join("new"));
        let names: Vec<PathBuf> = FILES
            .iter()
            .map(PathBuf::from)
            .chain([Path::new(WORK_DAYS).join("2025-01.json")])
            .collect();
        for name in &names {
            write(&old.join(name), &name.to_string_lossy());
        }
        let _copied = copy_data_files(&old, &new).unwrap();
        for name in &names {
            assert_eq!(
                std::fs::read_to_string(new.join(name)).unwrap(),
                name.to_string_lossy()
            );
        }
    }

    /// Whoever tries again after the app was ended there gets a whole copy.
    #[test]
    fn a_copy_that_was_cut_off_is_no_data() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        let month = Path::new(WORK_DAYS).join("2025-01.json");
        let mut errors = Vec::new();
        let mut copied = create_writable(&new).unwrap();
        copied.create_dir(&new.join(WORK_DAYS)).unwrap();
        for name in [Path::new("settings.json"), &month] {
            write(&old.join(name), "cake");
            let waiting = copied.copy_aside(&old.join(name), &new.join(name), &mut errors);
            let copy = waiting.unwrap().copy;
            assert_eq!(std::fs::read_to_string(&copy).unwrap(), "cake");
            assert!(is_temp_name(&copy.file_name().unwrap().to_string_lossy()));
        }
        assert!(errors.is_empty() && !holds_data(&new).unwrap());

        let _again = copy_data_files(&old, &new).unwrap();
        assert!(new.join("settings.json").exists() && new.join(month).exists());
    }

    #[test]
    fn a_failed_copy_overwrites_nothing_and_leaves_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        write(&old.join("favorites.json"), "old");
        write(&old.join("templates.json"), "old");
        write(&new.join("templates.json"), "there");
        let errors = copy_data_files(&old, &new).unwrap_err();
        assert!(matches!(errors.as_slice(), [StoreError::Copy { .. }]));
        assert!(!new.join("favorites.json").exists());
        assert_eq!(
            std::fs::read_to_string(new.join("templates.json")).unwrap(),
            "there"
        );
    }

    /// FS-01: `exists` says no to a link whose target is missing, and a rename would replace it.
    #[cfg(unix)]
    #[test]
    fn a_link_that_points_nowhere_is_not_replaced() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        write(&old.join("favorites.json"), "old");
        std::fs::create_dir(&new).unwrap();
        let link = new.join("favorites.json");
        std::os::unix::fs::symlink(tmp.path().join("not mounted"), &link).unwrap();
        let errors = copy_data_files(&old, &new).unwrap_err();
        assert!(matches!(errors.as_slice(), [StoreError::Copy { .. }]));
        assert!(link.is_symlink());
    }

    #[test]
    fn undo_removes_the_copies_and_the_new_folders() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        write(&old.join(WORK_DAYS).join("2025-01.json"), "{}");
        copy_data_files(&old, &tmp.path().join("a").join("b"))
            .unwrap()
            .undo();
        assert!(!tmp.path().join("a").exists());
        assert!(old.join(WORK_DAYS).join("2025-01.json").exists());
    }

    #[test]
    fn a_month_or_a_store_is_data_and_other_files_are_not() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(!holds_data(&tmp.path().join("missing")).unwrap());
        write(&tmp.path().join("notes.txt"), "x");
        assert!(!holds_data(tmp.path()).unwrap());
        for name in [
            "settings.json",
            "team_settings.json",
            "work_days/2025-01.json",
        ] {
            let dir = tempfile::tempdir().unwrap();
            write(&dir.path().join(name), "{}");
            assert!(holds_data(dir.path()).unwrap(), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_the_same_folder() {
        let tmp = tempfile::tempdir().unwrap();
        let real = tmp.path().join("real");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, tmp.path().join("link")).unwrap();
        assert!(is_same_folder(&real, &tmp.path().join("link")));
        assert!(!is_same_folder(&real, tmp.path()));
    }
}
