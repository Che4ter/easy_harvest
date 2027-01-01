//! Changing the data folder: whether a folder holds data already, and copying the data files
//! into one that does not. No existing file is ever overwritten.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::files::FILES;
use super::io;
use super::leftovers::is_temp_name;
use super::{StoreError, conflict_copies, schema, taken_back, token};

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
    new_dir: Option<PathBuf>,
    files: Vec<PathBuf>,
    /// The number of the folder and its text, once it has its name.
    number: Option<(PathBuf, String)>,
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
    ///
    /// Under another number than the copied one a newer version may be at work with them: then only
    /// what has no name yet is removed. Returns whether no copy is left.
    pub fn undo(mut self) -> bool {
        let is_ours = self.is_number_ours();
        let count = self.files.len();
        let is_unnamed = |name: &OsStr| is_temp_name(&name.to_string_lossy());
        self.files
            .retain(|file| is_ours || file.file_name().is_some_and(is_unnamed));
        let mut is_all_gone = self.files.len() == count;
        for file in self.files {
            if let Err(e) = std::fs::remove_file(&file)
                && e.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(path = %file.display(), error = %e, "could not remove a copied file");
                is_all_gone = false;
            }
        }
        for folder in self.folders.iter().rev() {
            if let Err(e) = std::fs::remove_dir(folder) {
                tracing::info!(path = %folder.display(), error = %e, "a new folder was kept");
            }
        }
        is_all_gone
    }

    /// Whether the new folder has no other number than the copied one, which is removed then.
    fn is_number_ours(&self) -> bool {
        let Some((path, ours)) = &self.number else {
            let new_dir = self.new_dir.as_deref();
            return new_dir.is_none_or(|dir| schema::check(dir).is_ok());
        };
        taken_back::remove(path, ours).unwrap_or_else(|e| {
            tracing::warn!(path = %path.display(), error = %e, "could not remove a copied file");
            // One that cannot be read can be another one.
            !matches!(e, StoreError::Read { .. })
        })
    }
}

/// Creates `dir` with its parents, if it does not exist, and checks that files can be created in
/// it. What it returns takes the copies then.
///
/// # Errors
///
/// - Returns [`StoreError::NewerFolder`] when `dir` has files of a newer version, and an error of
///   [`schema::read`] when its number cannot be told.
/// - Returns [`StoreError::Write`] when one of the two fails; new folders are removed again then.
pub fn create_writable(dir: &Path) -> Result<Copied, StoreError> {
    let mut created = Copied::default();
    let result = schema::check(dir)
        .and_then(|()| created.create_dir(dir))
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
    /// Copies the data files from `old_dir` to `new_dir`, with the copies a sync program has put
    /// beside them, and reads each copy back. Files that do not exist in the old location are
    /// skipped, and so is `cache/`, which is downloaded again.
    ///
    /// They get their names only when all of them are there, the settings last: a copy that is cut off
    /// before leaves temporary files, which are no data ([`holds_data`]), and one that is cut off
    /// between two names a folder without settings, which nobody uses.
    ///
    /// # Errors
    ///
    /// - Returns [`StoreError::NewerFolder`] when one of the folders has files of a newer version, and an error of [`schema::read`] when its number cannot be told.
    /// - Returns every [`StoreError`] when a file could not be read or copied; what was copied is removed again then. A file that exists in `new_dir` is such an error, it is never overwritten.
    pub fn add_data_files(
        mut self,
        old_dir: &Path,
        new_dir: &Path,
    ) -> Result<Self, Vec<StoreError>> {
        self.new_dir = Some(new_dir.to_path_buf());
        let mut errors = Vec::new();
        let waiting = self.copy_all_aside(old_dir, new_dir, &mut errors);
        if errors.is_empty() {
            for file in waiting {
                self.name(new_dir, file, &mut errors);
            }
        }
        if errors.is_empty() {
            Ok(self)
        } else {
            self.undo();
            Err(errors)
        }
    }

    /// Copies every data file for [`Self::name`], in the order in which they get their names.
    fn copy_all_aside(
        &mut self,
        old_dir: &Path,
        new_dir: &Path,
        errors: &mut Vec<StoreError>,
    ) -> Vec<Waiting> {
        let mut waiting = Vec::new();
        if let Err(e) = schema::check(new_dir).and_then(|()| schema::check(old_dir)) {
            errors.push(e);
            return waiting;
        }
        for name in FILES {
            waiting.extend(self.copy_aside(
                new_dir,
                &old_dir.join(name),
                &new_dir.join(name),
                errors,
            ));
        }
        let new_months = new_dir.join(WORK_DAYS);
        match month_files(&old_dir.join(WORK_DAYS)) {
            Ok(files) if files.is_empty() => {}
            Ok(files) => match schema::check(new_dir).and_then(|()| self.create_dir(&new_months)) {
                Ok(()) => {
                    for file in &files {
                        let name = file.file_name().unwrap_or_default();
                        waiting.extend(self.copy_aside(
                            new_dir,
                            file,
                            &new_months.join(name),
                            errors,
                        ));
                    }
                }
                Err(e) => errors.push(e),
            },
            Err(e) => errors.push(e),
        }
        // After the stores, so that a copy that is cut off leaves none of them without its store, but
        // for one of the settings, which come last.
        match conflict_copies::beside_stores(old_dir) {
            Ok(files) => {
                for file in &files {
                    let name = file.file_name().unwrap_or_default();
                    waiting.extend(self.copy_aside(new_dir, file, &new_dir.join(name), errors));
                }
            }
            Err(e) => errors.push(e),
        }
        // After all others: a folder without settings is not used, so a copy that is cut off between
        // two names is never taken for a whole one.
        let settings = new_dir.join(super::settings::FILE_NAME);
        waiting.sort_by_key(|file| file.to == settings);
        waiting
    }

    /// Copies one file to `new_dir` if it exists, for [`Self::name`]; a failure is added to `errors`.
    fn copy_aside(
        &mut self,
        new_dir: &Path,
        from: &Path,
        to: &Path,
        errors: &mut Vec<StoreError>,
    ) -> Option<Waiting> {
        schema::check(new_dir).map_err(|e| errors.push(e)).ok()?;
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
    fn name(&mut self, new_dir: &Path, file: Waiting, errors: &mut Vec<StoreError>) {
        if let Err(e) = schema::check(new_dir) {
            errors.push(e);
            return;
        }
        let number = (file.to == new_dir.join(schema::FILE_NAME))
            .then(|| io::read(&file.copy).ok().flatten())
            .flatten();
        match io::rename_new(&file.copy, &file.to) {
            Ok(()) => match number {
                Some(text) => self.number = Some((file.to, text)),
                None => self.files.push(file.to),
            },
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
        let facts = tmp.path().join("employment.json");
        write(&facts, "{}");
        let copy = crate::employment::back_up(tmp.path()).unwrap();
        assert!(copy.is_some());
        std::fs::remove_file(facts).unwrap();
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
        // Told by the spaces which file it was.
        let text = |at: usize| format!(r#"{{"version":1}}{:at$}"#, "");
        for (at, name) in names.iter().enumerate() {
            write(&old.join(name), &text(at));
        }
        let _copied = copy_data_files(&old, &new).unwrap();
        for (at, name) in names.iter().enumerate() {
            let copy = std::fs::read_to_string(new.join(name)).unwrap();
            assert_eq!(copy, text(at), "{}", name.display());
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
            let waiting = copied.copy_aside(&new, &old.join(name), &new.join(name), &mut errors);
            let copy = waiting.unwrap().copy;
            assert_eq!(std::fs::read_to_string(&copy).unwrap(), "cake");
            assert!(is_temp_name(&copy.file_name().unwrap().to_string_lossy()));
        }
        assert!(errors.is_empty() && !holds_data(&new).unwrap());

        let _again = copy_data_files(&old, &new).unwrap();
        assert!(new.join("settings.json").exists() && new.join(month).exists());
    }

    /// Alone the number would be data already, and the next try would use an empty folder.
    #[test]
    fn a_copy_that_was_cut_off_leaves_no_number() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        write(&old.join("favorites.json"), "{}");
        write(&old.join(schema::FILE_NAME), r#"{"version":1}"#);
        let mut errors = Vec::new();
        let mut copied = create_writable(&new).unwrap();
        let waiting = copied.copy_all_aside(&old, &new, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!holds_data(&new).unwrap());
        assert_eq!(waiting[0].to, new.join(schema::FILE_NAME));
    }

    /// Nobody uses a folder without settings. With them, one that lacks months would pass for whole.
    #[test]
    fn a_copy_that_was_cut_off_between_two_names_has_no_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join("old");
        let month = Path::new(WORK_DAYS).join("2025-01.json");
        for name in FILES {
            write(&old.join(name), r#"{"version":1}"#);
        }
        for name in [&month, Path::new("settings-PC2.json")] {
            write(&old.join(name), "{}");
        }
        let count = FILES.len() + 2;
        for named in 0..=count {
            let new = tmp.path().join(named.to_string());
            let mut errors = Vec::new();
            let mut copied = create_writable(&new).unwrap();
            let waiting = copied.copy_all_aside(&old, &new, &mut errors);
            assert_eq!(waiting.len(), count);
            for file in waiting.into_iter().take(named) {
                copied.name(&new, file, &mut errors);
            }
            assert!(errors.is_empty(), "{errors:?}");
            let has_settings = new.join("settings.json").exists();
            assert_eq!(has_settings, named == count, "{named} of {count}");
        }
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

    #[test]
    fn copies_of_a_sync_program_go_along_after_the_stores() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        let names = [
            Path::new("settings.json").to_path_buf(),
            Path::new(WORK_DAYS).join("2025-01.json"),
            Path::new(WORK_DAYS).join("2025-01-PC2.json"),
            Path::new("settings-PC2.json").to_path_buf(),
        ];
        for name in &names {
            write(&old.join(name), &name.display().to_string());
        }
        write(&old.join("cake.json"), "of somebody else");
        let mut errors = Vec::new();
        let mut copied = create_writable(&new).unwrap();
        let waiting = copied.copy_all_aside(&old, &new, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        let order: Vec<_> = waiting.iter().map(|file| file.to.clone()).collect();
        let [.., copy, settings] = &*order else {
            panic!("{order:?}");
        };
        assert_eq!(*copy, new.join("settings-PC2.json"));
        assert_eq!(*settings, new.join("settings.json"));
        assert!(copied.undo());

        let _copied = copy_data_files(&old, &new).unwrap();
        for name in &names {
            let copy = std::fs::read_to_string(new.join(name)).unwrap();
            assert_eq!(copy, name.display().to_string());
        }
        assert!(!new.join("cake.json").exists());
    }

    #[test]
    fn a_conflict_copy_that_is_there_already_stops_the_change() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        write(&old.join("settings.json"), "old");
        write(&old.join("settings-PC2.json"), "old");
        write(&new.join("settings-PC2.json"), "there");
        let errors = copy_data_files(&old, &new).unwrap_err();
        assert!(
            matches!(errors.as_slice(), [StoreError::Copy { to, source, .. }]
                if *to == new.join("settings-PC2.json")
                    && source.kind() == std::io::ErrorKind::AlreadyExists),
            "{errors:?}"
        );
        let left: Vec<_> = std::fs::read_dir(&new).unwrap().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        let there = std::fs::read_to_string(new.join("settings-PC2.json")).unwrap();
        assert_eq!(there, "there");
    }

    #[test]
    fn a_folder_that_cannot_be_listed_stops_the_change() {
        let tmp = tempfile::tempdir().unwrap();
        let (gone, new) = (tmp.path().join("gone"), tmp.path().join("new"));
        let errors = copy_data_files(&gone, &new).unwrap_err();
        assert!(
            matches!(errors.as_slice(), [StoreError::Read { path, .. }] if *path == gone),
            "{errors:?}"
        );
        assert!(!new.exists());
    }

    #[test]
    fn undo_beside_a_newer_version_removes_the_unnamed_conflict_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        write(&old.join("settings-PC2.json"), "old");
        let mut copied = create_writable(&new).unwrap();
        // As `add_data_files` does: `undo` looks there for the number of another version.
        copied.new_dir = Some(new.clone());
        let waiting = copied.copy_all_aside(&old, &new, &mut Vec::new());
        assert_eq!(waiting.len(), 1);
        write(&new.join(schema::FILE_NAME), r#"{"version":999}"#);
        assert!(copied.undo());
        assert!(!waiting[0].copy.exists());
        assert!(new.join(schema::FILE_NAME).exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_with_the_name_of_a_copy_stops_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let (old, new) = (tmp.path().join("old"), tmp.path().join("new"));
        write(&old.join("settings.json"), "old");
        std::os::unix::fs::symlink(tmp.path(), old.join("settings-old.json")).unwrap();
        let _copied = copy_data_files(&old, &new).unwrap();
        assert!(new.join("settings.json").exists());
        assert!(!new.join("settings-old.json").exists());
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
