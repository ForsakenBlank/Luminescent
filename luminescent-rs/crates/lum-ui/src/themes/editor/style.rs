//! The Style page: the shapes, lines, shadow, pattern and motion the theme brings. What is not set here stays as it is
//! without a style, and is not written into the theme.

use egui::Ui;
use lum_theme::style::{CARDS, DOTS, Style, presets};
use serde_json::{Map, Value, json};

use super::ThemeEditor;
use super::pages::{card, head, slider_row};
use crate::text::label;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, Checkbox, segmented};

/// Puts `value` at `path` in the style, or takes it out when it is what a theme without a style has.
fn put(style: &mut Map<String, Value>, path: &[&str], value: Value, usual: bool) {
    let [key, rest @ ..] = path else { return };
    if rest.is_empty() {
        if usual {
            style.shift_remove(*key);
        } else {
            style.insert((*key).to_owned(), value);
        }
        return;
    }
    let slot = style.entry(*key).or_insert_with(|| json!({}));
    if !slot.is_object() {
        *slot = json!({});
    }
    if let Some(inner) = slot.as_object_mut() {
        put(inner, rest, value, usual);
        if inner.is_empty() {
            style.shift_remove(*key);
        }
    }
}

const TOASTS: [(&str, &str); 6] = [
    ("", "As in Settings"),
    ("glow", "Glow"),
    ("stripe", "Stripe"),
    ("top", "Top line"),
    ("outline", "Outline"),
    ("none", "Plain"),
];
const MOTIONS: [(&str, &str); 4] =
    [("", "As in Settings"), ("smooth", "Smooth"), ("caelestia", "Caelestia"), ("snappy", "Snappy")];
const SPEEDS: [(&str, &str); 4] =
    [("", "As in Settings"), ("fast", "Fast"), ("normal", "Normal"), ("relaxed", "Relaxed")];

impl ThemeEditor {
    fn set_style(&mut self, path: &[&str], value: Value, usual: bool) {
        self.edit_part(&["style"], |d| put(d, path, value, usual));
        if self.part(&["style"]).is_empty() {
            self.t.0.shift_remove("style");
        }
    }

    pub(super) fn style_page(&mut self, ui: &mut Ui) {
        head(
            ui,
            "Style",
            "Corners, lines, shadows and motion. Settings → Appearance can stop themes from changing these.",
        );
        let now = Style::from_value(self.t.0.get("style"));
        let usual = Style::default();
        let small = |ui: &mut Ui, text: &str| ui.add(label(text).px(12.5));

        card(ui, "START FROM", "Each sets everything on this page and the corner radius.", |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, radius, style) in presets() {
                    let on = Style::from_value(Some(&style)) == now && self.fields.radius as i64 == radius;
                    if ui.add(Button::new(name).checked(on)).clicked() {
                        self.fields.radius = radius as f64;
                        match style.as_object().filter(|s| !s.is_empty()) {
                            Some(s) => self.t.set("style", Value::Object(s.clone())),
                            None => {
                                self.t.0.shift_remove("style");
                            }
                        }
                        self.change();
                    }
                }
            });
        });

        card(ui, "CORNERS", "", |ui| {
            let radii = [
                ("control_radius", "Buttons, boxes and rows", now.control_radius, 10.0),
                ("pill_radius", "Pills, switches and chips", now.pill_radius, 14.0),
            ];
            for (key, name, set, start) in radii {
                let mut own = set.is_some();
                if ui.add(Checkbox::new(&mut own, format!("{name}: a radius of their own"))).changed() {
                    self.set_style(&[key], json!(start), !own);
                }
                if let Some(r) = set {
                    let mut value = f64::from(r);
                    if slider_row(ui, &mut value, 0.0, 30.0, "px", name) {
                        self.set_style(&[key], json!(value), false);
                    }
                }
            }
        });

        card(ui, "LINES AND CARDS", "", |ui| {
            small(ui, "Line thickness");
            let mut width = f64::from(now.border_width);
            if slider_row(ui, &mut width, 0.0, 3.0, "px", "Line thickness") {
                self.set_style(&["border_width"], json!(width), width as f32 == usual.border_width);
            }
            small(ui, "Cards");
            let at = CARDS.iter().position(|(_, c)| *c == now.card).unwrap_or(0);
            if let Some(n) = segmented(ui, &["Fill and line", "Only a fill", "Only a line"], at) {
                self.set_style(&["card"], json!(CARDS[n].0), n == 0);
            }
        });

        card(ui, "SHADOW UNDER MENUS", "", |ui| {
            let opacity = now.shadow_opacity.unwrap_or(0.43);
            let rows = [
                ("opacity", "Darkness", f64::from(opacity) * 100.0, 100.0, "%"),
                ("blur", "Softness", f64::from(now.shadow_blur), 80.0, "px"),
                ("offset", "How far down", f64::from(now.shadow_offset), 40.0, "px"),
            ];
            for (key, name, mut value, most, unit) in rows {
                small(ui, name);
                if slider_row(ui, &mut value, 0.0, most, unit, name) {
                    let value = if key == "opacity" { value / 100.0 } else { value };
                    self.set_style(&["shadow", key], json!(value), false);
                }
            }
        });

        card(ui, "GLOW AND PATTERN", "", |ui| {
            small(ui, "Strength of the glow");
            let mut glow = f64::from(now.glow_strength * 100.0).round();
            if slider_row(ui, &mut glow, 0.0, 200.0, "%", "Strength of the glow") {
                self.set_style(&["glow_strength"], json!(glow / 100.0), glow == 100.0);
            }
            small(ui, "Pattern behind the overlay");
            let at = DOTS.iter().position(|(_, d)| *d == now.dots).unwrap_or(0);
            if let Some(n) = segmented(ui, &["Dots", "None", "Lines", "Crosses"], at) {
                self.set_style(&["dots", "style"], json!(DOTS[n].0), n == 0);
            }
            small(ui, "Distance");
            let mut step = f64::from(now.dot_step);
            if slider_row(ui, &mut step, 8.0, 80.0, "px", "Distance of the pattern") {
                self.set_style(&["dots", "step"], json!(step), step as f32 == usual.dot_step);
            }
            small(ui, "How strong it is");
            let mut strong = f64::from(now.dot_opacity * 100.0).round();
            if slider_row(ui, &mut strong, 0.0, 400.0, "%", "Strength of the pattern") {
                self.set_style(&["dots", "opacity"], json!(strong / 100.0), strong == 100.0);
            }
        });

        card(ui, "MOTION, CODE AND NOTIFICATIONS", "", |ui| {
            for (key, name, set, choices) in [
                ("style", "Animations", &now.motion_style, &MOTIONS),
                ("speed", "Their speed", &now.motion_speed, &SPEEDS),
            ] {
                small(ui, name);
                let at = choices.iter().position(|(k, _)| k == set).unwrap_or(0);
                let names: Vec<&str> = choices.iter().map(|(_, n)| *n).collect();
                if let Some(n) = segmented(ui, &names, at) {
                    self.set_style(&["motion", key], json!(choices[n].0), n == 0);
                }
            }
            small(ui, "Font for hotkeys, numbers and code");
            let mut font = now.mono_font.clone();
            let width = ui.available_width().min(320.0);
            let picked =
                crate::widgets::FontPicker::new(egui::Id::unique("lum-theme-mono-picker"), &mut font)
                    .width(width)
                    .name("Font for code")
                    .show(ui);
            if picked.changed() {
                let usual = font.is_empty() || font.starts_with("Geist");
                self.set_style(&["mono_font"], json!(font), usual);
            }
            small(ui, "Notification cards");
            let at = TOASTS.iter().position(|(k, _)| *k == now.toast_style).unwrap_or(0);
            if let Some(n) = segmented(ui, &TOASTS.map(|(_, name)| name), at) {
                self.set_style(&["toast_style"], json!(TOASTS[n].0), n == 0);
            }
        });
        let tokens = Tokens::of(ui.ctx());
        ui.add(
            label("Nothing here is needed: a theme is complete with its colours.")
                .px(11.0)
                .colour(tokens.tone(Tone::Help)),
        );
    }
}
