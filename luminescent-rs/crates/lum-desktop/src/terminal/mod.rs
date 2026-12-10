//! Terminal theming (`core/terminal.py`): kitty's include line and `luminescent-theme.conf`, a Windows Terminal
//! fragment, the colours of Caelestia's fish sequences file and of terminals that are open, fastfetch's logo and
//! the start-up text fish prints. Every file outside Luminescent's data folder is copied to `data/terminal-backups`
//! before the first change, and what a theme added goes again when the theme stops using it.

pub mod cmatrix;
mod fastfetch;
mod greeting;
mod theme;

use std::fs;
use std::path::{Path, PathBuf};

use lum_core::clock::{Clock, SystemClock};
use lum_core::pyjson::{self, Style};
use lum_theme::Palette;
use serde_json::Value;

use crate::places::{Places, Tools};
pub use fastfetch::{info_box, logo_in, logo_value, top_level_key, with_logo};
pub use greeting::{own_greeting, script as greeting_script};
pub use theme::{
    APP_NAME, DEFAULT_INFO, INFO_MODULES, LOGO_POSITIONS, NAMES, NARROW, SLOTS, Scheme, TerminalTheme,
    colour_args, fragment, kitty_theme, sequences, slot,
};

const INCLUDE: &str = "include luminescent-theme.conf";
const MARK: &str = "# added by Luminescent: its theme colours (Settings > Overlay & Interface)";

/// The state of the include line in kitty.conf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IncludeState {
    /// kitty loads Luminescent's colours.
    Ok,
    /// An include line with a typo (`.con`).
    Broken,
    Missing,
}

/// A line that was meant to include luminescent-theme.conf but does not (a typo like ".con").
fn broken_include(line: &str) -> bool {
    let mut parts = line.trim().splitn(2, char::is_whitespace);
    let (Some(first), Some(rest)) = (parts.next(), parts.next()) else { return false };
    let rest = rest.trim_start();
    first == "include" && rest.starts_with("luminescent-theme") && rest != "luminescent-theme.conf"
}

pub fn include_state(kitty_conf_text: Option<&str>) -> IncludeState {
    let Some(text) = kitty_conf_text else { return IncludeState::Missing };
    let lines: Vec<&str> = text.split('\n').collect();
    if lines.iter().any(|l| l.trim() == INCLUDE) {
        IncludeState::Ok
    } else if lines.iter().any(|l| broken_include(l)) {
        IncludeState::Broken
    } else {
        IncludeState::Missing
    }
}

fn stamp() -> String {
    SystemClock.now().strftime("%Y%m%d-%H%M%S").to_string()
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(path, text).map_err(|e| e.to_string())
}

/// Written beside the target and moved over it, so a reader never sees half a file.
fn replace_text(path: &Path, text: &str) -> Result<(), String> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".lum-tmp");
    let tmp = PathBuf::from(tmp);
    fs::write(&tmp, text).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn copy_to(path: &Path, backups: &Path, name: &str) -> Result<(), String> {
    fs::create_dir_all(backups).map_err(|e| e.to_string())?;
    fs::copy(path, backups.join(name)).map(|_| ()).map_err(|e| e.to_string())
}

/// The terminal side of the desktop, and what it remembers between themes.
#[derive(Debug)]
pub struct Terminal {
    places: Places,
    tools: Tools,
    theme: TerminalTheme,
    palette: Palette,
    colours_on: bool,
    /// Windows Terminal: the fragment also gives the built-in profiles the scheme.
    own_windows: bool,
    icon_png: Option<PathBuf>,
}

impl Terminal {
    pub fn new(places: Places, tools: Tools) -> Terminal {
        Terminal {
            places,
            tools,
            theme: TerminalTheme::default(),
            palette: Palette::dark(),
            colours_on: true,
            own_windows: false,
            icon_png: None,
        }
    }

    /// Where open terminals are, for tests that must not reach the real ones.
    pub fn with_pts_dir(mut self, dir: impl Into<PathBuf>) -> Terminal {
        self.places.open_terminals = Some(dir.into());
        self
    }

    /// A theme was applied: its palette and its `terminal` key.
    pub fn set_theme(&mut self, palette: Palette, terminal: Option<&Value>) {
        self.palette = palette;
        self.theme = TerminalTheme::clean(terminal);
    }

    pub fn theme(&self) -> &TerminalTheme {
        &self.theme
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    pub fn scheme(&self) -> Scheme {
        Scheme::of(&self.palette, &self.theme)
    }

    pub fn set_icon(&mut self, png: Option<PathBuf>) {
        self.icon_png = png;
    }

    pub fn colours_on(&self) -> bool {
        self.colours_on
    }

    /// The colours of new kitty, alacritty and foot windows, by terminal name (empty while they are off).
    pub fn command_line_colours(&self) -> Vec<(String, Vec<String>)> {
        if !self.colours_on {
            return Vec::new();
        }
        let s = self.scheme();
        ["kitty", "alacritty", "foot"].iter().map(|t| ((*t).to_owned(), colour_args(t, &s))).collect()
    }

    // kitty

    pub fn kitty_dir(&self) -> PathBuf {
        self.places.config.join("kitty")
    }

    fn kitty_conf(&self) -> PathBuf {
        self.kitty_dir().join("kitty.conf")
    }

    fn kitty_theme_file(&self) -> PathBuf {
        self.kitty_dir().join("luminescent-theme.conf")
    }

    pub fn kitty_installed(&self) -> bool {
        self.tools.has("kitty")
    }

    pub fn kitty_include_state(&self) -> IncludeState {
        include_state(fs::read_to_string(self.kitty_conf()).ok().as_deref())
    }

    /// Tells every running kitty to read its config again.
    fn reload_kitty(&self) {
        if !self.places.signal_programs {
            return;
        }
        if let Some(pkill) = self.tools.which("pkill") {
            let cmd = [pkill.to_string_lossy().into_owned(), "-USR1".into(), "-x".into(), "kitty".into()];
            if let Err(e) = lum_platform::runner::start_detached(&cmd) {
                tracing::info!("could not reload kitty: {e}");
            }
        }
    }

    /// Writes the theme's colours to luminescent-theme.conf and makes running kittys reload.
    pub fn write_kitty_theme(&self) -> Result<(), String> {
        let s = self.scheme();
        write_text(&self.kitty_theme_file(), &kitty_theme(&s, &self.palette, &self.theme))?;
        self.reload_kitty();
        Ok(())
    }

    /// Adds the include line to kitty.conf (a copy of it goes to the backups first).
    pub fn link_kitty(&self) -> Result<(), String> {
        if self.kitty_include_state() == IncludeState::Ok {
            return self.write_kitty_theme();
        }
        let conf = self.kitty_conf();
        fs::create_dir_all(self.kitty_dir()).map_err(|e| e.to_string())?;
        let mut text = String::new();
        if conf.exists() {
            copy_to(&conf, &self.places.terminal_backups(), &format!("kitty.conf.{}", stamp()))?;
            text = fs::read_to_string(&conf).map_err(|e| e.to_string())?;
        }
        let lines: Vec<&str> = text.split('\n').collect();
        let text = if lines.iter().any(|l| broken_include(l)) {
            // the line is there with a typo: put it right where it is
            lines.iter().map(|l| if broken_include(l) { INCLUDE } else { l }).collect::<Vec<_>>().join("\n")
        } else {
            // at the end, so the theme wins over colours set earlier in the file
            let gap = if text.trim().is_empty() { "" } else { "\n\n" };
            format!("{}{gap}{MARK}\n{INCLUDE}\n", text.trim_end_matches('\n'))
        };
        fs::write(&conf, text).map_err(|e| e.to_string())?;
        self.write_kitty_theme()
    }

    /// Takes the include line out again (luminescent-theme.conf goes too).
    pub fn unlink_kitty(&self) -> Result<(), String> {
        let conf = self.kitty_conf();
        let text = fs::read_to_string(&conf).map_err(|e| e.to_string())?;
        let mut keep: Vec<&str> =
            text.split('\n').filter(|l| l.trim() != INCLUDE && l.trim() != MARK).collect();
        while keep.len() > 1 && keep[keep.len() - 1].is_empty() && keep[keep.len() - 2].is_empty() {
            keep.pop();
        }
        fs::write(&conf, keep.join("\n")).map_err(|e| e.to_string())?;
        let theme = self.kitty_theme_file();
        if theme.exists() {
            fs::remove_file(theme).map_err(|e| e.to_string())?;
        }
        self.reload_kitty();
        Ok(())
    }

    // Windows Terminal

    pub fn fragment_dir(&self) -> PathBuf {
        self.places.local_app.join("Microsoft").join("Windows Terminal").join("Fragments").join(APP_NAME)
    }

    fn fragment_file(&self) -> PathBuf {
        self.fragment_dir().join("luminescent.json")
    }

    fn write_fragment_file(&self) -> Result<(), String> {
        let dir = self.fragment_dir();
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let icon = match self.icon_png.as_deref().filter(|p| p.is_file()) {
            Some(png) => {
                let dst = dir.join("luminescent.png");
                fs::copy(png, &dst).map_err(|e| e.to_string())?;
                Some(dst.to_string_lossy().into_owned())
            }
            None => None,
        };
        let json = fragment(&self.scheme(), self.own_windows, icon.as_deref());
        let text = pyjson::to_string(&json, Style::indented(2));
        fs::write(self.fragment_file(), text).map_err(|e| e.to_string())
    }

    pub fn windows_scheme_present(&self) -> bool {
        self.colours_on && self.fragment_file().is_file()
    }

    fn wt_linked(&self) -> bool {
        fs::read_to_string(self.fragment_file()).is_ok_and(|t| t.contains("\"updates\""))
    }

    // your own terminal, kitty or Windows Terminal

    pub fn own_name() -> &'static str {
        if cfg!(windows) { "Windows Terminal" } else { "kitty" }
    }

    pub fn own_installed(&self) -> bool {
        if cfg!(windows) { self.tools.has("wt") } else { self.kitty_installed() }
    }

    pub fn own_linked(&self) -> bool {
        if cfg!(windows) { self.wt_linked() } else { self.kitty_include_state() == IncludeState::Ok }
    }

    pub fn link_own(&mut self) -> Result<(), String> {
        if cfg!(windows) {
            self.own_windows = true;
            self.write_fragment_file()
        } else {
            self.link_kitty()
        }
    }

    pub fn unlink_own(&mut self) -> Result<(), String> {
        if cfg!(windows) {
            self.own_windows = false;
            if self.colours_on { self.write_fragment_file() } else { self.remove_fragment_dir() }
        } else {
            self.unlink_kitty()
        }
    }

    pub fn write_own(&mut self) -> Result<(), String> {
        if cfg!(windows) {
            self.own_windows = true;
            self.write_fragment_file()
        } else {
            self.write_kitty_theme()
        }
    }

    fn remove_fragment_dir(&self) -> Result<(), String> {
        match fs::remove_dir_all(self.fragment_dir()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    }

    /// The Luminescent colours on for new terminal windows (on Windows the fragment goes in).
    pub fn colours_on_now(&mut self) -> Result<(), String> {
        self.colours_on = true;
        if cfg!(windows) { self.write_fragment_file() } else { Ok(()) }
    }

    pub fn colours_off(&mut self) {
        self.colours_on = false;
        if cfg!(windows)
            && !self.own_windows
            && let Err(e) = self.remove_fragment_dir()
        {
            tracing::warn!("could not remove the Terminal fragment: {e}");
        }
    }

    // colours for terminals that are already open

    fn sequences_file(&self) -> PathBuf {
        self.places.state.join("caelestia").join("sequences.txt")
    }

    pub fn fish_loads_caelestia(&self) -> bool {
        fs::read_to_string(self.places.config.join("fish").join("config.fish"))
            .is_ok_and(|t| t.contains("caelestia/sequences.txt"))
    }

    /// Caelestia's fish config prints this file at the start of every shell, which sets the 16 colours, 16 to 18,
    /// the text, background, cursor and selection: whatever kitty.conf says is painted over in every new shell. So
    /// the theme's colours go into that file too (a copy of Caelestia's own is kept), and into every terminal that
    /// is open, the way Caelestia does it.
    pub fn push_colours(&self) -> Result<(), String> {
        let seq = sequences(&self.scheme());
        let file = self.sequences_file();
        let backups = self.places.terminal_backups();
        if file.parent().is_some_and(Path::is_dir) && (file.is_file() || self.fish_loads_caelestia()) {
            let ours = backups.join("caelestia-sequences.ours");
            if let Ok(now) = fs::read_to_string(&file)
                && now != seq
                // what Luminescent wrote for an earlier theme is not Caelestia's to be put back
                && fs::read_to_string(&ours).ok().as_deref() != Some(&now)
            {
                write_text(&backups.join("caelestia-sequences.txt"), &now)?;
            }
            replace_text(&file, &seq)?;
            write_text(&ours, &seq)?;
        }
        self.send_to_open_terminals(&seq);
        Ok(())
    }

    /// Caelestia's own terminal colours back (when Luminescent had put the theme's there).
    pub fn give_back_colours(&self) {
        let keep = self.places.terminal_backups().join("caelestia-sequences.txt");
        let Ok(seq) = fs::read_to_string(&keep) else { return };
        if fs::write(self.sequences_file(), &seq).is_err() || fs::remove_file(&keep).is_err() {
            return;
        }
        let _ = fs::remove_file(self.places.terminal_backups().join("caelestia-sequences.ours"));
        self.send_to_open_terminals(&seq);
    }

    /// Writes colour codes to every terminal of this user that is open (only colours, nothing is typed).
    pub fn send_to_open_terminals(&self, seq: &str) {
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
            let Some(dir) = self.places.open_terminals.as_ref().and_then(|d| fs::read_dir(d).ok()) else {
                return;
            };
            // SAFETY: getuid has no failure case.
            let me = unsafe { libc::getuid() };
            for entry in dir.filter_map(Result::ok) {
                if !entry.file_name().to_string_lossy().chars().all(|c| c.is_ascii_digit()) {
                    continue;
                }
                if entry.metadata().is_ok_and(|m| m.uid() != me) {
                    continue;
                }
                let opened = fs::OpenOptions::new()
                    .write(true)
                    .custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY)
                    .open(entry.path());
                if let Ok(mut tty) = opened {
                    let _ = tty.write_all(seq.as_bytes());
                }
            }
        }
        #[cfg(not(unix))]
        let _ = seq;
    }

    // fastfetch

    pub fn fastfetch_conf(&self) -> PathBuf {
        self.places.config.join("fastfetch").join("config.jsonc")
    }

    fn luminescent_fastfetch(&self) -> PathBuf {
        self.places.config.join("fastfetch").join("luminescent.jsonc")
    }

    /// The logo value in fastfetch's config as JSON text, `None` when the file or the key is not there.
    pub fn fastfetch_logo(&self) -> Option<String> {
        logo_in(&fs::read_to_string(self.fastfetch_conf()).ok()?)
    }

    /// Puts `value` (JSON text) in as fastfetch's logo, or takes the key out with `None`. A copy goes to the
    /// backups first.
    pub fn set_fastfetch_logo(&self, value: Option<&str>) -> Result<(), String> {
        let conf = self.fastfetch_conf();
        let text =
            fs::read_to_string(&conf).map_err(|e| format!("fastfetch's config was not found ({e})."))?;
        let Some(new) = with_logo(&text, value)? else { return Ok(()) };
        copy_to(&conf, &self.places.terminal_backups(), &format!("fastfetch.config.{}", stamp()))?;
        replace_text(&conf, &new)
    }

    pub fn theme_logo_value(&self) -> Option<String> {
        logo_value(&self.theme, &self.places.home)
    }

    // the start-up text

    fn fish_dir(&self) -> PathBuf {
        self.places.config.join("fish")
    }

    pub fn greeting_file(&self) -> PathBuf {
        self.fish_dir().join("conf.d").join("luminescent-greeting.fish")
    }

    /// The text of the user's own fish greeting and its fastfetch options, as a starting point for the theme's.
    pub fn read_own_greeting(&self) -> (String, String) {
        let path = self.fish_dir().join("functions").join("fish_greeting.fish");
        fs::read_to_string(path).map(|s| own_greeting(&s)).unwrap_or_default()
    }

    pub fn greeting_script(&self) -> String {
        greeting_script(&self.theme, &self.luminescent_fastfetch())
    }

    pub fn info_box_config(&self) -> Option<String> {
        let g = self.theme.greeting()?;
        let own = self.fastfetch_logo();
        Some(info_box(g, self.theme_logo_value().as_deref(), own.as_deref()))
    }

    /// Puts the theme's start-up text in place, or takes Luminescent's away when the theme has none.
    pub fn write_greeting(&self) -> Result<(), String> {
        let (greeting_file, info_file) = (self.greeting_file(), self.luminescent_fastfetch());
        let Some(g) = self.theme.greeting() else {
            for p in [&greeting_file, &info_file] {
                let head = fs::read_to_string(p)
                    .map(|t| t.lines().take(2).collect::<Vec<_>>().join("\n"))
                    .unwrap_or_default();
                if head.contains("Luminescent") {
                    fs::remove_file(p).map_err(|e| e.to_string())?;
                }
            }
            return Ok(());
        };
        if !self.fish_dir().is_dir() {
            return Err("fish's config folder was not found, so the start-up text was not set.".to_owned());
        }
        if g.get("info").and_then(Value::as_str) == Some("luminescent")
            && let Some(text) = self.info_box_config()
        {
            write_text(&info_file, &text)?;
        }
        if let Some(dir) = greeting_file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        if let Ok(old) = fs::read_to_string(&greeting_file)
            && !old.lines().next().unwrap_or_default().contains("Luminescent")
        {
            // somebody else's file by that name: keep a copy
            copy_to(&greeting_file, &self.places.terminal_backups(), "luminescent-greeting.fish.yours")?;
        }
        fs::write(&greeting_file, self.greeting_script()).map_err(|e| e.to_string())
    }
}
