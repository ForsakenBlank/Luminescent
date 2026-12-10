//! Luminescent's own entry in the app launchers (`core/desktop.py`, `core/desktop_win.py`).
//!
//! Linux: `luminescent.desktop` in `<share>/applications`, so launchers and docks list it and match the running
//! window to it (`StartupWMClass` is there for XWayland docks), and the mark as `luminescent.png` in the hicolor
//! theme at the usual sizes, which the autostart entry and the tray use too. Windows: `Luminescent.lnk` in the
//! Start menu, made through the WScript.Shell COM object by PowerShell, rewritten only when the program moved
//! (`data/desktop_win.json` says where it pointed last).
//!
//! The folders are given, so tests and `--smoke` write into a temp folder and start nothing.

use std::path::{Path, PathBuf};

/// The mark the icons are made from, 1024 px square.
pub const MARK: &[u8] = include_bytes!("../../../assets/luminescent-mark.png");

#[cfg(not(windows))]
pub const ICON_SIZES: [u32; 9] = [16, 22, 24, 32, 48, 64, 128, 256, 512];

/// Where the entry goes and what it starts.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Linux: the XDG data folder (`~/.local/share`). Windows: the Start menu's Programs folder.
    pub dir: PathBuf,
    /// The program the entry starts.
    pub exe: PathBuf,
    /// Windows: the file that remembers where the shortcut points (`data/desktop_win.json`).
    pub state: PathBuf,
    /// Whether the launcher and icon caches may be refreshed by their own programs afterwards.
    pub run_tools: bool,
}

impl Entry {
    /// The real places for this user and this program. `data` is the app's data folder.
    pub fn for_user(data: &Path) -> Option<Entry> {
        let exe = std::env::current_exe().ok()?;
        Some(Entry { dir: imp::user_dir()?, exe, state: data.join("desktop_win.json"), run_tools: true })
    }

    /// Writes the entry and the icons, only what changed. Gives back whether anything was written.
    pub fn install(&self) -> Result<bool, String> {
        imp::install(self)
    }

    /// Takes Luminescent out of the launchers again. On Linux the icons stay: the autostart entry uses them.
    pub fn remove(&self) {
        imp::remove(self);
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Entry, ICON_SIZES, MARK};
    use std::path::{Path, PathBuf};
    use std::time::SystemTime;

    pub fn user_dir() -> Option<PathBuf> {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::home_dir().map(|h| h.join(".local").join("share")))
    }

    pub fn entry_file(entry: &Entry) -> PathBuf {
        entry.dir.join("applications").join("luminescent.desktop")
    }

    fn icon_dir(entry: &Entry) -> PathBuf {
        entry.dir.join("icons").join("hicolor")
    }

    pub fn text(exe: &Path) -> String {
        let folder = exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        [
            "[Desktop Entry]".to_owned(),
            "Type=Application".to_owned(),
            format!("Name={}", lum_core::APP_NAME),
            "GenericName=Hotkey tools hub".to_owned(),
            "Comment=Overlay, notes, doodle, timers, calculator, clipboard and more, a hotkey away"
                .to_owned(),
            format!("Exec={}", crate::autostart::quote(&exe.to_string_lossy())),
            format!("Path={folder}"),
            "Icon=luminescent".to_owned(),
            "Terminal=false".to_owned(),
            "Categories=Utility;".to_owned(),
            "Keywords=overlay;hotkeys;notes;timer;calculator;clipboard;doodle;".to_owned(),
            "StartupWMClass=luminescent".to_owned(),
            "StartupNotify=false".to_owned(),
            String::new(),
        ]
        .join("\n")
    }

    fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool, String> {
        if std::fs::read(path).ok().as_deref() == Some(bytes) {
            return Ok(false);
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(".tmp");
        std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
        Ok(true)
    }

    /// The icons are made again when they are older than the program, as Python compares them with the mark's
    /// own date: an update brings a new program, so a new mark reaches the theme once and no start after that
    /// pays for scaling nine pictures.
    fn install_icons(entry: &Entry) -> Result<bool, String> {
        let program =
            std::fs::metadata(&entry.exe).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let mut mark = None;
        let mut changed = false;
        for size in ICON_SIZES {
            let dst = icon_dir(entry).join(format!("{size}x{size}")).join("apps").join("luminescent.png");
            let fresh = std::fs::metadata(&dst).and_then(|m| m.modified()).is_ok_and(|t| t >= program);
            if fresh {
                continue;
            }
            if mark.is_none() {
                let img = image::load_from_memory_with_format(MARK, image::ImageFormat::Png)
                    .map_err(|e| e.to_string())?;
                mark = Some(img);
            }
            let Some(img) = &mark else { continue };
            let scaled = img.resize(size, size, image::imageops::FilterType::Lanczos3);
            let mut png = Vec::new();
            scaled
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .map_err(|e| e.to_string())?;
            if let Some(dir) = dst.parent() {
                std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            }
            std::fs::write(&dst, png).map_err(|e| e.to_string())?;
            changed = true;
        }
        Ok(changed)
    }

    pub fn install(entry: &Entry) -> Result<bool, String> {
        let mut changed = install_icons(entry)?;
        let file = entry_file(entry);
        if write_if_changed(&file, text(&entry.exe).as_bytes())? {
            tracing::info!("launcher entry written: {}", file.display());
            changed = true;
        }
        if changed && entry.run_tools {
            let apps = entry.dir.join("applications");
            let icons = icon_dir(entry);
            for (program, args) in [
                ("update-desktop-database", vec![apps.as_os_str()]),
                ("gtk-update-icon-cache", vec!["-q".as_ref(), "-t".as_ref(), icons.as_os_str()]),
            ] {
                // both are optional: a desktop without them reads the folders again by itself
                let _ = std::process::Command::new(program)
                    .args(args)
                    .stdin(std::process::Stdio::null())
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status();
            }
        }
        Ok(changed)
    }

    pub fn remove(entry: &Entry) {
        let file = entry_file(entry);
        match std::fs::remove_file(&file) {
            Ok(()) => tracing::info!("launcher entry removed"),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => tracing::warn!("could not remove {}: {e}", file.display()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn entry(dir: &Path) -> Entry {
            let exe = dir.join("my apps").join("Luminescent");
            std::fs::create_dir_all(exe.parent().expect("a folder")).expect("folder");
            std::fs::write(&exe, b"program").expect("program");
            Entry { dir: dir.join("share"), exe, state: dir.join("state.json"), run_tools: false }
        }

        #[test]
        fn the_entry_and_every_icon_size_are_written_once() {
            let dir = tempfile::tempdir().expect("a temp folder");
            let entry = entry(dir.path());
            assert_eq!(entry.install(), Ok(true));
            let text = std::fs::read_to_string(entry_file(&entry)).expect("the entry");
            assert!(text.contains(&format!("\nExec=\"{}\"\n", entry.exe.display())));
            assert!(text.contains("\nStartupWMClass=luminescent\n"));
            assert!(text.contains("\nIcon=luminescent\n"));
            for size in ICON_SIZES {
                let icon = entry.dir.join(format!("icons/hicolor/{size}x{size}/apps/luminescent.png"));
                let img = image::open(&icon).expect("a picture");
                assert_eq!((img.width(), img.height()), (size, size));
            }
            assert_eq!(entry.install(), Ok(false), "nothing changed, nothing is written");
            entry.remove();
            assert!(!entry_file(&entry).exists());
            assert!(entry.dir.join("icons/hicolor/48x48/apps/luminescent.png").exists(), "the icons stay");
            entry.remove();
        }
    }
}

#[cfg(windows)]
mod imp {
    use super::Entry;
    use std::path::PathBuf;

    pub fn user_dir() -> Option<PathBuf> {
        let appdata = std::env::var_os("APPDATA").filter(|v| !v.is_empty())?;
        Some(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"))
    }

    fn shortcut(entry: &Entry) -> PathBuf {
        entry.dir.join(format!("{}.lnk", lum_core::APP_NAME))
    }

    fn q(s: &str) -> String {
        format!("'{}'", s.replace('\'', "''"))
    }

    pub fn install(entry: &Entry) -> Result<bool, String> {
        let exe = entry.exe.to_string_lossy().into_owned();
        let want = serde_json::json!({ "exe": exe, "args": "" });
        let link = shortcut(entry);
        let known = std::fs::read(&entry.state)
            .ok()
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        if known.as_ref() == Some(&want) && link.is_file() {
            return Ok(false);
        }
        if !entry.run_tools {
            return Ok(false);
        }
        let folder = entry.exe.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        let script = format!(
            "$s = (New-Object -ComObject WScript.Shell).CreateShortcut({}); $s.TargetPath = {}; $s.Arguments = ''; \
             $s.WorkingDirectory = {}; $s.Description = {}; $s.IconLocation = {}; $s.Save()",
            q(&link.to_string_lossy()),
            q(&exe),
            q(&folder),
            q("Hotkey tools hub"),
            q(&exe),
        );
        let Some(mut command) = crate::frame::tool_command("powershell.exe") else {
            return Err("PowerShell is not there to make the Start menu shortcut".to_owned());
        };
        let ok = command
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err("could not make the Start menu shortcut".to_owned());
        }
        if let Err(e) = std::fs::write(&entry.state, want.to_string()) {
            tracing::warn!("could not remember the shortcut in {}: {e}", entry.state.display());
        }
        tracing::info!("Start menu shortcut written: {}", link.display());
        Ok(true)
    }

    pub fn remove(entry: &Entry) {
        for path in [shortcut(entry), entry.state.clone()] {
            let _ = std::fs::remove_file(path);
        }
    }
}
