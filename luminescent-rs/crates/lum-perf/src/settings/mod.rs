//! The computer's own settings, for the System Settings module (`core/syscontrol.py`): displays, the mouse,
//! touchpad and keyboard, the look of the desktop, power and sleep, date and time, network, brightness, night
//! light and what the computer is.
//!
//! Linux:
//!   * Hyprland: monitors and options through its control socket (`hl.monitor` / `hl.config`). These last
//!     only until Hyprland reloads its config, so System Settings keeps what you changed and puts it back
//!     after a reload or a restart (Settings → System Settings → Keep my changes).
//!   * X11: monitors through xrandr. GNOME: mouse, touchpad and keyboard through gsettings.
//!   * Everywhere: GTK's dark mode, cursor and text size through gsettings, power modes over D-Bus, the
//!     backlight through logind, monitors over DDC/CI, night light through hyprsunset, gammastep or wlsunset.
//!
//! Windows: `SystemParametersInfo`, `ChangeDisplaySettingsEx`, the registry, powercfg, DDC/CI and the gamma
//! ramp. Nothing needs administrator rights, and Windows keeps every change by itself.
//!
//! The settings are [`Tweak`]s, as Boost's are: read all of them on a worker thread with [`read_all`], change
//! one on a worker with [`set`], and read it again with [`read`] when the change was refused.

pub mod about;
pub mod brightness;
pub mod desktop;
pub mod displays;
pub mod idle;
pub mod mouse;
pub mod night;
#[cfg(unix)]
mod options;
mod system;
#[cfg(windows)]
mod win;

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::tweaks::{Tweak, Val};

/// The pages of settings, in order: key, title and icon. Python's 🗂, 🕒 and 📶 are not in the fonts.
pub const GROUPS: &[(&str, &str, &str)] = &[
    ("mouse", "Mouse", "🖱"),
    ("touchpad", "Touchpad", "▭"),
    ("keyboard", "Keyboard", "⌨"),
    ("desktop", "Windows & desktop", "▣"),
    ("appearance", "Appearance", "◐"),
    ("explorer", "Explorer & taskbar", "▤"),
    ("power", "Power & sleep", "⚡"),
    ("time", "Date & time", "◷"),
    ("system", "Network & system", "◉"),
];

/// What changes the displays and input here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backend {
    Hyprland,
    X11,
    Gnome,
    Windows,
    None,
}

/// The desktop the settings are for: its kind, and the Hyprland to talk to (tests hand in a fake one).
#[derive(Debug, Clone)]
pub struct Desk {
    pub backend: Backend,
    #[cfg(unix)]
    pub hypr: Option<lum_hypr::Hypr>,
    /// Whether the computer's own settings are read as well (time, network, cursor, GTK, screen off and sleep).
    /// A stand-in desktop in a test reads only its pretend Hyprland, so what it shows does not depend on the
    /// machine the test runs on.
    pub system: bool,
    /// Options for hardware that is not there as well (`syscontrol.show_unused_pages`).
    pub unused: bool,
}

impl Desk {
    /// The desktop this session runs in.
    pub fn detect() -> Desk {
        #[cfg(windows)]
        return Desk { backend: Backend::Windows, system: true, unused: false };
        #[cfg(unix)]
        {
            if let Some(hypr) = lum_hypr::Hypr::from_env() {
                return Desk::hyprland(hypr);
            }
            let env = |k: &str| std::env::var(k).unwrap_or_default();
            let backend = if env("XDG_SESSION_TYPE") == "x11" && program("xrandr").is_some() {
                Backend::X11
            } else if env("XDG_CURRENT_DESKTOP").to_uppercase().contains("GNOME")
                && program("gsettings").is_some()
            {
                Backend::Gnome
            } else {
                Backend::None
            };
            Desk { backend, hypr: None, system: true, unused: false }
        }
    }

    #[cfg(unix)]
    pub fn hyprland(hypr: lum_hypr::Hypr) -> Desk {
        Desk { backend: Backend::Hyprland, hypr: Some(hypr), system: true, unused: false }
    }

    /// A pretend Hyprland and nothing else of the computer (tests).
    #[cfg(unix)]
    pub fn stand_in(hypr: lum_hypr::Hypr) -> Desk {
        Desk { system: false, ..Desk::hyprland(hypr) }
    }

    /// Nothing to change: no Hyprland, no X11, no GNOME (tests, a bare session).
    pub fn none() -> Desk {
        Desk {
            backend: Backend::None,
            #[cfg(unix)]
            hypr: None,
            system: true,
            unused: false,
        }
    }

    pub fn is_hyprland(&self) -> bool {
        self.backend == Backend::Hyprland
    }

    /// Hyprland scales monitors; Windows does it per monitor in its own Settings, X11 not at all.
    pub fn can_scale(&self) -> bool {
        self.is_hyprland()
    }

    pub fn has_primary(&self) -> bool {
        matches!(self.backend, Backend::Windows | Backend::X11)
    }

    pub fn has_vrr(&self) -> bool {
        self.is_hyprland()
    }

    pub fn can_change_monitors(&self) -> bool {
        matches!(self.backend, Backend::Hyprland | Backend::Windows | Backend::X11)
    }
}

/// Every setting this computer lets Luminescent change, with its value now. Reads the system (powercfg and
/// gsettings take a moment), so call it on a worker thread.
pub fn read_all(desk: &Desk) -> Vec<Tweak> {
    let mut out = Vec::new();
    #[cfg(windows)]
    out.extend(win::options());
    #[cfg(unix)]
    {
        if desk.is_hyprland() {
            out.extend(options::hyprland(desk));
        } else if desk.backend == Backend::Gnome {
            out.extend(options::gnome_input());
        }
        if desk.system {
            out.extend(options::cursor(desk));
            out.extend(options::gtk_appearance());
        }
    }
    if desk.system {
        out.extend(idle::options(desk));
        out.extend(system::time_options());
        out.extend(system::system_options());
    }
    out
}

/// What one setting is now.
pub fn read(desk: &Desk, key: &str) -> Option<Val> {
    #[cfg(unix)]
    if let Some(path) = key.strip_prefix("hypr:") {
        return options::hypr_read(desk, path);
    }
    read_all(desk).into_iter().find(|t| t.key == key).and_then(|t| t.value)
}

/// Changes one setting. `Err` says what went wrong in a few words.
pub fn set(desk: &Desk, key: &str, value: &Val) -> Result<(), String> {
    let _ = desk;
    #[cfg(unix)]
    {
        if let Some(path) = key.strip_prefix("hypr:") {
            return options::hypr_set(desk, path, value);
        }
        if let Some(what) = key.strip_prefix("cursor:") {
            return options::set_cursor(desk, what, value);
        }
        if let Some(rest) = key.strip_prefix("gs:") {
            let (schema, name) = rest.rsplit_once(':').ok_or("not a gsettings key")?;
            return options::gs_set(schema, name, value);
        }
    }
    if key == "power:profile" {
        return crate::power::set_active(&value.text());
    }
    if key.starts_with("idle:") || key.starts_with("power:") {
        return idle::set(desk, key, value);
    }
    if key.starts_with("time:") || key.starts_with("net:") {
        return system::set(key, value);
    }
    #[cfg(windows)]
    if key.starts_with("win:") {
        return win::set(key, value);
    }
    Err(format!("{key} is not a setting here"))
}

/// A program on the PATH.
pub(crate) fn program(name: &str) -> Option<PathBuf> {
    crate::nvidia::find_program(name)
}

/// What a program printed, or `None` when it is missing, fails or takes longer than `limit`.
pub(crate) fn output(name: &str, args: &[&str], limit: Duration) -> Option<String> {
    crate::nvidia::run(&program(name)?, args, limit)
}

/// `Ok` when the program worked, else the last line it complained with.
pub(crate) fn run_err(name: &str, args: &[&str], limit: Duration) -> Result<(), String> {
    let Some(exe) = program(name) else { return Err(format!("{name} is not installed")) };
    let mut cmd = Command::new(exe);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up for powercfg
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("{name}: {e}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => {
                use std::io::Read;
                let mut text = String::new();
                if let Some(mut err) = child.stderr.take() {
                    let _ = err.read_to_string(&mut text);
                }
                if text.trim().is_empty()
                    && let Some(mut out) = child.stdout.take()
                {
                    let _ = out.read_to_string(&mut text);
                }
                let last = text.trim().lines().last().unwrap_or_default().trim().to_owned();
                return Err(if last.is_empty() { format!("{name} failed") } else { last });
            }
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name} took too long"));
            }
            Err(e) => return Err(format!("{name}: {e}")),
        }
    }
}

/// `~/.config` (or `$XDG_CONFIG_HOME`).
pub(crate) fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .unwrap_or_default()
}

/// Writes through a temporary file next to it, so a crash never leaves half a config.
pub(crate) fn write_atomic(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".lum-tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}
