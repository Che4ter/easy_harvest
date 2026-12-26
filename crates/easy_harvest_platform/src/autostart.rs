/// Why the autostart entry could not be created or removed.
///
/// Each variant's text is what the user is shown: the OS error text, except for a program that is
/// gone.
#[derive(Debug, thiserror::Error)]
pub enum AutostartError {
    /// The path of the running executable cannot be determined.
    #[error("{0}")]
    CurrentExe(#[source] std::io::Error),
    /// The program file is no longer where this copy was started from.
    #[error(
        "The program file was moved, replaced or deleted while the app was running. Restart the app and try again."
    )]
    ProgramGone,
    /// The directory for the autostart entry cannot be created.
    #[error("{0}")]
    CreateDir(#[source] std::io::Error),
    /// The autostart entry cannot be written.
    #[error("{0}")]
    Write(#[source] std::io::Error),
    /// The autostart entry cannot be deleted.
    #[error("{0}")]
    Remove(#[source] std::io::Error),
    /// The `Run` registry key cannot be opened, or its value cannot be set or deleted.
    #[cfg(target_os = "windows")]
    #[error("{0}")]
    Registry(#[source] std::io::Error),
}

/// Returns `true` if an autostart entry for this app exists on the current platform.
pub fn is_enabled() -> bool {
    platform::is_enabled()
}

/// Creates the platform-specific autostart entry pointing at the current executable.
///
/// # Errors
///
/// - [`AutostartError::CurrentExe`] if the current executable path cannot be determined.
/// - [`AutostartError::ProgramGone`] if there is no file at that path any more.
/// - [`AutostartError::CreateDir`] if (Linux and macOS) the entry's directory cannot be created.
/// - [`AutostartError::Write`] if (Linux and macOS) the `.desktop` or plist file cannot be written.
/// - `AutostartError::Registry` if (Windows) the `Run` registry key cannot be opened or set.
///
/// Other platforms never fail.
pub fn enable() -> Result<(), AutostartError> {
    platform::enable()
}

/// Installs the app icon to the freedesktop hicolor icon theme on Linux so that
/// `.desktop` files with `Icon=easy_harvest` resolve correctly.  No-op on
/// non-Linux platforms.
pub fn install_icon() {
    #[cfg(target_os = "linux")]
    platform::install_icon();
}

/// Removes the platform-specific autostart entry.
///
/// # Errors
///
/// - [`AutostartError::Remove`] if (Linux and macOS) the entry exists but the file cannot be deleted.
/// - `AutostartError::Registry` if (Windows) the `Run` key cannot be opened (other than missing) or the value cannot be deleted.
///
/// A missing entry is not an error.
pub fn disable() -> Result<(), AutostartError> {
    platform::disable()
}

/// The `Exec=` value that starts `exe`, quoted per the desktop entry specification: inside the
/// quotes `"`, `` ` ``, `$` and `\\` are escaped, every backslash is doubled again because the value
/// is itself an escaped string, and `%` starts a field code. A control character could end the
/// line and add keys, so such a path is refused.
#[cfg(any(target_os = "linux", test))]
fn desktop_exec(exe: &str) -> std::io::Result<String> {
    if exe.chars().any(char::is_control) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "the program path holds a control character",
        ));
    }
    let mut value = String::from("\"");
    for c in exe.chars() {
        match c {
            '"' | '`' | '$' => value.extend(['\\', '\\', c]),
            '\\' => value.push_str(r"\\\\"),
            '%' => value.push_str("%%"),
            _ => value.push(c),
        }
    }
    value.push('"');
    Ok(value)
}

/// The path of the running program for the autostart entry.
fn program_path(
    exe: std::io::Result<std::path::PathBuf>,
) -> Result<std::path::PathBuf, AutostartError> {
    let exe = exe.map_err(AutostartError::CurrentExe)?;
    // An entry with another path would do nothing, and the switch would say that it is on.
    if exe.exists() {
        Ok(exe)
    } else {
        Err(AutostartError::ProgramGone)
    }
}

/// Writes the entry `path` beside it first: a failed write or a power cut leaves no cut entry,
/// which the switch would show as on.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn write_entry(path: &std::path::Path, content: &str) -> Result<(), AutostartError> {
    let new = path.with_extension("new");
    write_synced(&new, content)
        .and_then(|()| std::fs::rename(&new, path))
        .map_err(|e| {
            #[expect(
                clippy::let_underscore_must_use,
                reason = "nobody would remove it later; when this fails too, the first error says more"
            )]
            let _ = std::fs::remove_file(&new);
            AutostartError::Write(e)
        })
}

#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn write_synced(path: &std::path::Path, content: &str) -> std::io::Result<()> {
    let mut file = std::fs::File::create(path)?;
    std::io::Write::write_all(&mut file, content.as_bytes())?;
    file.sync_all()
}

/// `text` as XML character data.
#[cfg(any(target_os = "macos", test))]
fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The `Run` value that starts `exe`: quoted, so a space does not end the program path.
#[cfg(any(target_os = "windows", test))]
fn run_command(exe: &str) -> String {
    format!("\"{exe}\"")
}

// ── Linux ─────────────────────────────────────────────────────────────────────

#[cfg(target_os = "linux")]
mod platform {
    use super::AutostartError;
    use std::path::PathBuf;

    fn desktop_path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| {
                dirs::home_dir()
                    .unwrap_or_else(|| PathBuf::from("/tmp"))
                    .join(".config")
            })
            .join("autostart/easy_harvest.desktop")
    }

    pub(super) fn is_enabled() -> bool {
        desktop_path().exists()
    }

    pub(super) fn enable() -> Result<(), AutostartError> {
        let exe = super::program_path(std::env::current_exe())?;
        let path = desktop_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(AutostartError::CreateDir)?;
        }
        let exec = super::desktop_exec(&exe.to_string_lossy()).map_err(AutostartError::Write)?;
        let content = format!(
            "[Desktop Entry]\n\
             Type=Application\n\
             Name=Easy Harvest\n\
             Comment=Book and review Harvest time entries without opening the web UI\n\
             Exec={exec}\n\
             Icon=easy_harvest\n\
             Categories=Office;ProjectManagement;\n\
             Keywords=harvest;time;tracking;\n\
             Hidden=false\n\
             X-GNOME-Autostart-enabled=true\n"
        );
        super::write_entry(&path, &content)
    }

    /// Write the embedded 128×128 PNG to the freedesktop hicolor icon theme so
    /// `Icon=easy_harvest` resolves in both the autostart `.desktop` and any
    /// manually-installed launcher entry.
    pub(super) fn install_icon() {
        const ICON_PNG: &[u8] = include_bytes!("../../../assets/easy_harvest_128.png");

        let Some(data_home) = dirs::data_dir() else {
            return;
        };
        let icon_dir = data_home.join("icons/hicolor/128x128/apps");
        if let Err(e) = std::fs::create_dir_all(&icon_dir) {
            tracing::warn!(error = %e, "could not create the folder of the application icon");
            return;
        }
        let icon_path = icon_dir.join("easy_harvest.png");
        if let Err(e) = std::fs::write(&icon_path, ICON_PNG) {
            tracing::warn!(error = %e, "could not write the application icon");
        }

        // Best-effort: update the icon cache so the icon is visible immediately.
        match std::process::Command::new("gtk-update-icon-cache")
            .arg("-f")
            .arg("-t")
            .arg(data_home.join("icons/hicolor"))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
        {
            Ok(status) if status.success() => {}
            Ok(status) => tracing::warn!(%status, "gtk-update-icon-cache failed"),
            Err(e) => tracing::warn!(error = %e, "could not run gtk-update-icon-cache"),
        }
    }

    pub(super) fn disable() -> Result<(), AutostartError> {
        let path = desktop_path();
        if path.exists() {
            std::fs::remove_file(path).map_err(AutostartError::Remove)
        } else {
            Ok(())
        }
    }
}

// ── Windows ───────────────────────────────────────────────────────────────────

#[cfg(target_os = "windows")]
mod platform {
    use super::AutostartError;
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE};

    const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE_NAME: &str = "EasyHarvest";

    pub(super) fn is_enabled() -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_KEY, KEY_READ)
            .and_then(|key| key.get_value::<String, _>(VALUE_NAME))
            .is_ok()
    }

    pub(super) fn enable() -> Result<(), AutostartError> {
        let exe = super::program_path(std::env::current_exe())?;
        let exe_str = super::run_command(&exe.to_string_lossy());
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
            .and_then(|key| key.set_value(VALUE_NAME, &exe_str))
            .map_err(AutostartError::Registry)
    }

    pub(super) fn disable() -> Result<(), AutostartError> {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)
            .and_then(|key| key.delete_value(VALUE_NAME))
            .or_else(|e| {
                // Treat "value not found" as success
                if e.kind() == std::io::ErrorKind::NotFound {
                    Ok(())
                } else {
                    Err(e)
                }
            })
            .map_err(AutostartError::Registry)
    }
}

// ── macOS ─────────────────────────────────────────────────────────────────────

#[cfg(target_os = "macos")]
mod platform {
    use super::AutostartError;
    use std::path::PathBuf;

    const LABEL: &str = "com.easyharvest";

    fn plist_path() -> PathBuf {
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("Library/LaunchAgents")
            .join(format!("{LABEL}.plist"))
    }

    pub(super) fn is_enabled() -> bool {
        plist_path().exists()
    }

    pub(super) fn enable() -> Result<(), AutostartError> {
        let exe = super::program_path(std::env::current_exe())?;
        let exe_str = super::xml_text(&exe.to_string_lossy());
        let path = plist_path();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(AutostartError::CreateDir)?;
        }
        let content = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n\
             <dict>\n\
             \t<key>Label</key>\n\
             \t<string>{LABEL}</string>\n\
             \t<key>ProgramArguments</key>\n\
             \t<array>\n\
             \t\t<string>{exe_str}</string>\n\
             \t</array>\n\
             \t<key>RunAtLoad</key>\n\
             \t<true/>\n\
             </dict>\n\
             </plist>\n"
        );
        super::write_entry(&path, &content)
    }

    pub(super) fn disable() -> Result<(), AutostartError> {
        let path = plist_path();
        if path.exists() {
            std::fs::remove_file(path).map_err(AutostartError::Remove)
        } else {
            Ok(())
        }
    }
}

// ── Unsupported platforms ─────────────────────────────────────────────────────

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod platform {
    use super::AutostartError;

    pub(super) fn is_enabled() -> bool {
        false
    }
    pub(super) fn enable() -> Result<(), AutostartError> {
        Ok(())
    }
    pub(super) fn disable() -> Result<(), AutostartError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn io_error() -> std::io::Error {
        std::io::Error::other("disk on fire")
    }

    #[test]
    fn an_entry_is_replaced_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("easy_harvest.desktop");
        write_entry(&entry, "Exec=glados").unwrap();
        write_entry(&entry, "Exec=wheatley").unwrap();
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), "Exec=wheatley");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);

        std::fs::create_dir(dir.path().join("easy_harvest.new")).unwrap();
        let err = write_entry(&entry, "Exec=chell").unwrap_err();
        assert!(matches!(err, AutostartError::Write(_)), "{err:?}");
        assert_eq!(std::fs::read_to_string(&entry).unwrap(), "Exec=wheatley");
    }

    #[test]
    fn an_entry_that_cannot_be_replaced_leaves_no_file_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let entry = dir.path().join("easy_harvest.desktop");
        // No file can take the place of a folder that holds something.
        std::fs::create_dir_all(entry.join("cake")).unwrap();
        write_entry(&entry, "Exec=glados").unwrap_err();
        assert!(!dir.path().join("easy_harvest.new").exists());
    }

    /// Linux adds " (deleted)" to the path of a program file that was replaced.
    #[test]
    fn a_program_that_is_gone_gets_no_entry() {
        let here = std::env::current_exe().unwrap();
        assert_eq!(program_path(Ok(here.clone())).unwrap(), here);
        let gone = format!("{} (deleted)", here.display());
        let err = program_path(Ok(gone.into())).unwrap_err();
        assert!(matches!(err, AutostartError::ProgramGone), "{err:?}");
    }

    #[test]
    fn desktop_exec_escapes_what_the_specification_names() {
        assert_eq!(
            desktop_exec("/opt/My Tools/app").unwrap(),
            "\"/opt/My Tools/app\""
        );
        assert_eq!(
            desktop_exec(r#"/a"b$c`d\e%f"#).unwrap(),
            r#""/a\\"b\\$c\\`d\\\\e%%f""#
        );
    }

    #[test]
    fn desktop_exec_refuses_a_line_break() {
        let err = desktop_exec("/opt/a\nHidden=true/app").unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
    }

    #[test]
    fn run_command_keeps_a_path_with_spaces_together() {
        assert_eq!(
            run_command(r"D:\My Tools\easy_harvest.exe"),
            r#""D:\My Tools\easy_harvest.exe""#
        );
    }

    #[test]
    fn xml_text_escapes_markup() {
        assert_eq!(xml_text("/A & B/<x>"), "/A &amp; B/&lt;x&gt;");
    }

    #[test]
    fn display_is_the_os_error_text() {
        let text = io_error().to_string();
        assert_eq!(AutostartError::CurrentExe(io_error()).to_string(), text);
        assert_eq!(AutostartError::CreateDir(io_error()).to_string(), text);
        assert_eq!(AutostartError::Write(io_error()).to_string(), text);
        assert_eq!(AutostartError::Remove(io_error()).to_string(), text);
    }

    #[test]
    fn the_os_error_is_the_source() {
        use std::error::Error as _;
        let err = AutostartError::Write(io_error());
        assert_eq!(
            err.source().map(ToString::to_string).as_deref(),
            Some("disk on fire")
        );
    }
}
