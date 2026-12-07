//! The file manager's right-click "Strip metadata (Luminescent)" for pictures, videos and folders, which runs
//! `luminescent --strip-metadata <paths>`. Linux: a Dolphin service menu in
//! `~/.local/share/kio/servicemenus`. Windows: Explorer's per-user `shell` keys under
//! `HKCU\Software\Classes` (no administrator rights needed; on Windows 11 it is under Show more options).
//!
//! Like Run at login, the app writes it only when the setting is changed, never on its own at start, so a
//! Python app still in use keeps its own entry until the user flips the switch here (D30).

/// Adds the menu (or repoints it at this program). Gives back an error text.
pub fn install() -> Result<(), String> {
    imp::install()
}

/// Takes the menu away again; nothing happens when it is not there.
pub fn remove() {
    imp::remove();
}

#[cfg(not(windows))]
mod imp {
    use std::path::{Path, PathBuf};

    pub fn menu_file() -> PathBuf {
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join(".local").join("share"));
        data.join("kio").join("servicemenus").join("luminescent-strip-metadata.desktop")
    }

    pub fn text(exec: &str) -> String {
        [
            "[Desktop Entry]".to_owned(),
            "Type=Service".to_owned(),
            "MimeType=image/*;video/*;inode/directory;".to_owned(),
            "X-KDE-ServiceTypes=KonqPopupMenu/Plugin".to_owned(),
            "Actions=strip;".to_owned(),
            String::new(),
            "[Desktop Action strip]".to_owned(),
            "Name=Strip metadata (Luminescent)".to_owned(),
            "Icon=edit-clear-all".to_owned(),
            format!("Exec={exec} --strip-metadata %F"),
            String::new(),
        ]
        .join("\n")
    }

    /// Writes `text` unless the file already holds it, then makes it executable: Plasma 6 only runs service
    /// menus that are.
    pub fn write(path: &Path, text: &str) -> Result<(), String> {
        if std::fs::read_to_string(path).ok().as_deref() != Some(text) {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            let tmp = path.with_extension("desktop.tmp");
            std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
            std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
            tracing::info!("Dolphin menu written: {}", path.display());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn install() -> Result<(), String> {
        write(&menu_file(), &text(&crate::autostart::command()))
    }

    pub fn remove() {
        let _ = std::fs::remove_file(menu_file());
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_menu_runs_this_program_and_is_executable() {
            let dir = tempfile::tempdir().expect("a temp folder");
            let path = dir.path().join("kio/servicemenus/luminescent-strip-metadata.desktop");
            let menu = text("\"/opt/my apps/luminescent\"");
            assert!(menu.contains("\nExec=\"/opt/my apps/luminescent\" --strip-metadata %F\n"));
            assert!(menu.contains("MimeType=image/*;video/*;inode/directory;"));
            write(&path, &menu).expect("written");
            assert_eq!(std::fs::read_to_string(&path).expect("read"), menu);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&path).expect("there").permissions().mode();
                assert_eq!(mode & 0o777, 0o755);
            }
            write(&path, &menu).expect("written again without a change");
        }
    }
}

#[cfg(windows)]
mod imp {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    const MENU_KEY: &str = "LuminescentStripMetadata";
    const CLASSES: [&str; 3] = [
        r"Software\Classes\SystemFileAssociations\image",
        r"Software\Classes\SystemFileAssociations\video",
        r"Software\Classes\Directory",
    ];

    pub fn install() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.to_string_lossy();
        let command = format!("\"{exe}\" --strip-metadata \"%1\"");
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for class in CLASSES {
            let (key, _) =
                hkcu.create_subkey(format!(r"{class}\shell\{MENU_KEY}")).map_err(|e| e.to_string())?;
            key.set_value("", &"Strip metadata (Luminescent)").map_err(|e| e.to_string())?;
            key.set_value("Icon", &exe.as_ref()).map_err(|e| e.to_string())?;
            let (run, _) = key.create_subkey("command").map_err(|e| e.to_string())?;
            run.set_value("", &command).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    pub fn remove() {
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        for class in CLASSES {
            for sub in [format!(r"{class}\shell\{MENU_KEY}\command"), format!(r"{class}\shell\{MENU_KEY}")] {
                let _ = hkcu.delete_subkey(sub);
            }
        }
    }
}
