//! Caelestia looks per Luminescent theme: what a theme changes in the Caelestia shell besides its colours.
//!
//! Shell settings (how see-through its panels are, fonts, sizes, the dashboard and power menu pictures, the logo,
//! the lock screen, the desktop clock, the screen border...) are written into `~/.config/caelestia/shell.json`
//! when the theme is applied, a backup first; Caelestia reloads that file by itself. What the file had before is
//! remembered, so switching to a theme that leaves a setting alone puts the old value back.
//!
//! Two things Caelestia has no setting for, a picture in place of the lyrics on the dashboard's media page and a
//! picture behind the lock screen, need two of its files changed. Luminescent never edits Caelestia's own files:
//! it builds `~/.config/quickshell/caelestia`, which Quickshell uses before the system copy, out of links to every
//! system file except those two, which are patched copies. The patched files read what to show from
//! `~/.local/state/luminescent/caelestia.json`, so switching themes needs no restart; turning the extras on or off
//! needs Caelestia to restart once.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lum_core::pyjson::{self, Style};
use serde_json::{Map, Value, json};

use super::patches::PATCHED;
use super::{backup, config_dir, replace_file};
use crate::places::{Places, Tools};

/// Only a folder with this file in it is ours to rebuild or remove.
const MARK: &str = ".luminescent-mirror";
const SYSTEM_QS: &str = "/etc/xdg/quickshell/caelestia";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Bool,
    Real {
        lo: f64,
        hi: f64,
        step: f64,
    },
    Int {
        lo: i64,
        hi: i64,
    },
    Font,
    Image,
    /// One of these words, each with what it is called.
    Choice(&'static [(&'static str, &'static str)]),
}

#[derive(Debug, Clone, Copy)]
pub struct Row {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
}

pub struct Group {
    pub title: &'static str,
    pub rows: &'static [Row],
}

const fn row(key: &'static str, label: &'static str, kind: Kind) -> Row {
    Row { key, label, kind }
}

const fn real(lo: f64, hi: f64, step: f64) -> Kind {
    Kind::Real { lo, hi, step }
}

pub const OPTIONS: &[Group] = &[
    Group {
        title: "SEE-THROUGH",
        rows: &[
            row("appearance.transparency.enabled", "See-through panels", Kind::Bool),
            row(
                "appearance.transparency.base",
                "How solid the panels are (sidebar, dashboard, bar)",
                real(0.0, 1.0, 0.05),
            ),
            row("appearance.transparency.layers", "How solid what sits on them is", real(0.0, 1.0, 0.05)),
        ],
    },
    Group {
        title: "SIZE AND SHAPE",
        rows: &[
            row("appearance.rounding.scale", "Rounding", real(0.0, 3.0, 0.1)),
            row("appearance.spacing.scale", "Spacing", real(0.5, 2.0, 0.05)),
            row("appearance.padding.scale", "Padding", real(0.5, 2.0, 0.05)),
            row("appearance.font.scale", "Text size", real(0.7, 1.6, 0.05)),
            row("border.thickness", "Screen border thickness", Kind::Int { lo: 0, hi: 40 }),
            row("border.rounding", "Screen border rounding", Kind::Int { lo: 0, hi: 80 }),
            row("border.smoothing", "How softly panels grow out of the border", Kind::Int { lo: 0, hi: 60 }),
        ],
    },
    Group {
        title: "BAR",
        rows: &[
            row("bar.position", "Where it is", Kind::Choice(EDGES)),
            row("bar.persistent", "Always there (off: only while it is needed)", Kind::Bool),
            row("bar.showOnHover", "Comes out when the mouse is at its edge", Kind::Bool),
            row("bar.clock.showDate", "Date in the clock", Kind::Bool),
            row("bar.clock.showSeconds", "Seconds in the clock", Kind::Bool),
            row("bar.clock.background", "Clock on a background", Kind::Bool),
            row("bar.tray.compact", "Tray icons folded away", Kind::Bool),
            row("bar.tray.background", "Tray on a background", Kind::Bool),
            row("bar.tray.recolour", "Tray icons in the theme's colours", Kind::Bool),
            row("bar.workspaces.showWindows", "Icons of the windows on each workspace", Kind::Bool),
            row("bar.workspaces.occupiedBg", "Workspaces with windows on a background", Kind::Bool),
            row("bar.workspaces.activeTrail", "The active workspace leaves a trail", Kind::Bool),
        ],
    },
    Group {
        title: "MOVEMENT",
        rows: &[
            row(
                "appearance.anim.durations.scale",
                "How long animations take (higher is slower)",
                real(0.2, 3.0, 0.1),
            ),
            row("appearance.deformScale", "How much panels stretch as they move", real(0.0, 3.0, 0.1)),
        ],
    },
    Group {
        title: "FONTS",
        rows: &[
            row("appearance.font.headline.family", "Big text (the lock screen clock, headings)", Kind::Font),
            row("appearance.font.title.family", "Titles", Kind::Font),
            row("appearance.font.body.family", "Body text", Kind::Font),
            row("appearance.font.label.family", "Labels and buttons", Kind::Font),
            row("appearance.font.mono.family", "Monospace", Kind::Font),
            row("appearance.font.clock", "Desktop clock", Kind::Font),
        ],
    },
    Group {
        title: "PICTURES",
        rows: &[
            row("paths.mediaGif", "Dashboard picture (next to the music controls)", Kind::Image),
            row(
                "general.mediaGifSpeedAdjustment",
                "Its speed (it follows the beat; higher is slower)",
                real(50.0, 600.0, 10.0),
            ),
            row("paths.sessionGif", "Power menu picture (shut down, reboot, log out)", Kind::Image),
            row("general.sessionGifSpeed", "Its speed", real(0.1, 3.0, 0.1)),
            row("general.logo", "Logo (dashboard and lock screen)", Kind::Image),
            row("paths.noNotifsPic", "Sidebar picture when there are no notifications", Kind::Image),
        ],
    },
    Group {
        title: "LOCK SCREEN",
        rows: &[
            row(
                "lock.useWallpaper",
                "The wallpaper behind it (off: a blur of what was on screen)",
                Kind::Bool,
            ),
            row("lock.recolourLogo", "Logo in the theme's colours", Kind::Bool),
            row("lock.hideNotifs", "Hide notifications", Kind::Bool),
            row("paths.lockNoNotifsPic", "Picture when there are no notifications", Kind::Image),
        ],
    },
    Group {
        title: "DASHBOARD",
        rows: &[
            row("dashboard.showMedia", "Media page", Kind::Bool),
            row("dashboard.showPerformance", "Performance page", Kind::Bool),
            row("dashboard.showWeather", "Weather page", Kind::Bool),
        ],
    },
    Group {
        title: "DESKTOP",
        rows: &[
            row("background.desktopClock.enabled", "Clock on the desktop", Kind::Bool),
            row("background.desktopClock.scale", "Its size", real(0.5, 3.0, 0.1)),
            row("background.visualiser.enabled", "Audio visualiser on the desktop", Kind::Bool),
            row("background.visualiser.blur", "Blur behind the visualiser", Kind::Bool),
            row("background.visualiser.rounding", "Rounding of its bars", real(0.0, 3.0, 0.1)),
            row("background.visualiser.spacing", "Room between its bars", real(0.0, 5.0, 0.1)),
        ],
    },
];

const EDGES: &[(&str, &str)] =
    &[("left", "On the left"), ("top", "At the top"), ("right", "On the right"), ("bottom", "At the bottom")];

/// A few settings that go together: name, what it does, and the values as JSON.
pub struct Preset {
    pub name: &'static str,
    pub about: &'static str,
    values: &'static [(&'static str, &'static str)],
}

impl Preset {
    pub fn values(&self) -> Map<String, Value> {
        self.values
            .iter()
            .filter_map(|(k, v)| Some(((*k).to_owned(), serde_json::from_str(v).ok()?)))
            .collect()
    }
}

pub const PRESETS: &[Preset] = &[
    Preset {
        name: "Compact",
        about: "Small gaps, a thin border and a bar with only what is needed",
        values: &[
            ("appearance.spacing.scale", "0.8"),
            ("appearance.padding.scale", "0.8"),
            ("border.thickness", "6"),
            ("border.rounding", "18"),
            ("bar.clock.showDate", "false"),
            ("bar.clock.showSeconds", "false"),
            ("bar.tray.compact", "true"),
            ("bar.workspaces.showWindows", "false"),
        ],
    },
    Preset {
        name: "Airy",
        about: "Room around everything and rounder corners",
        values: &[
            ("appearance.spacing.scale", "1.2"),
            ("appearance.padding.scale", "1.2"),
            ("appearance.rounding.scale", "1.2"),
            ("border.thickness", "14"),
            ("border.rounding", "34"),
            ("border.smoothing", "28"),
            ("bar.clock.showDate", "true"),
        ],
    },
    Preset {
        name: "Hidden bar",
        about: "The bar comes out when the mouse is at its edge, and windows get its room",
        values: &[("bar.persistent", "false"), ("bar.showOnHover", "true"), ("border.thickness", "4")],
    },
];

pub fn kind_of(key: &str) -> Option<Kind> {
    OPTIONS.iter().flat_map(|g| g.rows).find(|r| r.key == key).map(|r| r.kind)
}

/// What Caelestia uses for a key that is not in shell.json, from its own source (plugin/src/Caelestia/Config, 2.5).
/// `None` where that is not a number or a switch that can be shown (a picture inside the shell, no font of its own).
pub fn default_of(key: &str) -> Option<Value> {
    Some(match key {
        "appearance.transparency.base" => json!(0.85),
        "appearance.transparency.layers" => json!(0.4),
        "appearance.rounding.scale"
        | "appearance.spacing.scale"
        | "appearance.padding.scale"
        | "appearance.font.scale"
        | "appearance.anim.durations.scale"
        | "appearance.deformScale"
        | "background.visualiser.rounding"
        | "background.visualiser.spacing"
        | "background.desktopClock.scale" => json!(1.0),
        "border.smoothing" => json!(20),
        "bar.position" => json!("left"),
        "border.thickness" => json!(10),
        "border.rounding" => json!(25),
        "appearance.font.clock" => json!("Rubik"),
        "general.mediaGifSpeedAdjustment" => json!(300.0),
        "general.sessionGifSpeed" => json!(0.7),
        "bar.persistent"
        | "bar.showOnHover"
        | "bar.workspaces.showWindows"
        | "bar.workspaces.activeTrail"
        | "lock.recolourLogo"
        | "dashboard.showMedia"
        | "dashboard.showPerformance"
        | "dashboard.showWeather" => {
            json!(true)
        }
        _ if kind_of(key) == Some(Kind::Bool) => json!(false),
        _ => return None,
    })
}

/// The extras that need the patched files: key, label, kind (`image` or `blur`).
pub const EXTRAS: [(&str, &str, &str); 3] = [
    ("lyrics_image", "Picture in place of the lyrics (dashboard \u{2192} media)", "image"),
    ("lock_image", "Picture behind the lock screen (a GIF moves)", "image"),
    ("lock_blur", "How much the lock screen background is blurred", "blur"),
];

fn shell_json(places: &Places) -> PathBuf {
    config_dir(places).join("shell.json")
}

/// Caelestia's screen border as it draws it: (thickness, rounding of its inner corners) in pixels. Missing keys
/// take Caelestia's own defaults (`Appearance.padding.normal` and `Appearance.rounding.large`, times their
/// scales); a value set in shell.json is used as it is.
pub fn border(shell: &Map<String, Value>) -> (f32, f32) {
    let number = |key: &str| lookup(shell, key).and_then(Value::as_f64);
    let padding = number("appearance.padding.scale").unwrap_or(1.0);
    let rounding = number("appearance.rounding.scale").unwrap_or(1.0);
    let thickness = number("border.thickness").unwrap_or(10.0 * padding);
    let round = number("border.rounding").unwrap_or(25.0 * rounding);
    (thickness.max(0.0) as f32, round.max(0.0) as f32)
}

/// Reads [`border`] from the user's shell.json, if Caelestia is set up.
pub fn border_of(places: &Places) -> Option<(f32, f32)> {
    let text = fs::read_to_string(shell_json(places)).ok()?;
    match serde_json::from_str(&text) {
        Ok(Value::Object(d)) => Some(border(&d)),
        _ => Some(border(&Map::new())),
    }
}

/// A dotted key ("appearance.font.scale") in shell.json.
pub fn lookup<'a>(d: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    let mut parts = key.split('.');
    let mut cur = d.get(parts.next()?)?;
    for part in parts {
        cur = cur.as_object()?.get(part)?;
    }
    Some(cur)
}

fn set(d: &mut Map<String, Value>, key: &str, value: Value) {
    let parts: Vec<&str> = key.split('.').collect();
    let (leaf, path) = parts.split_last().expect("a key has a last part");
    let mut cur = d;
    for part in path {
        if !cur.get(*part).is_some_and(Value::is_object) {
            cur.insert((*part).to_owned(), Value::Object(Map::new()));
        }
        cur = match cur.get_mut(*part) {
            Some(Value::Object(o)) => o,
            _ => unreachable!("an object was just put there"),
        };
    }
    cur.insert((*leaf).to_owned(), value);
}

/// Takes the key out, and any group left empty by that.
fn drop_key(d: &mut Map<String, Value>, key: &str) {
    let parts: Vec<&str> = key.split('.').collect();
    let Some((leaf, path)) = parts.split_last() else { return };
    match path.split_first() {
        None => {
            d.shift_remove(*leaf);
        }
        Some((first, rest)) => {
            let Some(Value::Object(inner)) = d.get_mut(*first) else { return };
            drop_key(inner, &rest.iter().chain(std::iter::once(leaf)).copied().collect::<Vec<_>>().join("."));
            if inner.is_empty() {
                d.shift_remove(*first);
            }
        }
    }
}

/// Puts one dotted key into it, or takes it out (`null`).
pub fn put(d: &mut Map<String, Value>, key: &str, value: &Value) {
    if value.is_null() { drop_key(d, key) } else { set(d, key, value.clone()) }
}

/// Only keys Luminescent knows, with values of the right type.
pub fn clean(values: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in values.and_then(Value::as_object).into_iter().flatten() {
        match (kind_of(k), v) {
            (Some(Kind::Bool), Value::Bool(_)) => {
                out.insert(k.clone(), v.clone());
            }
            (Some(Kind::Real { .. }), Value::Number(n)) => {
                let x = n.as_f64().unwrap_or(0.0);
                out.insert(k.clone(), json!((x * 1000.0).round() / 1000.0));
            }
            (Some(Kind::Int { .. }), Value::Number(n)) => {
                out.insert(k.clone(), json!(n.as_f64().unwrap_or(0.0) as i64));
            }
            (Some(Kind::Font | Kind::Image), Value::String(s)) if !s.trim().is_empty() => {
                out.insert(k.clone(), json!(s.trim()));
            }
            (Some(Kind::Choice(words)), Value::String(s)) if words.iter().any(|(w, _)| w == s) => {
                out.insert(k.clone(), v.clone());
            }
            _ => {}
        }
    }
    out
}

/// What to write for a theme that wants `wanted`, given `now` (shell.json) and what shell.json had before themes
/// changed it (`before`: key to old value, `null` when it was not there). Returns the changes (`null`: take the
/// key out) and the new `before`.
pub fn plan_shell(
    now: &Map<String, Value>,
    wanted: &Map<String, Value>,
    before: &Map<String, Value>,
) -> (Map<String, Value>, Map<String, Value>) {
    // what this theme leaves alone goes back
    let mut changes: Map<String, Value> = before
        .iter()
        .filter(|(k, _)| !wanted.contains_key(*k))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let mut keep: Map<String, Value> =
        before.iter().filter(|(k, _)| wanted.contains_key(*k)).map(|(k, v)| (k.clone(), v.clone())).collect();
    for (k, v) in wanted {
        if !keep.contains_key(k) {
            keep.insert(k.clone(), lookup(now, k).cloned().unwrap_or(Value::Null));
        }
        changes.insert(k.clone(), v.clone());
    }
    changes.retain(|k, v| lookup(now, k).unwrap_or(&Value::Null) != &*v);
    (changes, keep)
}

pub fn clean_extras(values: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (k, v) in values.and_then(Value::as_object).into_iter().flatten() {
        match (k.as_str(), v) {
            ("lyrics_image" | "lock_image", Value::String(s)) if !s.trim().is_empty() => {
                out.insert(k.clone(), json!(s.trim()));
            }
            ("lock_blur" | "glow_strength", Value::Number(n)) => {
                out.insert(k.clone(), json!(n.as_f64().unwrap_or(1.0).clamp(0.0, 1.0)));
            }
            ("glow", Value::Bool(b)) => {
                out.insert(k.clone(), json!(b));
            }
            _ => {}
        }
    }
    out
}

/// What the patched files take besides the theme's pictures.
#[derive(Debug, Clone, PartialEq)]
pub struct StateMore {
    /// GIF speed for the pictures (1 as made, 0 paused).
    pub gif_speed: f64,
    /// The glow's colour (`#RRGGBB`) and strength (0 to 1), `None` for Caelestia's own shadow.
    pub glow: Option<(String, f64)>,
}

impl Default for StateMore {
    fn default() -> StateMore {
        StateMore { gif_speed: 1.0, glow: None }
    }
}

/// What a theme's `caelestia.extras` says about the glow: `glow` on, with `glow_strength` (0 to 1).
pub fn glow_of(extras: Option<&Value>, colour: &str) -> Option<(String, f64)> {
    let e = extras?.as_object()?;
    if !e.get("glow").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let strength = e.get("glow_strength").and_then(Value::as_f64).unwrap_or(0.5);
    Some((colour.to_owned(), strength.clamp(0.0, 1.0)))
}

/// `~/.config/quickshell/caelestia`: the shell Quickshell uses before the system copy.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum MirrorState {
    /// Caelestia runs as installed.
    Off,
    /// Our mirror is in place.
    On,
    /// Someone else's folder, which is never touched.
    Foreign,
}

pub struct Look {
    places: Places,
    tools: Tools,
    system_qs: PathBuf,
}

impl Look {
    pub fn new(places: Places, tools: Tools) -> Look {
        Look { places, tools, system_qs: PathBuf::from(SYSTEM_QS) }
    }

    pub fn with_system_files(mut self, dir: impl Into<PathBuf>) -> Look {
        self.system_qs = dir.into();
        self
    }

    pub fn available(&self) -> bool {
        !cfg!(windows) && shell_json(&self.places).is_file()
    }

    pub fn read_shell(&self) -> Map<String, Value> {
        let Ok(text) = fs::read_to_string(shell_json(&self.places)) else { return Map::new() };
        match serde_json::from_str(&text) {
            Ok(Value::Object(d)) => d,
            _ => Map::new(),
        }
    }

    /// The font of Caelestia's texts, when shell.json names one.
    pub fn font(&self) -> Option<String> {
        let shell = Value::Object(self.read_shell());
        // its older versions kept it somewhere else
        let places = ["/appearance/font/body/family", "/appearance/font/family/sans"];
        let name = places.iter().find_map(|at| shell.pointer(at)?.as_str().map(str::trim))?;
        (!name.is_empty()).then(|| name.to_owned())
    }

    /// shell.json to change it. One that can not be read is an error: taken for an empty one, it was written over with
    /// nothing but our own keys.
    fn shell_to_change(&self) -> Result<Map<String, Value>, String> {
        let path = shell_json(&self.places);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Err("Caelestia's shell.json was not found.".to_owned());
            }
            Err(e) => return Err(format!("Could not read Caelestia's shell.json: {e}")),
        };
        if text.trim().is_empty() {
            return Ok(Map::new());
        }
        match serde_json::from_str(&text) {
            Ok(Value::Object(d)) => Ok(d),
            Ok(_) => Err(lum_hypr::workspaces::NOT_JSON.to_owned()),
            Err(e) => Err(format!("{} (line {})", lum_hypr::workspaces::NOT_JSON, e.line())),
        }
    }

    /// Puts `changes` (dotted key to value, `null` takes the key out) into shell.json.
    pub fn write_shell(&self, changes: &Map<String, Value>) -> Result<(), String> {
        if changes.is_empty() {
            return Ok(());
        }
        let mut d = self.shell_to_change()?;
        for (k, v) in changes {
            put(&mut d, k, v);
        }
        self.write_back(d, true)
    }

    fn write_back(&self, d: Map<String, Value>, copy_first: bool) -> Result<(), String> {
        let path = shell_json(&self.places);
        let text = pyjson::to_string(&Value::Object(d), Style::indented(4)) + "\n";
        let copied = if copy_first { backup(&self.places, &path).map(|_| ()) } else { Ok(()) };
        copied
            .and_then(|()| replace_file(&path, &text))
            .map_err(|e| format!("Could not write shell.json: {e}"))
    }

    /// The same for a page where one change follows another: only the `first` one keeps a copy, and a shell.json that
    /// is not there is made.
    pub fn change_shell(&self, changes: &Map<String, Value>, first: bool) -> Result<(), String> {
        let path = shell_json(&self.places);
        let there = path.exists();
        let mut d = if there { self.shell_to_change()? } else { Map::new() };
        for (k, v) in changes {
            put(&mut d, k, v);
        }
        if !there {
            fs::create_dir_all(config_dir(&self.places))
                .map_err(|e| format!("Could not make Caelestia's folder: {e}"))?;
        }
        self.write_back(d, first && there)
    }

    fn state_file(&self) -> PathBuf {
        self.places.state.join("luminescent").join("caelestia.json")
    }

    /// What the patched files show now: the theme's pictures, and the glow and GIF speed.
    pub fn write_state(&self, extras: Option<&Value>, more: &StateMore) -> Result<(), String> {
        let mut d = json!({"lyrics_image": "", "lock_image": "", "lock_blur": 1.0});
        for (k, v) in clean_extras(extras) {
            d[k] = v;
        }
        d["gif_speed"] = json!(more.gif_speed);
        d["glow"] = json!(more.glow.is_some());
        if let Some((colour, strength)) = &more.glow {
            d["glow_colour"] = json!(colour.to_lowercase());
            d["glow_strength"] = json!(strength.clamp(0.0, 1.0));
        }
        for k in ["lyrics_image", "lock_image"] {
            if let Some(p) = d[k].as_str().filter(|p| !p.is_empty()) {
                let full = lum_platform::runner::expand(p);
                let full = if Path::new(&full).is_absolute() {
                    full
                } else {
                    std::env::current_dir()
                        .map(|c| c.join(&full).to_string_lossy().into_owned())
                        .unwrap_or(full)
                };
                d[k] = json!(full);
            }
        }
        let path = self.state_file();
        let fail = |e: std::io::Error| format!("Could not write {}: {e}", path.display());
        fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(fail)?;
        replace_file(&path, &pyjson::to_string(&d, Style::indented(2))).map_err(fail)
    }

    pub fn mirror(&self) -> PathBuf {
        self.places.config.join("quickshell").join("caelestia")
    }

    pub fn mirror_state(&self) -> MirrorState {
        let mirror = self.mirror();
        if mirror.symlink_metadata().is_err() {
            MirrorState::Off
        } else if mirror.join(MARK).is_file() {
            MirrorState::On
        } else {
            MirrorState::Foreign
        }
    }

    /// Builds (or rebuilds, after a Caelestia update) the mirror. The message says what was not added.
    pub fn build_mirror(&self) -> Result<String, String> {
        if cfg!(windows) || !self.system_qs.is_dir() {
            return Err(format!("Caelestia's shell files were not found in {}.", self.system_qs.display()));
        }
        let mirror = self.mirror();
        if self.mirror_state() == MirrorState::Foreign {
            return Err(format!(
                "{} already exists and is not Luminescent's (your own copy of the shell?), so it was left alone.",
                mirror.display()
            ));
        }
        let state = self.state_file();
        let mut patched: Vec<(&str, String)> = Vec::new();
        let mut done: Vec<&str> = Vec::new();
        for (part, rel, patch) in PATCHED {
            match fs::read_to_string(self.system_qs.join(rel)).ok().and_then(|t| patch(&t, &state)) {
                Some(text) => {
                    patched.push((rel, text));
                    done.push(part);
                }
                None => tracing::info!("caelestia extras: {rel} did not match, it stays as installed"),
            }
        }
        if patched.is_empty() {
            return Err(
                "This version of Caelestia's files did not match, so the extras can not be added.".to_owned()
            );
        }
        let mut tmp = mirror.as_os_str().to_owned();
        tmp.push(".lum-new");
        let tmp = PathBuf::from(tmp);
        let _ = fs::remove_dir_all(&tmp);
        self.fill_mirror(&tmp, &patched).map_err(|e| {
            let _ = fs::remove_dir_all(&tmp);
            format!("Could not build {}: {e}", mirror.display())
        })?;
        let mut left: Vec<&str> =
            PATCHED.iter().map(|(part, _, _)| *part).filter(|part| !done.contains(part)).collect();
        left.dedup();
        let names: Vec<&str> = left
            .iter()
            .map(|part| match *part {
                "lyrics" => "the picture in place of the lyrics",
                "lock" => "the lock screen picture",
                _ => "the glow",
            })
            .collect();
        Ok(if names.is_empty() {
            String::new()
        } else {
            format!("Not added (this version of Caelestia's files changed): {}", names.join(", "))
        })
    }

    fn fill_mirror(&self, tmp: &Path, patched: &[(&str, String)]) -> std::io::Result<()> {
        // real folders only on the way down to a patched file, links for everything else
        let mut dirs: BTreeSet<String> = BTreeSet::new();
        for (rel, _) in patched {
            let parts: Vec<&str> = rel.split('/').collect();
            for i in 0..parts.len() {
                dirs.insert(parts[..i].join("/"));
            }
        }
        self.fill(tmp, "", patched, &dirs)?;
        let note = format!(
            "Made by Luminescent (Caelestia extras). Links to {} plus a patched copy of:\n{}\nDelete this folder (or turn the extras off in Luminescent) to run Caelestia as installed.\n{}\n",
            self.system_qs.display(),
            patched.iter().map(|(r, _)| *r).collect::<Vec<_>>().join("\n"),
            self.made_from()
        );
        fs::write(tmp.join(MARK), note)?;
        let mirror = self.mirror();
        if self.mirror_state() == MirrorState::On {
            fs::remove_dir_all(&mirror)?;
        }
        if let Some(parent) = mirror.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(tmp, mirror)
    }

    fn fill(
        &self,
        tmp: &Path,
        rel_dir: &str,
        patched: &[(&str, String)],
        dirs: &BTreeSet<String>,
    ) -> std::io::Result<()> {
        let (dst, src) = if rel_dir.is_empty() {
            (tmp.to_path_buf(), self.system_qs.clone())
        } else {
            (tmp.join(rel_dir), self.system_qs.join(rel_dir))
        };
        fs::create_dir_all(&dst)?;
        for entry in fs::read_dir(&src)? {
            let name = entry?.file_name().to_string_lossy().into_owned();
            let rel = if rel_dir.is_empty() { name.clone() } else { format!("{rel_dir}/{name}") };
            if let Some((_, text)) = patched.iter().find(|(p, _)| *p == rel) {
                fs::write(dst.join(&name), text)?;
            } else if dirs.contains(&rel) {
                self.fill(tmp, &rel, patched, dirs)?;
            } else {
                link(&src.join(&name), &dst.join(&name))?;
            }
        }
        Ok(())
    }

    pub fn remove_mirror(&self) -> Result<(), String> {
        if self.mirror_state() != MirrorState::On {
            return Ok(());
        }
        fs::remove_dir_all(self.mirror())
            .map_err(|e| format!("Could not remove {}: {e}", self.mirror().display()))
    }

    /// A line that names the system files the mirror was made from: what is in the files we patch, and every name in
    /// the folders the mirror has as real ones. Not their times: a package keeps the time it was built at, which can
    /// be before the mirror was made although it was installed after.
    fn made_from(&self) -> String {
        // FNV-1a: the same in every build, which the standard hasher does not promise
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut add = |bytes: &[u8]| {
            for b in bytes.iter().chain(&[0]) {
                hash = (hash ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3);
            }
        };
        let mut dirs: BTreeSet<PathBuf> = BTreeSet::new();
        for (_, rel, _) in PATCHED {
            add(rel.as_bytes());
            add(&fs::read(self.system_qs.join(rel)).unwrap_or_default());
            dirs.extend(Path::new(rel).ancestors().skip(1).map(Path::to_path_buf));
        }
        for dir in dirs {
            let mut names: Vec<_> = fs::read_dir(self.system_qs.join(&dir))
                .into_iter()
                .flatten()
                .filter_map(|e| Some(e.ok()?.file_name()))
                .collect();
            names.sort();
            for name in names {
                add(dir.join(name).to_string_lossy().as_bytes());
            }
        }
        format!("Made from {hash:016x}")
    }

    /// True when Caelestia was updated since the mirror was built (a file was added or removed beside the patched
    /// ones, or a patched one changed), so it should be built again.
    pub fn mirror_outdated(&self) -> bool {
        self.mirror_state() == MirrorState::On
            && fs::read_to_string(self.mirror().join(MARK))
                .map_or(true, |note| !note.lines().any(|l| l == self.made_from()))
    }

    /// Every running Caelestia shell: quickshell instances whose config is a caelestia folder.
    pub fn shell_pids(&self) -> Vec<u32> {
        let Some(qs) = self.tools.which("qs") else { return Vec::new() };
        let Ok(out) = std::process::Command::new(qs).args(["list", "--all", "-j"]).output() else {
            return Vec::new();
        };
        let text = String::from_utf8_lossy(&out.stdout);
        let Ok(Value::Array(items)) = serde_json::from_str::<Value>(text.trim()) else { return Vec::new() };
        items
            .iter()
            .filter_map(|i| {
                let pid = u32::try_from(i.get("pid")?.as_u64()?).ok()?;
                let config = i.get("config_path").and_then(Value::as_str).unwrap_or_default();
                let folder = Path::new(config).parent().and_then(Path::file_name)?;
                (folder == "caelestia").then_some(pid)
            })
            .collect()
    }

    /// Asks every Caelestia shell to quit and waits until they have (a stuck one is ended after `wait`).
    pub fn stop_all_shells(&self, wait: Duration) {
        let Some(qs) = self.tools.which("qs") else { return };
        let mut pids = self.shell_pids();
        for pid in &pids {
            let _ = std::process::Command::new(&qs)
                .args(["kill", "--pid", &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        let end = Instant::now() + wait;
        while !pids.is_empty() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(100));
            pids.retain(|p| Path::new(&format!("/proc/{p}")).exists());
        }
        for pid in pids {
            crate::procs::terminate(pid);
        }
    }

    /// Caelestia picks up a new (or no) mirror when it starts.
    pub fn restart_shell(&self) -> Result<(), String> {
        let exe = self.tools.which("caelestia").ok_or("The caelestia command was not found.")?;
        // "caelestia shell -r" only stops the shells started from the folder "-c caelestia" points at now, and
        // the mirror changes that folder: the old shell kept running next to the new one and every gap was
        // doubled. So every caelestia shell is stopped here, whichever folder it runs from.
        self.stop_all_shells(Duration::from_secs(5));
        let cmd = [exe.to_string_lossy().into_owned(), "shell".into(), "-d".into()];
        lum_platform::runner::start_detached(&cmd)
            .map_err(|e| format!("could not start Caelestia again: {e}"))
    }

    /// Caelestia's lock screen, the one it shows after a while away.
    pub fn lock_now(&self) -> Result<(), String> {
        let exe = self.tools.which("caelestia").ok_or("The caelestia command was not found.")?;
        let cmd = [exe.to_string_lossy().into_owned(), "shell".into(), "lock".into(), "lock".into()];
        lum_platform::runner::start_detached(&cmd).map_err(|e| e.to_string())
    }
}

#[cfg(unix)]
fn link(src: &Path, dst: &Path) -> std::io::Result<()> {
    std::os::unix::fs::symlink(src, dst)
}

#[cfg(not(unix))]
fn link(_src: &Path, _dst: &Path) -> std::io::Result<()> {
    Err(std::io::Error::other("links are not made on Windows"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_border_takes_caelestias_defaults_and_scales() {
        assert_eq!(super::border(&Map::new()), (10.0, 25.0));
        let shell = obj(json!({"appearance": {"rounding": {"scale": 2.0}}, "border": {"thickness": 12}}));
        assert_eq!(super::border(&shell), (12.0, 50.0));
        let shell = obj(json!({"border": {"rounding": 8}}));
        assert_eq!(super::border(&shell).1, 8.0);
    }

    use super::*;

    fn obj(v: Value) -> Map<String, Value> {
        v.as_object().cloned().expect("an object")
    }

    #[test]
    fn only_known_keys_with_the_right_types_are_kept() {
        let got = clean(Some(&json!({
            "appearance.transparency.enabled": true,
            "appearance.transparency.base": "0.5",
            "appearance.rounding.scale": 1.23456,
            "border.thickness": 12.7,
            "appearance.font.mono.family": "  Fira Code ",
            "nope": 1
        })));
        assert_eq!(
            Value::Object(got),
            json!({"appearance.transparency.enabled": true, "appearance.rounding.scale": 1.235, "border.thickness": 12, "appearance.font.mono.family": "Fira Code"})
        );
    }

    #[test]
    fn a_theme_remembers_what_it_changed_and_the_next_puts_it_back() {
        let now = obj(json!({"appearance": {"rounding": {"scale": 1.0}}, "border": {"thickness": 10}}));
        let (changes, before) = plan_shell(
            &now,
            &obj(json!({"appearance.rounding.scale": 2.0, "lock.hideNotifs": true})),
            &Map::new(),
        );
        assert_eq!(
            Value::Object(changes),
            json!({"appearance.rounding.scale": 2.0, "lock.hideNotifs": true})
        );
        assert_eq!(
            Value::Object(before.clone()),
            json!({"appearance.rounding.scale": 1.0, "lock.hideNotifs": null})
        );

        // the next theme only wants the lock setting: rounding goes back, the setting stays
        let now = obj(json!({"appearance": {"rounding": {"scale": 2.0}}, "lock": {"hideNotifs": true}}));
        let (changes, kept) = plan_shell(&now, &obj(json!({"lock.hideNotifs": true})), &before);
        assert_eq!(Value::Object(changes), json!({"appearance.rounding.scale": 1.0}));
        assert_eq!(Value::Object(kept), json!({"lock.hideNotifs": null}));
    }

    #[test]
    fn a_bar_goes_only_where_there_is_an_edge_and_presets_are_made_of_known_keys() {
        assert_eq!(clean(Some(&json!({"bar.position": "top"}))), obj(json!({"bar.position": "top"})));
        assert!(clean(Some(&json!({"bar.position": "middle"}))).is_empty());
        for preset in PRESETS {
            let values = preset.values();
            assert_eq!(values.len(), preset.values.len(), "{}", preset.name);
            assert_eq!(clean(Some(&Value::Object(values.clone()))), values, "{}", preset.name);
        }
    }

    #[test]
    fn dropping_a_key_leaves_no_empty_group() {
        let mut d = obj(json!({"lock": {"hideNotifs": true}, "other": 1}));
        drop_key(&mut d, "lock.hideNotifs");
        assert_eq!(Value::Object(d), json!({"other": 1}));
    }
}
