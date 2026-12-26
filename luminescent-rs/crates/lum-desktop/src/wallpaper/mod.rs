//! Desktop wallpaper switching for themes (`core/wallpaper.py` and `core/wallpaper_win.py`).
//!
//! A theme's wallpaper can be a picture or a Wallpaper Engine project. On Linux a picture goes to whatever
//! draws your wallpaper, the first one that answers: Caelestia (when its shell draws the background), Noctalia,
//! swww (which plays a GIF), hyprpaper, swaybg. Videos play with mpvpaper, one per screen, looped and silent;
//! Wallpaper Engine projects need linux-wallpaperengine. Settings → Overlay & Interface → "Wallpaper command"
//! replaces all of that with the user's own command. On Windows a picture is the normal Windows wallpaper and a
//! project opens through Wallpaper Engine's command line.
//!
//! Everything here blocks (programs are started and waited for), so callers run it on a thread of their own.

use std::path::Path;
#[cfg(unix)]
use std::sync::Mutex;
use std::time::Duration;

use lum_platform::runner::expand;

use crate::places::{Places, Tools};
use crate::procs;

#[cfg(unix)]
mod linux;
#[cfg(windows)]
mod windows;

#[cfg(windows)]
pub use windows::is_image;

pub use lum_core::wallpaper::{IMAGE_EXT, VIDEO_EXT, pick_from_folder};

/// What Settings says about wallpapers.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Options {
    /// Settings → Overlay & Interface → Wallpaper command (`{file}` is the wallpaper), empty for the built-in ones.
    pub custom_command: String,
    /// Settings → Overlay & Interface → the linux-wallpaperengine program (Windows: Wallpaper Engine's).
    pub engine_exe: String,
    /// GIF speed outside Luminescent (Settings → Appearance), `None` to play wallpapers as made.
    pub gif_speed: Option<f64>,
}

/// The wallpaper programs this run started, so a picture can stop a moving wallpaper.
#[derive(Debug, Default)]
pub struct Wallpapers {
    #[cfg(unix)]
    pub(crate) places: Option<Places>,
    pub(crate) tools: Tools,
    #[cfg(unix)]
    pub(crate) hypr: Option<lum_hypr::Hypr>,
    #[cfg(unix)]
    pub(crate) running: Mutex<linux::Running>,
}

/// A picture the platform's wallpaper setting takes.
#[cfg(unix)]
pub fn is_image(path: &Path) -> bool {
    lum_core::wallpaper::is_image(path)
}

impl Wallpapers {
    #[cfg(unix)]
    pub fn new(places: Places, tools: Tools) -> Wallpapers {
        Wallpapers { places: Some(places), tools, ..Wallpapers::default() }
    }

    #[cfg(not(unix))]
    pub fn new(_places: Places, tools: Tools) -> Wallpapers {
        Wallpapers { tools }
    }

    #[cfg(unix)]
    pub fn with_hypr(mut self, hypr: Option<lum_hypr::Hypr>) -> Wallpapers {
        self.hypr = hypr;
        self
    }

    #[cfg(unix)]
    pub(crate) fn hypr(&self) -> Option<&lum_hypr::Hypr> {
        self.hypr.as_ref()
    }

    #[cfg(unix)]
    pub(crate) fn places(&self) -> Places {
        self.places.clone().unwrap_or_else(|| Places::from_env(std::path::PathBuf::new()))
    }

    /// Puts `path` on the desktop. Gives back what did it ("swww", "Caelestia"...), or why nothing could.
    pub fn apply(&self, path: &str, opts: &Options) -> Result<String, String> {
        self.apply_on(path, None, opts)
    }

    /// The same for one monitor only, where what draws the wallpaper can do that.
    pub fn apply_on(&self, path: &str, on: Option<&str>, opts: &Options) -> Result<String, String> {
        let path = expand(path.trim().trim_matches('"'));
        if path.is_empty() {
            return Ok(String::new());
        }
        if !opts.custom_command.trim().is_empty() {
            return self.custom(&path, &opts.custom_command);
        }
        self.apply_built_in(&path, on, opts)
    }

    /// The user's own command. A picture ends any moving wallpaper first, as with the built-in ones.
    fn custom(&self, path: &str, command: &str) -> Result<String, String> {
        if is_image(Path::new(path)) {
            self.stop_animated(true);
        }
        let quoted = if cfg!(windows) {
            format!("\"{path}\"")
        } else {
            shlex::try_quote(path).map_err(|e| e.to_string())?.into_owned()
        };
        let line = if command.contains("{file}") {
            command.replace("{file}", &quoted)
        } else {
            format!("{command} {quoted}")
        };
        let (shell, flag) = if cfg!(windows) { ("cmd", "/c") } else { ("sh", "-c") };
        let shell = self.tools.which(shell).unwrap_or_else(|| shell.into());
        procs::run(&shell, &[flag.to_owned(), line], Duration::from_secs(60))?;
        tracing::info!("wallpaper set to {path} (own command)");
        Ok("your own command".to_owned())
    }
}
