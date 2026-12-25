//! The Linux backends.

use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::Duration;

use regex::Regex;

use super::{Options, Wallpapers};
use crate::procs::{self, Proc};

/// What mpvpaper is started with; a speed goes after it, and only programs started with it are ours to stop.
const MPV_OPTIONS: &str = "no-audio --loop";

/// The programs this run started.
#[derive(Debug, Default)]
pub struct Running {
    engine: Vec<Child>,
    video: Vec<Child>,
    swaybg: Option<Child>,
}

impl Wallpapers {
    pub(super) fn apply_built_in(
        &self,
        path: &str,
        on: Option<&str>,
        opts: &Options,
    ) -> Result<String, String> {
        let path = Path::new(path);
        if !path.exists() {
            return Err(format!("{} does not exist", path.display()));
        }
        // a picture replaces a running video or Wallpaper Engine project, and so does anything else
        self.stop_animated(true);
        if super::is_image(path) {
            let retimed = match opts.gif_speed {
                Some(speed) if crate::gif_speed::is_gif(path) => {
                    crate::gif_speed::file_for(&self.places(), path, speed).unwrap_or_else(|e| {
                        tracing::warn!("GIF speed: {e}");
                        path.to_path_buf()
                    })
                }
                _ => path.to_path_buf(),
            };
            let name = self.set_picture(&retimed, on)?;
            tracing::info!("wallpaper set to {} ({name})", path.display());
            Ok(name.to_owned())
        } else if lum_core::wallpaper::is_video(path) {
            self.set_video(path, on, opts.gif_speed)?;
            Ok("mpvpaper".to_owned())
        } else {
            let exe = self
                .find_engine(&opts.engine_exe)
                .ok_or("linux-wallpaperengine was not found. Install it (AUR) or set its path in Settings → Overlay & Interface.")?;
            self.open_engine(&exe, path)?;
            Ok("linux-wallpaperengine".to_owned())
        }
    }

    pub fn find_engine(&self, configured: &str) -> Option<PathBuf> {
        let configured = Path::new(configured.trim());
        if !configured.as_os_str().is_empty() && configured.is_file() {
            return Some(configured.to_path_buf());
        }
        self.tools.which("linux-wallpaperengine")
    }

    /// The monitors' names, `None` when Hyprland does not answer.
    fn monitors(&self) -> Vec<String> {
        let hypr = self.hypr.as_ref();
        hypr.map(|h| h.monitors().into_iter().map(|m| m.name).filter(|n| !n.is_empty()).collect())
            .unwrap_or_default()
    }

    /// Caelestia's shell draws the wallpaper itself (its background is on screen).
    pub fn caelestia_draws(&self) -> bool {
        let Some(layers) = self.hypr.as_ref().and_then(|h| h.query("layers")) else { return false };
        let Some(monitors) = layers.as_object() else { return false };
        monitors.values().any(|mon| {
            mon["levels"].as_object().is_some_and(|levels| {
                levels
                    .values()
                    .filter_map(|l| l.as_array())
                    .flatten()
                    .any(|item| item["namespace"] == "caelestia-background")
            })
        })
    }

    /// Whether a picture can go on one monitor only: Caelestia and Noctalia have one for all of them.
    pub fn can_pick_monitor(&self) -> bool {
        let has = |name: &str| self.tools.which(name).is_some();
        !(has("caelestia") && self.caelestia_draws() || has("noctalia")) && (has("swww") || has("hyprctl"))
    }

    fn set_picture(&self, path: &Path, on: Option<&str>) -> Result<&'static str, String> {
        let file =
            std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).to_string_lossy().into_owned();
        let run = |exe: &Path, args: &[&str], secs: u64| {
            let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
            procs::run(exe, &args, Duration::from_secs(secs))
                .inspect_err(|e| tracing::info!("{}: {e}", exe.display()))
                .is_ok()
        };
        if on.is_some() && !self.can_pick_monitor() {
            return Err("What draws your wallpaper has one for all monitors.".to_owned());
        }
        if on.is_none()
            && let Some(exe) = self.tools.which("caelestia")
            && self.caelestia_draws()
            && run(&exe, &["wallpaper", "-f", &file], 30)
        {
            self.stop_swaybg();
            return Ok("Caelestia");
        }
        if on.is_none()
            && let Some(exe) = self.tools.which("noctalia")
            && run(&exe, &["msg", "wallpaper-set", &file], 10)
        {
            return Ok("Noctalia");
        }
        if let Some(exe) = self.tools.which("swww")
            && match on {
                Some(name) => run(&exe, &["img", "-o", name, &file], 10),
                None => run(&exe, &["img", &file], 10),
            }
        {
            return Ok("swww");
        }
        if let Some(exe) = self.tools.which("hyprctl")
            && run(&exe, &["hyprpaper", "preload", &file], 10)
            && run(&exe, &["hyprpaper", "wallpaper", &format!("{},{file}", on.unwrap_or_default())], 10)
        {
            return Ok("hyprpaper");
        }
        if on.is_none()
            && let Some(exe) = self.tools.which("swaybg")
        {
            let mut running = self.running.lock().map_err(|e| e.to_string())?;
            if let Some(old) = running.swaybg.take() {
                procs::stop_child(old);
            }
            let args = ["-m", "fill", "-i", &file].map(str::to_owned);
            running.swaybg = Some(procs::spawn_quiet(&exe, &args).map_err(|e| e.to_string())?);
            return Ok("swaybg");
        }
        Err("No wallpaper program answered (Noctalia, swww, hyprpaper or swaybg).".to_owned())
    }

    fn set_video(&self, path: &Path, on: Option<&str>, speed: Option<f64>) -> Result<(), String> {
        let exe = self
            .tools
            .which("mpvpaper")
            .ok_or("Video wallpapers need mpvpaper (sudo pacman -S mpvpaper).")?;
        let names = self.monitors();
        let names = match on {
            Some(name) => vec![name.to_owned()],
            None if names.is_empty() => vec!["ALL".to_owned()],
            None => names,
        };
        let mut running = self.running.lock().map_err(|e| e.to_string())?;
        for child in running.video.drain(..) {
            procs::stop_child(child);
        }
        for name in names {
            let mut mpv = MPV_OPTIONS.to_owned();
            if let Some(speed) =
                speed.map(crate::gif_speed::clean).filter(|s| *s > 0.0 && (s - 1.0).abs() > 1e-6)
            {
                mpv.push_str(&format!(" --speed={speed}"));
            }
            let args = ["-o".to_owned(), mpv, name, path.to_string_lossy().into_owned()];
            running.video.push(procs::spawn_quiet(&exe, &args).map_err(|e| e.to_string())?);
        }
        tracing::info!("video wallpaper set to {}", path.display());
        Ok(())
    }

    fn open_engine(&self, exe: &Path, path: &Path) -> Result<(), String> {
        let project = project_dir(path);
        let json = project.join("project.json");
        if !json.is_file() {
            return Err(format!("{} has no project.json", project.display()));
        }
        let mut args: Vec<String> = Vec::new();
        if let Some(assets) = self.assets_dir() {
            args.extend(["--assets-dir".to_owned(), assets.to_string_lossy().into_owned()]);
        }
        let names = self.monitors();
        let names = if names.is_empty() { vec![String::new()] } else { names };
        let mut running = self.running.lock().map_err(|e| e.to_string())?;
        for child in running.engine.drain(..) {
            procs::stop_child(child);
        }
        for name in names {
            let mut cmd = args.clone();
            if !name.is_empty() {
                cmd.extend(["--screen-root".to_owned(), name]);
            }
            cmd.extend(["--bg".to_owned(), project.to_string_lossy().into_owned()]);
            running.engine.push(procs::spawn_quiet(exe, &cmd).map_err(|e| e.to_string())?);
        }
        let title = std::fs::read_to_string(&json)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v["title"].as_str().map(str::to_owned))
            .unwrap_or_else(|| project.display().to_string());
        tracing::info!("Wallpaper Engine: {title}");
        Ok(())
    }

    fn assets_dir(&self) -> Option<PathBuf> {
        steam_libraries(&self.places().home)
            .into_iter()
            .map(|lib| lib.join("steamapps").join("common").join("wallpaper_engine").join("assets"))
            .find(|p| p.is_dir())
    }

    /// Stops every swaybg Luminescent started, also ones left by an earlier run. With Caelestia drawing the
    /// wallpaper they only stack under or over it, so which picture shows would be down to luck.
    pub fn stop_swaybg(&self) {
        if let Ok(mut running) = self.running.lock()
            && let Some(child) = running.swaybg.take()
        {
            procs::stop_child(child);
        }
        for p in procs::my_processes().iter().filter(|p| is_own_swaybg(p)) {
            if procs::terminate(p.pid) {
                tracing::info!("stopped a swaybg left drawing under Caelestia ({})", p.pid);
            }
        }
    }

    /// Stops the moving wallpaper, which would otherwise stay on top of whatever picture goes on next. Copies
    /// from an earlier run keep running when Luminescent restarts, so `leftovers` also finds those. A theme with
    /// no wallpaper of its own passes false: nothing replaces the wallpaper there, so only what this run started
    /// goes.
    pub fn stop_animated(&self, leftovers: bool) {
        if let Ok(mut running) = self.running.lock() {
            let Running { video, engine, .. } = &mut *running;
            for child in video.drain(..).chain(engine.drain(..)) {
                procs::stop_child(child);
            }
        }
        if !leftovers {
            return;
        }
        for p in procs::my_processes().iter().filter(|p| is_animated(p)) {
            if procs::terminate(p.pid) {
                tracing::info!("stopped a moving wallpaper left over from an earlier run ({})", p.pid);
            }
        }
    }
}

fn project_dir(path: &Path) -> PathBuf {
    if path.is_dir() { path.to_path_buf() } else { path.parent().map(Path::to_path_buf).unwrap_or_default() }
}

fn base_name(arg: &str) -> &str {
    arg.rsplit('/').next().unwrap_or(arg)
}

/// A swaybg started exactly the way `set_picture` starts it, so one of your own is left alone.
pub(crate) fn is_own_swaybg(p: &Proc) -> bool {
    p.args.first().is_some_and(|a| base_name(a) == "swaybg")
        && p.args.get(1..4).is_some_and(|a| a == ["-m", "fill", "-i"])
}

/// A video or Wallpaper Engine wallpaper started the way `set_video` and `open_engine` start them.
pub(crate) fn is_animated(p: &Proc) -> bool {
    let Some(first) = p.args.first() else { return false };
    match base_name(first) {
        "mpvpaper" => p.args.get(1..3).is_some_and(|a| a[0] == "-o" && a[1].starts_with(MPV_OPTIONS)),
        "linux-wallpaperengine" => {
            p.args.iter().any(|a| a == "--bg") && p.args.iter().any(|a| a == "--screen-root")
        }
        _ => false,
    }
}

/// Steam's own folder and every library it lists.
pub(crate) fn steam_libraries(home: &Path) -> Vec<PathBuf> {
    let roots = [
        home.join(".local").join("share").join("Steam"),
        home.join(".steam").join("steam"),
        home.join(".var")
            .join("app")
            .join("com.valvesoftware.Steam")
            .join(".local")
            .join("share")
            .join("Steam"),
    ];
    let pattern = Regex::new(r#""path"\s+"([^"]+)""#).expect("a valid pattern");
    let mut libs: Vec<PathBuf> = Vec::new();
    for root in roots.iter().filter(|r| r.is_dir()) {
        libs.push(root.clone());
        if let Ok(text) = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf")) {
            libs.extend(pattern.captures_iter(&text).map(|c| PathBuf::from(&c[1])));
        }
    }
    let mut seen = Vec::new();
    for lib in libs {
        let real = std::fs::canonicalize(&lib).unwrap_or(lib);
        if !seen.contains(&real) {
            seen.push(real);
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(args: &[&str]) -> Proc {
        Proc { pid: 1, args: args.iter().map(|a| (*a).to_owned()).collect() }
    }

    #[test]
    fn only_our_own_wallpaper_programs_are_recognised() {
        assert!(is_own_swaybg(&proc(&["/usr/bin/swaybg", "-m", "fill", "-i", "/a.png"])));
        assert!(!is_own_swaybg(&proc(&["swaybg", "-c", "#000000"])));
        assert!(is_animated(&proc(&["/usr/bin/mpvpaper", "-o", "no-audio --loop", "DP-1", "/a.mp4"])));
        assert!(!is_animated(&proc(&["mpvpaper", "-o", "loop", "DP-1", "/a.mp4"])));
        assert!(is_animated(&proc(&["mpvpaper", "-o", "no-audio --loop --speed=2", "DP-1", "/a.mp4"])));
        assert!(is_animated(&proc(&["linux-wallpaperengine", "--screen-root", "DP-1", "--bg", "/p"])));
        assert!(!is_animated(&proc(&["linux-wallpaperengine", "/p"])));
    }

    #[test]
    fn steam_libraries_come_from_the_vdf() {
        let home = tempfile::tempdir().expect("a temp folder");
        let steam = home.path().join(".local/share/Steam");
        std::fs::create_dir_all(steam.join("steamapps")).expect("folder");
        let other = home.path().join("games");
        std::fs::create_dir_all(&other).expect("folder");
        std::fs::write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n  \"0\"\n  {{\n    \"path\"\t\t\"{}\"\n  }}\n}}\n",
                other.display()
            ),
        )
        .expect("write");
        let libs = steam_libraries(home.path());
        assert_eq!(libs.len(), 2);
        assert!(libs.contains(&std::fs::canonicalize(&other).expect("path")));
    }
}
