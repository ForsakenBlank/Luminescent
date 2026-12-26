//! Windows: a picture is the normal wallpaper, a project opens through Wallpaper Engine's command line.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use regex::Regex;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
};
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use super::{Options, Wallpapers};
use crate::procs;

const NO_WINDOW: u32 = 0x0800_0000;

/// Windows' own wallpaper takes no GIF or WebP.
pub fn is_image(path: &Path) -> bool {
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["jpg", "jpeg", "png", "bmp"].contains(&ext.as_str())
}

fn steam_libraries() -> Vec<PathBuf> {
    let mut libs = Vec::new();
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Software\Valve\Steam")
        && let Ok(steam) = key.get_value::<String, _>("SteamPath")
    {
        let steam = PathBuf::from(steam.replace('/', "\\"));
        if let Ok(text) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
            let pattern = Regex::new(r#""path"\s+"([^"]+)""#).expect("a valid pattern");
            libs.push(steam);
            libs.extend(pattern.captures_iter(&text).map(|c| PathBuf::from(c[1].replace("\\\\", "\\"))));
        } else {
            libs.push(steam);
        }
    }
    libs.push(PathBuf::from(r"C:\Program Files (x86)\Steam"));
    libs.push(PathBuf::from(r"C:\Program Files\Steam"));
    libs
}

fn project_file(path: &Path) -> PathBuf {
    if path.is_dir() {
        return path.join("project.json");
    }
    let is_json = path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("project.json"));
    let sibling = path.parent().map(|p| p.join("project.json"));
    match sibling {
        Some(s) if !is_json && s.is_file() => s,
        _ => path.to_path_buf(),
    }
}

impl Wallpapers {
    pub fn can_pick_monitor(&self) -> bool {
        false
    }

    pub fn find_engine(&self, configured: &str) -> Option<PathBuf> {
        let configured = Path::new(configured.trim());
        if !configured.as_os_str().is_empty() && configured.is_file() {
            return Some(configured.to_path_buf());
        }
        steam_libraries().into_iter().find_map(|lib| {
            ["wallpaper64.exe", "wallpaper32.exe"]
                .iter()
                .map(|exe| lib.join("steamapps").join("common").join("wallpaper_engine").join(exe))
                .find(|p| p.is_file())
        })
    }

    pub(super) fn apply_built_in(
        &self,
        path: &str,
        on: Option<&str>,
        opts: &Options,
    ) -> Result<String, String> {
        if on.is_some() {
            return Err("Windows shows it on every monitor.".to_owned());
        }
        let path = Path::new(path);
        if !path.exists() {
            return Err(format!("{} does not exist", path.display()));
        }
        if is_image(path) {
            let wide: Vec<u16> = std::path::absolute(path)
                .unwrap_or_else(|_| path.to_path_buf())
                .as_os_str()
                .to_string_lossy()
                .encode_utf16()
                .chain([0])
                .collect();
            // SAFETY: `wide` is a null-terminated string that lives through the call, as this setting needs.
            let ok = unsafe {
                SystemParametersInfoW(
                    SPI_SETDESKWALLPAPER,
                    0,
                    wide.as_ptr() as *mut _,
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                )
            };
            if ok == 0 {
                return Err("Windows refused the wallpaper".to_owned());
            }
            self.stop_animated(true);
            tracing::info!("wallpaper set to {}", path.display());
            return Ok("Windows".to_owned());
        }
        let exe = self
            .find_engine(&opts.engine_exe)
            .ok_or("Wallpaper Engine was not found. Set its path in Settings → Overlay & Interface.")?;
        let args = ["-control", "openWallpaper", "-file"]
            .map(str::to_owned)
            .into_iter()
            .chain([project_file(path).to_string_lossy().into_owned()])
            .collect::<Vec<_>>();
        lum_platform::runner::reap(procs::spawn_quiet(&exe, &args).map_err(|e| e.to_string())?);
        tracing::info!("Wallpaper Engine: opened {}", path.display());
        Ok("Wallpaper Engine".to_owned())
    }

    /// Closes what Wallpaper Engine is showing, it draws over the normal wallpaper. Only when it is running:
    /// asking it anything starts it.
    pub fn stop_animated(&self, _leftovers: bool) {
        let running = ["wallpaper64.exe", "wallpaper32.exe"].iter().any(|name| {
            let mut cmd = Command::new("tasklist");
            cmd.args(["/FI", &format!("IMAGENAME eq {name}")]).stderr(Stdio::null());
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(NO_WINDOW);
            }
            cmd.output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).to_lowercase().contains(name))
        });
        if !running {
            return;
        }
        if let Some(exe) = self.find_engine("")
            && let Ok(child) = procs::spawn_quiet(&exe, &["-control".to_owned(), "closeWallpaper".to_owned()])
        {
            lum_platform::runner::reap(child);
        }
    }

    pub fn caelestia_draws(&self) -> bool {
        false
    }

    pub fn stop_swaybg(&self) {}
}
