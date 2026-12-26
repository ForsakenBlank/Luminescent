//! Looks: everything that makes up how Luminescent and the desktop look, under one name. The theme, the bar, the page and
//! the cards, the dashboard's boxes, the animations, Hyprland's gaps and corners, and Caelestia's bar and border.
//!
//! What a look can hold is a fixed list. A look somebody shared can so never bring a command, a hotkey or a file's place.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::pyjson::{self, Style};
use crate::settings::Settings;
use crate::settings::schema::{Field, FieldType, Schema};
use crate::store::{self, Writer};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Theme,
    Bar,
    Overlay,
    Dashboard,
    Motion,
    Hyprland,
    Caelestia,
}

impl Part {
    pub const ALL: [Part; 7] = [
        Part::Theme,
        Part::Bar,
        Part::Overlay,
        Part::Dashboard,
        Part::Motion,
        Part::Hyprland,
        Part::Caelestia,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Part::Theme => "Colours, font and style (a theme)",
            Part::Bar => "Navigation bar",
            Part::Overlay => "Overlay, pages and notification cards",
            Part::Dashboard => "Dashboard boxes and toolbar",
            Part::Motion => "Animations",
            Part::Hyprland => "Hyprland: gaps, corners, blur and shadows",
            Part::Caelestia => "Caelestia: its bar, border and background",
        }
    }

    /// The settings of Luminescent that belong to it.
    pub fn settings(self) -> impl Iterator<Item = String> {
        let (section, keys): (&str, &[&str]) = match self {
            Part::Bar => ("nav", BAR),
            Part::Overlay => ("", OVERLAY),
            Part::Dashboard => ("dashboard", DASHBOARD),
            Part::Motion => ("animations", MOTION),
            Part::Theme | Part::Hyprland | Part::Caelestia => ("", &[]),
        };
        let whole =
            move |k: &&str| if section.is_empty() { (*k).to_owned() } else { format!("{section}.{k}") };
        keys.iter().map(whole).collect::<Vec<_>>().into_iter()
    }
}

const BAR: &[&str] = &[
    "edge",
    "place",
    "gap",
    "shape",
    "theme_rounding",
    "rounding",
    "shows",
    "marker",
    "motion",
    "text_size",
    "pad",
    "pad_across",
    "spacing",
    "font",
    "weight",
    "capitals",
    "letters",
    "background",
    "opacity",
    "border",
    "border_width",
    "accent_line",
    "accent_width",
    "shadow",
    "glow",
    "dividers",
    "grow",
    "island",
    "numbers",
    "hides",
];

const OVERLAY: &[&str] = &[
    "ui.text_scale",
    "ui.blur",
    "ui.panel_glass",
    "ui.overlay_dim",
    "ui.overlay_dim_apart",
    "ui.overlay_dim_other",
    "ui.overlay_open_style",
    "ui.chrome_backing",
    "ui.chrome_on_pages",
    "ui.page_size",
    "ui.page_place",
    "ui.backdrop_pattern",
    "ui.backdrop_halo",
    "ui.backdrop_tint",
    "ui.backdrop_vignette",
    "ui.settings_style",
    "ui.settings_switches",
    "ui.palette_width",
    "ui.palette_rows",
    "ui.palette_place",
    "appearance.density",
    "appearance.button_shape",
    "appearance.border_style",
    "appearance.shadow",
    "appearance.theme_style",
    "appearance.icons",
    "appearance.icon_weight",
    "appearance.sidebar_marker",
    "appearance.contrast",
    "appearance.module_looks_on_pages",
    "general.toast_position",
    "general.toast_style",
    "general.toast_width",
    "general.toast_opacity",
    "general.toast_text",
    "general.toast_icon",
];

const DASHBOARD: &[&str] = &[
    "show_icons",
    "toolbar_position",
    "toolbar_autohide",
    "box_look",
    "density",
    "header_style",
    "box_opacity",
    "show_badges",
    "show_hotkeys",
    "show_counts",
];

const MOTION: &[&str] = &[
    "enabled", "speed", "style", "hover", "overlay", "pages", "nav", "boxes", "theme", "toasts", "panels",
    "zoom", "pulses", "controls", "numbers",
];

/// Hyprland's options a look holds, and the most a number of each can be.
pub const HYPRLAND: &[(&str, f64)] = &[
    ("general:gaps_in", 100.0),
    ("general:gaps_out", 200.0),
    ("general:border_size", 20.0),
    ("decoration:rounding", 60.0),
    ("decoration:active_opacity", 1.0),
    ("decoration:inactive_opacity", 1.0),
    ("decoration:dim_inactive", 1.0),
    ("decoration:dim_strength", 1.0),
    ("decoration:blur:enabled", 1.0),
    ("decoration:blur:size", 40.0),
    ("decoration:blur:passes", 8.0),
    ("decoration:shadow:enabled", 1.0),
    ("decoration:shadow:range", 100.0),
    ("animations:enabled", 1.0),
];

/// The parts of Caelestia's shell.json a look holds. The rest has commands, places of files and habits in it.
const SHELL: [&str; 4] = ["appearance", "background", "bar", "border"];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub id: String,
    pub name: String,
    /// The whole theme, empty when the look has none.
    pub theme: Map<String, Value>,
    /// Luminescent's own settings as `nav.shape`.
    pub settings: Map<String, Value>,
    /// Hyprland's options as `general:gaps_in`.
    pub hyprland: Map<String, Value>,
    /// Caelestia's as `bar.persistent`. `None`: it was not there, which is not the same as nothing changed.
    pub caelestia: Option<Map<String, Value>>,
    /// Whatever a newer version put in.
    pub extra: Map<String, Value>,
}

fn object(v: Value) -> Map<String, Value> {
    if let Value::Object(m) = v { m } else { Map::new() }
}

/// Whether `value` is something this field could have been set to on the Settings page.
fn fits(field: &Field, value: &Value) -> bool {
    match field.kind {
        FieldType::Bool => value.is_boolean(),
        FieldType::Choice => field.choices.iter().any(|(v, _)| v == value),
        FieldType::Int | FieldType::Float => {
            value.as_f64().is_some_and(|n| (field.min..=field.max).contains(&n))
        }
        FieldType::Opacity => value.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)),
        _ => false,
    }
}

fn plain(value: &Value) -> bool {
    match value {
        Value::Bool(_) | Value::Number(_) => true,
        // a font, a mode, a colour: never a command line or a place on the disk
        Value::String(s) => s.len() <= 60 && !s.contains(['/', '\\', '$', '`', ';', '|', '&']),
        _ => false,
    }
}

/// The part of shell.json that is about looks, as `bar.persistent` with its value.
pub fn of_shell(shell: &Map<String, Value>) -> Map<String, Value> {
    fn walk(at: &str, value: &Value, out: &mut Map<String, Value>) {
        match value {
            Value::Object(m) => {
                for (k, v) in m {
                    walk(&format!("{at}.{k}"), v, out);
                }
            }
            v if shell_fits(at, v) => {
                out.insert(at.to_owned(), v.clone());
            }
            _ => {}
        }
    }
    let mut out = Map::new();
    for part in SHELL {
        if let Some(v) = shell.get(part) {
            walk(part, v, &mut out);
        }
    }
    out
}

fn shell_fits(key: &str, value: &Value) -> bool {
    let mut parts = key.split('.');
    let known = parts.next().is_some_and(|p| SHELL.contains(&p));
    let harmful = ["command", "exec", "action", "path", "file", "dir", "url", "wallpaper"];
    let harmless = !parts.any(|p| {
        let p = p.to_lowercase();
        p.is_empty() || harmful.iter().any(|h| p.contains(h))
    });
    let fine = match value {
        // the bar's entries, in their order
        Value::Array(list) => {
            list.len() <= 64
                && list.iter().all(|v| match v {
                    Value::Object(m) => {
                        m.iter().all(|(k, v)| matches!(k.as_str(), "id" | "enabled") && plain(v))
                    }
                    v => plain(v),
                })
        }
        v => plain(v),
    };
    known && harmless && fine && key.contains('.')
}

/// What has to change in shell.json so that its look is `want`: `null` takes out what `want` does not have.
pub fn shell_changes(now: &Map<String, Value>, want: &Map<String, Value>) -> Map<String, Value> {
    let now = of_shell(now);
    let mut out = Map::new();
    for key in now.keys().filter(|k| !want.contains_key(*k)) {
        out.insert(key.clone(), Value::Null);
    }
    out.extend(want.iter().filter(|(k, v)| now.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())));
    out
}

impl Look {
    /// From a file: only what a look can hold, so what is odd in it is left out and not carried along.
    pub fn read(v: &Value) -> Option<Look> {
        let mut m = v.as_object()?.clone();
        let mut take = |key: &str| m.shift_remove(key).unwrap_or_default();
        let words = |v: Value| v.as_str().unwrap_or_default().trim().chars().take(60).collect::<String>();
        let (id, name) = (words(take("id")), words(take("name")));
        let theme = object(take("theme"));
        let mut settings = object(take("settings"));
        let schema = Schema::get();
        let known: Vec<String> = Part::ALL.iter().flat_map(|p| p.settings()).collect();
        settings.retain(|k, v| known.contains(k) && schema.field(k).is_some_and(|f| fits(f, v)));
        let mut hyprland = object(take("hyprland"));
        hyprland.retain(|k, v| {
            let most = HYPRLAND.iter().find(|(key, _)| key == k).map(|(_, most)| *most);
            most.is_some_and(|most| v.is_boolean() || v.as_f64().is_some_and(|n| (0.0..=most).contains(&n)))
        });
        let caelestia = match take("caelestia") {
            Value::Object(mut m) => {
                m.retain(|k, v| shell_fits(k, v));
                Some(m)
            }
            _ => None,
        };
        let name = if name.is_empty() { "A look".to_owned() } else { name };
        Some(Look { id, name, theme, settings, hyprland, caelestia, extra: m })
    }

    pub fn write(&self) -> Value {
        let mut m = self.extra.clone();
        m.insert("id".into(), json!(self.id));
        m.insert("name".into(), json!(self.name));
        m.insert("theme".into(), json!(self.theme));
        m.insert("settings".into(), json!(self.settings));
        m.insert("hyprland".into(), json!(self.hyprland));
        m.insert("caelestia".into(), self.caelestia.as_ref().map_or(Value::Null, |c| json!(c)));
        Value::Object(m)
    }

    /// Luminescent's own settings as they are now.
    pub fn take_settings(&mut self, settings: &Settings) {
        self.settings = Part::ALL
            .iter()
            .flat_map(|p| p.settings())
            .filter_map(|key| Some((key.clone(), settings.get(&key)?.clone())))
            .collect();
    }

    /// Whether it says anything about this part.
    pub fn has(&self, part: Part) -> bool {
        match part {
            Part::Theme => !self.theme.is_empty(),
            Part::Hyprland => !self.hyprland.is_empty(),
            Part::Caelestia => self.caelestia.is_some(),
            _ => part.settings().any(|k| self.settings.contains_key(&k)),
        }
    }

    pub fn parts(&self) -> Vec<Part> {
        Part::ALL.into_iter().filter(|p| self.has(*p)).collect()
    }

    /// The settings of these parts.
    pub fn settings_of(&self, parts: &[Part]) -> Vec<(String, Value)> {
        let keys = parts.iter().flat_map(|p| p.settings());
        keys.filter_map(|k| Some((k.clone(), self.settings.get(&k)?.clone()))).collect()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LookError {
    #[error("This is not a look from Luminescent (.lumlook).")]
    NotALook,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Zip(#[from] zip::result::ZipError),
}

const LOOK: &str = "look.json";
const THEME: &str = "theme.lumtheme";
/// A theme can hold two or three pictures of 20 MB as text.
const MOST_BYTES: u64 = 120 << 20;

/// Writes a `.lumlook`: the look, and its theme as a `.lumtheme` with the pictures inside.
pub fn export(look: &Look, theme: Option<&str>, to: &Path) -> Result<(), LookError> {
    let mut doc = Look { theme: Map::new(), id: String::new(), ..look.clone() }.write();
    doc["luminescent_look"] = json!(1);
    let tmp = store::with_suffix(to, ".tmp");
    let write = || -> Result<(), LookError> {
        let mut zip = ZipWriter::new(std::fs::File::create(&tmp)?);
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file(LOOK, options)?;
        zip.write_all(pyjson::to_string(&doc, Style::indented(1)).as_bytes())?;
        if let Some(theme) = theme {
            zip.start_file(THEME, options)?;
            zip.write_all(theme.as_bytes())?;
        }
        zip.finish()?.sync_all()?;
        Ok(std::fs::rename(&tmp, to)?)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// The look in a `.lumlook` file and the text of its `.lumtheme`.
pub fn import(from: &Path) -> Result<(Look, Option<String>), LookError> {
    let mut zip = ZipArchive::new(std::fs::File::open(from)?).map_err(|_| LookError::NotALook)?;
    let mut text = |name: &str, most: u64| -> Option<String> {
        let mut out = String::new();
        zip.by_name(name).ok()?.take(most).read_to_string(&mut out).ok()?;
        Some(out)
    };
    let doc = text(LOOK, 4 << 20)
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .ok_or(LookError::NotALook)?;
    if doc.get("luminescent_look").is_none() {
        return Err(LookError::NotALook);
    }
    let mut look = Look::read(&doc).ok_or(LookError::NotALook)?;
    look.extra.shift_remove("luminescent_look");
    // the theme comes as its own file, where its pictures are checked
    look.theme.clear();
    Ok((look, text(THEME, MOST_BYTES)))
}

/// The looks you kept, and the one there was before the last change.
#[derive(Debug)]
pub struct Looks {
    file: PathBuf,
    looks: Vec<Look>,
    before: Option<Look>,
    extra: Map<String, Value>,
    writer: Writer,
}

impl Looks {
    pub fn load(file: &Path) -> Looks {
        let mut doc = object(store::load_json(file).unwrap_or_default());
        let list = doc.shift_remove("looks").unwrap_or_default();
        let looks = list.as_array().into_iter().flatten().filter_map(Look::read).collect();
        let before = doc.shift_remove("before").as_ref().and_then(Look::read);
        Looks { file: file.to_owned(), looks, before, extra: doc, writer: Writer::new("looks") }
    }

    fn save(&self) {
        let mut doc = self.extra.clone();
        doc.insert("looks".into(), self.looks.iter().map(Look::write).collect());
        doc.insert("before".into(), self.before.as_ref().map_or(Value::Null, Look::write));
        self.writer.save(&self.file, pyjson::to_string(&Value::Object(doc), Style::indented(2)));
    }

    pub fn flush(&self) {
        self.writer.flush();
    }

    pub fn all(&self) -> &[Look] {
        &self.looks
    }

    pub fn get(&self, id: &str) -> Option<&Look> {
        self.looks.iter().find(|l| l.id == id)
    }

    pub fn before(&self) -> Option<&Look> {
        self.before.as_ref()
    }

    pub fn set_before(&mut self, look: Look) {
        self.before = Some(look);
        self.save();
    }

    /// Adds it, or puts it in the place of the one with its id.
    pub fn put(&mut self, look: Look) {
        match self.looks.iter_mut().find(|l| l.id == look.id) {
            Some(old) => *old = look,
            None => self.looks.push(look),
        }
        self.save();
    }

    pub fn rename(&mut self, id: &str, name: &str) {
        if let Some(look) = self.looks.iter_mut().find(|l| l.id == id) {
            name.clone_into(&mut look.name);
            self.save();
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.looks.retain(|l| l.id != id);
        self.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_of_a_look_is_there_and_can_be_shared() {
        let schema = Schema::get();
        for key in Part::ALL.iter().flat_map(|p| p.settings()) {
            let field = schema.field(&key).unwrap_or_else(|| panic!("{key} is no setting"));
            assert!(fits(field, &field.default), "{key}: its own default does not fit");
        }
    }

    #[test]
    fn a_shared_look_brings_no_commands_and_nothing_odd() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let shell = json!({
            "appearance": {"rounding": {"scale": 1.2}, "font": {"family": {"sans": "Rubik"}}},
            "bar": {"persistent": false, "entries": [{"id": "clock", "enabled": true}], "clickCommand": "rm"},
            "general": {"apps": {"terminal": ["kitty"]}},
            "border": {"thickness": 4, "note": "/etc/passwd"},
        });
        let mut look = Look { id: "a".into(), name: "Mine".into(), ..Look::default() };
        look.settings.insert("nav.shape".into(), json!("pill"));
        look.settings.insert("nav.gap".into(), json!(9000));
        look.settings.insert("ui.wallpaper_command".into(), json!("rm -rf"));
        look.settings.insert("ui.overlay_hotkey".into(), json!("a"));
        look.hyprland.insert("general:gaps_in".into(), json!(4));
        look.hyprland.insert("exec".into(), json!(1));
        look.caelestia = Some(of_shell(shell.as_object().expect("an object")));
        look.caelestia.as_mut().expect("there").insert("general.apps".into(), json!("x"));
        look.extra.insert("newer".into(), json!({"a": 1}));
        look.theme.insert("name".into(), json!("T"));

        let file = dir.path().join("x.lumlook");
        export(&look, Some("{\"theme\": 1}"), &file).expect("written");
        let (back, theme) = import(&file).expect("read");
        assert_eq!(theme.as_deref(), Some("{\"theme\": 1}"));
        assert_eq!((back.name.as_str(), back.id.as_str()), ("Mine", ""));
        assert_eq!(back.settings.keys().collect::<Vec<_>>(), ["nav.shape"]);
        assert_eq!(back.hyprland.keys().collect::<Vec<_>>(), ["general:gaps_in"]);
        let mut keys: Vec<_> = back.caelestia.as_ref().expect("there").keys().cloned().collect();
        keys.sort();
        let want = [
            "appearance.font.family.sans",
            "appearance.rounding.scale",
            "bar.entries",
            "bar.persistent",
            "border.thickness",
        ];
        assert_eq!(keys, want);
        assert_eq!(back.extra["newer"]["a"], 1, "what a newer version added stays");
        assert_eq!(back.parts(), [Part::Bar, Part::Hyprland, Part::Caelestia]);

        std::fs::write(&file, "no zip").expect("written");
        assert!(matches!(import(&file), Err(LookError::NotALook)));
    }

    #[test]
    fn caelestia_goes_back_to_exactly_what_it_was() {
        let map = |v: Value| object(v);
        let now =
            map(json!({"bar": {"persistent": false, "sizes": {"innerWidth": 50}}, "launcher": {"a": 1}}));
        let want = map(json!({"bar.persistent": true}));
        let changes = shell_changes(&now, &want);
        assert_eq!(changes, map(json!({"bar.sizes.innerWidth": null, "bar.persistent": true})));
        assert!(shell_changes(&now, &of_shell(&now)).is_empty());
    }

    #[test]
    fn looks_are_kept_with_the_one_before() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let file = dir.path().join("looks.json");
        let mut looks = Looks::load(&file);
        looks.put(Look { id: "a".into(), name: "One".into(), ..Look::default() });
        looks.put(Look { id: "b".into(), name: "Two".into(), ..Look::default() });
        looks.rename("a", "First");
        looks.remove("b");
        looks.set_before(Look { name: "Was".into(), ..Look::default() });
        looks.flush();
        let again = Looks::load(&file);
        assert_eq!(again.all().iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["First"]);
        assert_eq!(again.before().map(|l| l.name.as_str()), Some("Was"));
    }
}
