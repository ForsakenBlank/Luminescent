//! The theme being edited: the fields of the General and "When it is applied" pages, and reading and writing
//! its colours and the looks of single parts.

use lum_theme::theme::RoleValue;
use lum_theme::{Gradient, Rgb, Role, Section, Theme};
use serde_json::{Map, Value, json};

use super::{MODULES, Page, ThemeEditor};
use crate::picker::Picked;

/// What the text boxes, sliders and ticks of the editor hold; they go back into the theme in `result`.
#[derive(Debug, Clone, PartialEq)]
pub struct Fields {
    pub name: String,
    pub font: String,
    pub radius: f64,
    pub glow: bool,
    pub background_image: String,
    /// 0 to 100.
    pub image_opacity: f64,
    pub icon: String,
    pub hotkey: String,
    pub wallpaper: String,
    pub profile: String,
}

impl Fields {
    pub fn of(t: &Theme) -> Fields {
        Fields {
            name: t.name().to_owned(),
            font: t.font_family().to_owned(),
            radius: t.radius() as f64,
            glow: t.glow(),
            background_image: t.background_image().to_owned(),
            image_opacity: (t.image_opacity() * 100.0).round(),
            icon: t.icon().to_owned(),
            hotkey: t.hotkey().to_owned(),
            wallpaper: t.wallpaper().to_owned(),
            profile: t.profile().to_owned(),
        }
    }

    fn put(&self, t: &mut Theme, hotkey_ok: bool) {
        let name = self.name.trim();
        if !name.is_empty() {
            t.set("name", json!(name));
        }
        t.set("font_family", json!(self.font));
        t.set("radius", json!(self.radius as i64));
        t.set("glow", json!(self.glow));
        t.set("background_image", json!(self.background_image.trim()));
        t.set("image_opacity", json!(self.image_opacity / 100.0));
        t.set("icon", json!(self.icon.trim()));
        // a key that can not be used leaves the one the theme had
        if hotkey_ok && self.hotkey.is_empty() {
            t.0.remove("hotkey");
        } else if hotkey_ok {
            t.set("hotkey", json!(self.hotkey));
        }
        t.set("wallpaper", json!(self.wallpaper.trim()));
        t.set("profile", json!(self.profile));
    }
}

pub fn picked_of(value: RoleValue) -> Picked {
    match value {
        RoleValue::Colour(c) => Picked::Colour(c),
        RoleValue::Gradient(g) => Picked::Gradient(g),
    }
}

/// What a stored colour is: `"#RRGGBB"` or a gradient object.
pub fn picked_from_value(v: &Value) -> Option<Picked> {
    match v {
        Value::String(s) => Rgb::parse_strict(s).map(Picked::Colour),
        Value::Object(_) => Gradient::clean(v).map(Picked::Gradient),
        _ => None,
    }
}

pub fn value_of(p: &Picked) -> Value {
    match p {
        Picked::Colour(c) => json!(c.hex()),
        Picked::Gradient(g) => g.to_value(),
    }
}

fn modules_mut(t: &mut Theme) -> &mut Map<String, Value> {
    let slot = t.0.entry("modules").or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    slot.as_object_mut().unwrap_or_else(|| unreachable!("it was just made an object"))
}

/// Where a desktop page keeps what it sets.
pub(super) fn parts_of(page: &str) -> &'static [&'static [&'static str]] {
    match page {
        "caelestia_colours" => &[&["caelestia", "colours"]],
        "caelestia_look" => &[&["caelestia", "shell"], &["caelestia", "extras"]],
        "glass" => &[&["glass"]],
        "borders" => &[&["borders"]],
        "terminal" => &[&["terminal"]],
        "extras" => &[&["cursor"], &["cava"], &["cmatrix"]],
        _ => &[],
    }
}

/// What a step changed, in words, for "Undo corner radius": the one thing that differs, or how many do.
pub(super) fn step_label(before: &Value, now: &Value) -> String {
    let empty = Map::new();
    let map = |v: &Value| v.as_object().cloned().unwrap_or_default();
    let (old, new) = (map(before), map(now));
    let differing = |a: &Map<String, Value>, b: &Map<String, Value>| -> Vec<String> {
        let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        keys.into_iter().filter(|k| a.get(*k) != b.get(*k)).cloned().collect()
    };
    let inner = |key: &str| {
        let of = |m: &Map<String, Value>| m.get(key).and_then(Value::as_object).unwrap_or(&empty).clone();
        differing(&of(&old), &of(&new))
    };
    let mut names: Vec<String> = Vec::new();
    for key in differing(&old, &new) {
        match key.as_str() {
            "colours" | "gradients" => {
                for role in inner(&key) {
                    names.push(Role::from_key(&role).map_or(role, |r| r.label().to_owned()));
                }
            }
            "modules" => names.extend(inner(&key).iter().map(|part| title_of(part))),
            "name" => names.push("Name".into()),
            "font_family" => names.push("Font".into()),
            "radius" => names.push("Corner radius".into()),
            "glow" => names.push("Accent glow".into()),
            "background_image" => names.push("Background image".into()),
            "image_opacity" => names.push("Image opacity".into()),
            "icon" => names.push("Card icon".into()),
            "hotkey" => names.push("Hotkey".into()),
            "wallpaper" => names.push("Wallpaper".into()),
            "profile" => names.push("Settings profile".into()),
            "style" => names.push("Style".into()),
            "nav" => names.push("Navigation bar".into()),
            "caelestia" => names.push("Caelestia".into()),
            "borders" => names.push("Window borders".into()),
            "cursor" | "cava" | "cmatrix" | "glass" | "terminal" => {
                names.push(key[..1].to_uppercase() + &key[1..]);
            }
            _ => names.push("Change".into()),
        }
    }
    // a colour with a gradient is in both lists
    names.sort();
    names.dedup();
    match names.len() {
        0 => "Change".into(),
        1 => names.remove(0),
        n => format!("{n} changes"),
    }
}

fn title_of(part: &str) -> String {
    let extra = super::EXTRA.iter().find(|e| e.0 == part).map(|e| e.1);
    let module = MODULES.iter().find(|m| m.0 == part).map(|m| m.2);
    extra.or(module).unwrap_or(part).to_owned()
}

impl ThemeEditor {
    /// The value a colour role has in the theme: its gradient, its colour or Dark's.
    pub(super) fn global(&self, role: Role) -> Picked {
        picked_of(self.t.role_value(role))
    }

    /// Sets a role to a colour or a gradient; a gradient's plain colour is its middle.
    pub(super) fn set_global(&mut self, role: Role, value: &Picked) {
        let mut gradients = self.t.gradients();
        gradients.retain(|(k, _)| k != role.key());
        match value {
            Picked::Colour(c) => {
                self.t.colours_mut().insert(role.key().to_owned(), json!(c.hex()));
            }
            Picked::Gradient(g) => {
                self.t.colours_mut().insert(role.key().to_owned(), json!(g.mid().hex()));
                gradients.push((role.key().to_owned(), g.clone()));
            }
        }
        self.t.set_gradients(&gradients);
        self.change();
    }

    /// `set_global`, noted in "Recently changed".
    pub(super) fn set_global_tracked(&mut self, role: Role, value: &Picked) {
        let before = self.global(role);
        if &before == value {
            return;
        }
        self.set_global(role, value);
        let one = |v: Value| Map::from_iter([(role.key().to_owned(), v)]);
        lum_theme::history::note_change(
            &mut self.recents,
            "lum",
            one(value_of(&before)),
            one(value_of(value)),
            role.label(),
            Map::new(),
        );
    }

    pub(super) fn section(&self, key: &str) -> Section {
        self.t.section(key).unwrap_or_default()
    }

    /// What one part of the theme gives a role of its own, if anything.
    pub(super) fn section_value(&self, key: &str, role: Role) -> Option<Picked> {
        let s = self.section(key);
        match s.gradients.iter().find(|(r, _)| *r == role) {
            Some((_, g)) => Some(Picked::Gradient(g.clone())),
            None => s.colour(role).map(Picked::Colour),
        }
    }

    pub(super) fn edit_section(&mut self, key: &str, f: impl FnOnce(&mut Section)) {
        let mut s = self.section(key);
        f(&mut s);
        let value = s.to_value();
        let modules = modules_mut(&mut self.t);
        if Section::clean(&value).is_some() {
            modules.insert(key.to_owned(), value);
        } else {
            modules.shift_remove(key);
        }
        self.change();
    }

    pub(super) fn set_section_role(&mut self, key: &str, role: Role, value: Option<&Picked>) {
        self.edit_section(key, |s| {
            s.colours.retain(|(r, _)| *r != role);
            s.gradients.retain(|(r, _)| *r != role);
            match value {
                Some(Picked::Colour(c)) => s.colours.push((role, *c)),
                Some(Picked::Gradient(g)) => s.gradients.push((role, g.clone())),
                None => {}
            }
        });
    }

    pub(super) fn set_section_accent(&mut self, key: &str, accent: Option<Rgb>) {
        self.edit_section(key, |s| s.accent = accent);
    }

    pub(super) fn set_section_radius(&mut self, key: &str, radius: Option<i64>) {
        self.edit_section(key, |s| s.radius = radius);
    }

    /// The theme gives this page or part something of its own.
    pub(super) fn is_marked(&self, page: &Page, saved: &Theme) -> bool {
        let has = |path: &[&str]| {
            let mut at = Some(Value::Object(saved.0.clone()));
            for key in path {
                at = at.and_then(|v| v.get(*key).cloned());
            }
            at.is_some_and(|v| v.as_object().is_some_and(|o| !o.is_empty()))
        };
        match page {
            Page::General | Page::Colours | Page::Applied => false,
            Page::Style => has(&["style"]),
            Page::Bar => has(&["nav"]),
            Page::Section(key) => has(&["modules", key]),
            Page::Desktop(key) => parts_of(key).iter().any(|path| has(path)),
        }
    }

    /// Takes away everything a desktop page set.
    pub(super) fn clear_desktop(&mut self, page: &str) {
        for path in parts_of(page) {
            self.edit_part(path, Map::clear);
        }
    }

    pub(super) fn clear_section(&mut self, key: &str) {
        modules_mut(&mut self.t).shift_remove(key);
        self.change();
    }

    /// Copies the look of another part, or clears this one (`None`).
    pub(super) fn copy_section(&mut self, key: &str, from: Option<&str>) {
        match from.and_then(|f| modules_mut(&mut self.t).get(f).cloned()) {
            Some(value) => {
                modules_mut(&mut self.t).insert(key.to_owned(), value);
            }
            None => {
                modules_mut(&mut self.t).shift_remove(key);
            }
        }
        self.change();
    }

    /// The theme as it would be saved now: the fields put back in and every part's look cleaned.
    /// The colours as they are being edited.
    pub fn live_palette(&self) -> crate::theme::Palette {
        crate::theme::Palette::from(&self.result().palette())
    }

    pub(super) fn result(&self) -> Theme {
        let mut t = self.t.clone();
        self.fields.put(&mut t, self.key_warning.is_empty());
        let sections: Map<String, Value> = t.sections().into_iter().map(|(k, s)| (k, s.to_value())).collect();
        t.0.insert("modules".into(), Value::Object(sections));
        let gradients = t.gradients();
        t.set_gradients(&gradients);
        super::desktop::tidy(&mut t.0);
        t
    }
}
