//! The editor's pages for the desktop around Luminescent (`ui/theme_extras.py` and the Caelestia page of
//! `ui/colour_tools.py`): Caelestia's colours and look, glass, window borders, the terminal, and the cursor,
//! cava, cmatrix and the GIF speed. Everything is per theme and optional: a setting the theme leaves alone stays
//! as it is, or goes back to what it was before another theme changed it.
//!
//! ```text
//! theme["caelestia"]["colours"] {Caelestia colour: "#RRGGBB"}
//! theme["caelestia"]["shell"]   {dotted shell.json key: value}
//! theme["caelestia"]["extras"]  {"lyrics_image", "lock_image", "lock_blur", "glow", "glow_strength"}
//! theme["glass"]                {"active", "inactive", "blur_size", "blur_passes", "luminescent", "parts", "amount"}
//! theme["borders"]              {"active", "active2", "angle", "inactive"}
//! theme["terminal"]             {"colours", "opacity", "logo", "logo_*", "narrow", "greeting"}
//! theme["cursor"]               {"theme", "size", "colour"}
//! theme["cava"]                 {"on", "steps", "background"}
//! theme["cmatrix"]              {"colour"}
//! theme["gif_speed"]            0 to 4
//! ```

use egui::{Align, Layout, Ui, vec2};
use serde_json::{Map, Value, json};

use super::ThemeEditor;
use crate::text::Text;
use crate::text::label;
use crate::theme::Tone;
use crate::themes::page::{FileAsk, FileJob};
use crate::widgets::{Combo, IconButton, IconShape, Slider, SpinBox, Switch, TextInput, tip};

mod borders;
mod cael;
mod look;
mod more;
pub mod preview;
pub mod table;
mod term;

pub(super) const PICTURES: [&str; 7] = ["png", "jpg", "jpeg", "webp", "gif", "svg", "bmp"];

/// A JSON object inside the theme, made when it is missing or not an object (`_sub`).
pub(super) fn sub_mut<'a>(m: &'a mut Map<String, Value>, path: &[&str]) -> &'a mut Map<String, Value> {
    let mut d = m;
    for key in path {
        let slot = d.entry(*key).or_insert_with(|| json!({}));
        if !slot.is_object() {
            *slot = json!({});
        }
        d = slot.as_object_mut().unwrap_or_else(|| unreachable!("it was just made an object"));
    }
    d
}

pub(super) fn sub<'a>(m: &'a Map<String, Value>, path: &[&str]) -> Option<&'a Map<String, Value>> {
    let mut d = m;
    for key in path {
        d = d.get(*key)?.as_object()?;
    }
    Some(d)
}

/// Empty groups out of a theme before it is saved, so a theme that sets nothing carries nothing (`tidy`).
pub fn tidy(t: &mut Map<String, Value>) {
    if t.get("status").is_some_and(is_empty) {
        t.shift_remove("status");
    }
    if let Some(c) = t.get_mut("caelestia").and_then(Value::as_object_mut) {
        for k in ["shell", "extras", "colours"] {
            if c.get(k).is_some_and(is_empty) {
                c.shift_remove(k);
            }
        }
        if c.is_empty() {
            t.shift_remove("caelestia");
        }
    }
    if let Some(term) = t.get_mut("terminal").and_then(Value::as_object_mut) {
        if term.get("colours").is_some_and(is_empty) {
            term.shift_remove("colours");
        }
        if term.get("logo").is_none_or(is_empty) {
            for k in
                ["logo", "logo_width", "logo_height", "logo_padding", "logo_padding_top", "logo_position"]
            {
                term.shift_remove(k);
            }
        }
        let greeting_on =
            term.get("greeting").and_then(|g| g.get("on")).and_then(Value::as_bool).unwrap_or(false);
        if term.get("greeting").is_some_and(Value::is_object) && !greeting_on {
            term.shift_remove("greeting");
        }
        if !term.contains_key("greeting") && !term.contains_key("logo") {
            term.shift_remove("narrow");
        }
        if term.is_empty() {
            t.shift_remove("terminal");
        }
    }
    for key in ["glass", "borders", "cursor", "cava", "cmatrix"] {
        if t.get(key).is_some_and(|v| v.as_object().is_some_and(Map::is_empty)) {
            t.shift_remove(key);
        }
    }
    if let Some(b) = t.get_mut("borders").and_then(Value::as_object_mut)
        && b.get("active2").is_none_or(is_empty)
    {
        b.shift_remove("angle");
    }
}

/// Python's falsy for what a theme holds: null, false, 0, "", [] and {}.
fn is_empty(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::Bool(b) => !b,
        Value::Number(n) => n.as_f64() == Some(0.0),
        Value::String(s) => s.is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Object(o) => o.is_empty(),
    }
}

/// What an optional setting is (`SetRow` kinds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Bool,
    Real {
        lo: f64,
        hi: f64,
        step: f64,
    },
    /// 0 to 1, shown as a percentage; `lo` is the least it may be.
    Percent {
        lo: f64,
    },
    Int {
        lo: i64,
        hi: i64,
    },
    Font,
    Image,
    Choice(&'static [(&'static str, &'static str)]),
}

impl From<lum_desktop::caelestia::look::Kind> for Kind {
    fn from(k: lum_desktop::caelestia::look::Kind) -> Kind {
        use lum_desktop::caelestia::look::Kind as K;
        match k {
            K::Bool => Kind::Bool,
            K::Real { lo, hi, step } => Kind::Real { lo, hi, step },
            K::Int { lo, hi } => Kind::Int { lo, hi },
            K::Font => Kind::Font,
            K::Image => Kind::Image,
            K::Choice(words) => Kind::Choice(words),
        }
    }
}

fn number(v: Option<&Value>) -> Option<f64> {
    v.and_then(|v| v.as_f64().or_else(|| v.as_bool().map(f64::from)))
}

/// What a row the theme leaves alone shows: what is set now, or what is used while nothing is.
#[derive(Clone, Copy, Default)]
pub(super) struct Current<'a> {
    pub value: Option<&'a Value>,
    pub is_default: bool,
}

impl<'a> From<Option<&'a Value>> for Current<'a> {
    fn from(value: Option<&'a Value>) -> Current<'a> {
        Current { value, is_default: false }
    }
}

/// One optional setting. While the theme leaves it alone the control is faint and shows what is there now; using
/// it, or the pin, has the theme set it, and ↺ lets go of it again. Gives back the new value when it changed,
/// `Null` when the theme lets go. An image's Browse… goes into `asks` as the file job `desktop:<field>`.
#[allow(clippy::too_many_arguments)]
pub(super) fn set_row<'c>(
    ui: &mut Ui,
    text: &str,
    kind: Kind,
    value: Option<&Value>,
    current: impl Into<Current<'c>>,
    hint: &str,
    field: &str,
    asks: &mut Vec<FileAsk>,
) -> Option<Value> {
    let current: Current<'c> = current.into();
    let set = value.is_some_and(|v| !v.is_null());
    let shown = if set { value } else { current.value };
    let mut out: Option<Value> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let control_width = match kind {
            Kind::Bool => 40.0,
            Kind::Real { .. } | Kind::Percent { .. } => 230.0,
            Kind::Int { .. } => 110.0,
            Kind::Font => 240.0,
            Kind::Choice(_) => 160.0,
            Kind::Image => (ui.available_width() * 0.5).clamp(180.0, 340.0),
        };
        let room = (ui.available_width() - control_width - 48.0).max(110.0);
        ui.allocate_ui_with_layout(vec2(room, 28.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_width(room);
            ui.spacing_mut().item_spacing.x = 6.0;
            let tone = if set { Tone::Primary } else { Tone::Secondary };
            let words = Text::new(text).px(13.0).tone(tone).sense(egui::Sense::hover());
            let response = ui.add(words);
            if !hint.is_empty() {
                tip(response, hint);
            }
            if !set && ui.available_width() > 50.0 {
                let says = if current.is_default { "default" } else { "as it is" };
                ui.add(crate::text::hint(says).px(10.5));
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (icon, about) = if set {
                (IconShape::Undo, format!("Let the theme leave “{text}” alone"))
            } else {
                (IconShape::Pin, format!("Have the theme set “{text}” to what it is now"))
            };
            if ui.add(IconButton::shape(icon).size(24.0).ghost().tooltip(about)).clicked() {
                out = Some(if set { Value::Null } else { start_value(kind, shown) });
            }
            ui.scope(|ui| {
                if !set {
                    ui.multiply_opacity(0.55);
                }
                if let Some(v) = control(ui, text, kind, shown, field, asks) {
                    out = Some(v);
                }
            });
        });
    });
    out
}

/// What pinning a row sets: what is there now, kept in range.
fn start_value(kind: Kind, shown: Option<&Value>) -> Value {
    match kind {
        Kind::Bool => json!(shown.and_then(Value::as_bool).unwrap_or(false)),
        Kind::Real { lo, hi, .. } => json!(round3(number(shown).unwrap_or(lo).clamp(lo, hi))),
        Kind::Percent { lo } => json!(round3(number(shown).unwrap_or(1.0).clamp(lo, 1.0))),
        Kind::Int { lo, hi } => json!((number(shown).unwrap_or(lo as f64) as i64).clamp(lo, hi)),
        Kind::Choice(words) => {
            let known = shown.and_then(Value::as_str).filter(|s| words.iter().any(|(w, _)| w == s));
            json!(known.or(words.first().map(|(w, _)| *w)).unwrap_or_default())
        }
        Kind::Font | Kind::Image => match shown.and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(s) => json!(s),
            // an empty picture or font is no setting at all, so the row stays ticked with a blank to fill
            None => json!(""),
        },
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn control(
    ui: &mut Ui,
    name: &str,
    kind: Kind,
    shown: Option<&Value>,
    field: &str,
    asks: &mut Vec<FileAsk>,
) -> Option<Value> {
    match kind {
        Kind::Bool => {
            let mut v = shown.and_then(Value::as_bool).unwrap_or(false);
            ui.add(Switch::new(&mut v, "").name(name)).changed().then(|| json!(v))
        }
        Kind::Real { lo, hi, step } => {
            let mut v = number(shown).unwrap_or(lo).clamp(lo, hi);
            let text = if step >= 1.0 { format!("{v:.0}") } else { trim_number(v) };
            ui.add(crate::text::mono(text).px(11.5).tone(Tone::Secondary));
            let moved = ui.add(Slider::new(&mut v, lo..=hi).step(step).width(170.0).name(name)).changed();
            moved.then(|| json!(round3(v)))
        }
        Kind::Percent { lo } => {
            let mut v = number(shown).unwrap_or(1.0).clamp(0.0, 1.0) * 100.0;
            ui.add(crate::text::mono(format!("{} %", v.round() as i64)).px(11.5).tone(Tone::Secondary));
            let moved = ui.add(Slider::new(&mut v, 0.0..=100.0).step(1.0).width(170.0).name(name)).changed();
            moved.then(|| json!(round3((v / 100.0).max(lo))))
        }
        Kind::Int { lo, hi } => {
            let mut v = number(shown).unwrap_or(lo as f64).clamp(lo as f64, hi as f64);
            let changed =
                ui.add(SpinBox::new(&mut v, lo as f64..=hi as f64).width(96.0).name(name)).changed();
            changed.then(|| json!(v as i64))
        }
        Kind::Font => {
            let mut text = shown.and_then(Value::as_str).unwrap_or_default().to_owned();
            let mono = name.to_lowercase().contains("mono");
            let picker =
                crate::widgets::FontPicker::new(egui::Id::unique(("lum-cael-font", name)), &mut text)
                    .mono(mono)
                    .width(240.0)
                    .name(name);
            let changed = picker.show(ui).changed();
            changed.then(|| json!(text.trim()))
        }
        Kind::Choice(words) => {
            let now = shown.and_then(Value::as_str).unwrap_or_default();
            let mut index = words.iter().position(|(w, _)| *w == now).unwrap_or(0);
            let labels: Vec<&str> = words.iter().map(|(_, label)| *label).collect();
            let combo = Combo::new(egui::Id::unique(("lum-cael-choice", field)), &mut index, &labels);
            let changed = ui.add(combo.width(160.0)).changed();
            changed.then(|| json!(words[index].0))
        }
        Kind::Image => {
            let mut text = shown.and_then(Value::as_str).unwrap_or_default().to_owned();
            let mut out = None;
            if ui.add(crate::widgets::Button::new("Browse…")).clicked() {
                let request = lum_platform::dialogs::Request::new("Choose a picture")
                    .folder(Some(lum_core::paths::user_home()))
                    .filter("Pictures and GIFs", &PICTURES);
                asks.push(FileAsk { job: FileJob::Browse(format!("desktop:{field}")), save: false, request });
            }
            let width = (ui.available_width()).max(120.0);
            if ui.add(TextInput::new(&mut text).hint("A picture or GIF").width(width).name(name)).changed() {
                out = Some(json!(text.trim()));
            }
            out
        }
    }
}

/// 0.25 as "0.25", 2.0 as "2".
fn trim_number(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A setting in a theme sub-object: `value` `Null` takes it out.
pub(super) fn put(d: &mut Map<String, Value>, key: &str, value: Value) {
    if value.is_null() {
        d.shift_remove(key);
    } else {
        d.insert(key.to_owned(), value);
    }
}

/// A plain line of text in a card.
pub(super) fn note(ui: &mut Ui, text: &str) {
    ui.add(crate::text::hint(text).px(11.0).wrap());
}

pub(super) fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(4.0);
    ui.add(crate::text::caps(text).px(10.5).semibold().spacing(0.14).tone(Tone::Muted));
}

pub(super) fn row_label(ui: &mut Ui, text: &str) {
    ui.add(label(text).px(12.0));
}

impl ThemeEditor {
    /// The middle column of a desktop page.
    pub(super) fn desktop_page(
        &mut self,
        ui: &mut Ui,
        key: &str,
        store: &mut lum_theme::ThemeStore,
        picker: &mut crate::picker::ColourDialog,
        env: &crate::themes::Env<'_>,
        out: &mut super::EditorOut,
    ) {
        match key {
            "caelestia_colours" => self.caelestia_colours(ui, store, picker, env, out),
            "caelestia_look" => self.caelestia_look(ui, env, out),
            "glass" => self.glass(ui, env, out),
            "borders" => self.borders(ui, picker, env),
            "terminal" => self.terminal(ui, picker, env, out),
            _ => self.more(ui, picker, env, out),
        }
    }

    /// The theme's object at `path`, for reading.
    pub(super) fn part(&self, path: &[&str]) -> Map<String, Value> {
        sub(&self.t.0, path).cloned().unwrap_or_default()
    }

    /// Changes the theme's object at `path` and notes the change.
    pub(super) fn edit_part(&mut self, path: &[&str], f: impl FnOnce(&mut Map<String, Value>)) {
        f(sub_mut(&mut self.t.0, path));
        self.change();
    }

    /// A file dialog for a desktop page came back: `field` is the JSON path, slashes between the parts (shell.json
    /// keys have dots of their own).
    pub(super) fn desktop_file(&mut self, field: &str, path: &std::path::Path) {
        let parts: Vec<&str> = field.split('/').collect();
        let Some((key, object)) = parts.split_last() else { return };
        let text = path.to_string_lossy().into_owned();
        let key = (*key).to_owned();
        self.edit_part(object, |d| {
            d.insert(key.clone(), json!(text));
            // a new start-up picture starts at the width fastfetch is happy with
            if key == "logo" && !d.contains_key("logo_width") {
                d.insert("logo_width".into(), json!(30));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tidy_drops_what_sets_nothing() {
        let mut t = json!({
            "caelestia": {"shell": {}, "colours": {}, "extras": {"lock_image": "/a.png"}},
            "terminal": {"colours": {}, "logo": "", "logo_width": 30, "greeting": {"on": false, "text": "hi"},
                         "narrow": {"below": 90}},
            "glass": {},
            "borders": {"active": "#FF0000", "angle": 45},
            "cursor": {},
        })
        .as_object()
        .cloned()
        .expect("an object");
        tidy(&mut t);
        assert_eq!(
            Value::Object(t),
            json!({"caelestia": {"extras": {"lock_image": "/a.png"}}, "borders": {"active": "#FF0000"}})
        );
    }

    #[test]
    fn a_part_is_made_when_it_is_missing() {
        let mut t = Map::new();
        sub_mut(&mut t, &["caelestia", "shell"]).insert("a".into(), json!(1));
        assert_eq!(sub(&t, &["caelestia", "shell"]).and_then(|d| d.get("a")), Some(&json!(1)));
        assert!(sub(&t, &["terminal"]).is_none());
    }
}
