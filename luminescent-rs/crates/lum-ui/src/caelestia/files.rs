//! The Shell files tab: everything in `~/.config/caelestia`. A `.json` file opens as a form (switches, numbers,
//! text, colours with a swatch), anything else as plain text. Save keeps a copy of the old file in
//! `data/caelestia-backups` first; Caelestia reloads its config by itself when the file changes.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use egui::{Color32, Id, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};
use lum_core::pyjson::{self, Style};
use lum_desktop::Places;
use lum_desktop::caelestia::{backup, config_dir, config_files, nice, scheme::is_colour};
use serde_json::{Map, Value, json};

use super::muted;
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, Checkbox, SpinBox, TextArea, TextInput, card};
use crate::{Request, Services};

#[derive(Default)]
pub struct Files {
    list: Vec<PathBuf>,
    path: Option<PathBuf>,
    raw: String,
    data: Option<Value>,
    text: String,
    as_text: bool,
    dirty: bool,
    status: String,
    search: String,
    /// What is being typed into a field whose text is not its value yet (a list as JSON, a colour).
    typing: HashMap<String, String>,
    /// A file was picked while there are unsaved changes: ask first.
    discard_for: Option<PathBuf>,
    /// The old text of a `.json` file shown as text can still be put back as a form.
    text_valid: bool,
}

impl Files {
    pub fn reload(&mut self, places: &Places) {
        self.list = config_files(places);
        if self.list.is_empty() {
            self.path = None;
            return;
        }
        let keep = self.path.clone().filter(|p| self.list.contains(p));
        let next = keep.unwrap_or_else(|| self.list[0].clone());
        self.load(&next);
    }

    fn load(&mut self, path: &Path) {
        self.path = Some(path.to_path_buf());
        self.status.clear();
        self.raw = fs::read_to_string(path).unwrap_or_else(|e| {
            self.status = format!("Could not read it: {e}");
            String::new()
        });
        self.data = None;
        if path.extension().is_some_and(|e| e == "json") {
            let text = if self.raw.trim().is_empty() { "{}" } else { &self.raw };
            match serde_json::from_str::<Value>(text) {
                Ok(v) => self.data = Some(v),
                Err(e) => self.status = format!("Not valid JSON ({e}); showing it as text."),
            }
        }
        self.text = match &self.data {
            Some(v) => pyjson::to_string(v, Style::indented(4)),
            None => self.raw.clone(),
        };
        self.text_valid = true;
        self.typing.clear();
        self.dirty = false;
    }

    fn save(&mut self, places: &Places, services: &Services) {
        let Some(path) = self.path.clone() else { return };
        let is_json = path.extension().is_some_and(|e| e == "json");
        let as_form = self.data.is_some() && !self.as_text;
        let text = if as_form {
            pyjson::to_string(self.data.as_ref().unwrap_or(&Value::Null), Style::indented(4)) + "\n"
        } else {
            if is_json {
                match serde_json::from_str::<Value>(&self.text) {
                    Ok(v) => self.data = Some(v),
                    Err(e) => {
                        self.status = format!("That is not valid JSON, so it was not saved: {e}");
                        return;
                    }
                }
            }
            self.text.clone()
        };
        if let Err(e) = backup(places, &path).and_then(|_| fs::write(&path, &text)) {
            self.status = format!("Could not save it: {e}");
            return;
        }
        self.dirty = false;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.status = format!("{name} · saved. Caelestia picks up changes by itself.");
        services.send(Request::Notify {
            title: "Caelestia".into(),
            text: format!("Saved {name} (the old one is in data/caelestia-backups)"),
            ms: 3000,
        });
    }

    fn new_shell_json(&mut self, places: &Places) {
        let path = config_dir(places).join("shell.json");
        if !path.exists() {
            let made = fs::create_dir_all(config_dir(places)).and_then(|()| fs::write(&path, "{}\n"));
            if let Err(e) = made {
                self.status = format!("Could not make shell.json: {e}");
                return;
            }
        }
        self.path = Some(path);
        self.reload(places);
    }

    pub fn show(&mut self, ui: &mut Ui, places: &Places, services: &Services, tokens: &Tokens) {
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.allocate_ui(vec2(220.0, height), |ui| self.left(ui, places));
            ui.add_space(10.0);
            let width = ui.available_width();
            ui.allocate_ui(vec2(width, height), |ui| self.right(ui, places, services, tokens));
        });
    }

    fn left(&mut self, ui: &mut Ui, places: &Places) {
        ui.vertical(|ui| {
            ui.set_width(220.0);
            let room = (ui.available_height() - 80.0).max(60.0);
            ScrollArea::vertical().id_salt("caelestia-files").max_height(room).show(ui, |ui| {
                let root = config_dir(places);
                for p in self.list.clone() {
                    let shown = p.strip_prefix(&root).unwrap_or(&p).to_string_lossy().into_owned();
                    let selected = self.path.as_ref() == Some(&p);
                    let response = crate::widgets::row(ui, selected, |ui| {
                        ui.add(Text::new(shown).px(12.5).elide());
                    });
                    if response.response.clicked() && !selected {
                        if self.dirty {
                            self.discard_for = Some(p);
                        } else {
                            self.load(&p);
                        }
                    }
                }
            });
            ui.add_space(6.0);
            let new = ui.add(Button::ghost("New shell.json"));
            crate::widgets::tip(new.clone(), "Caelestia uses its defaults until you have one");
            if new.clicked() {
                self.new_shell_json(places);
            }
            if ui.add(Button::ghost("Open the folder")).clicked() {
                let dir = config_dir(places);
                if let Err(e) = fs::create_dir_all(&dir) {
                    self.status = format!("Could not make {}: {e}", dir.display());
                } else {
                    if let Err(e) = lum_platform::runner::open_path(&dir.to_string_lossy()) {
                        self.status = e;
                    }
                }
            }
        });
    }

    fn right(&mut self, ui: &mut Ui, places: &Places, services: &Services, tokens: &Tokens) {
        if self.list.is_empty() {
            let dir = config_dir(places);
            ui.add_space(40.0);
            muted(
                ui,
                &format!(
                    "No Caelestia config found in {}.\n\nCaelestia uses its built-in defaults until there is a shell.json. Press New shell.json to start one.",
                    dir.display()
                ),
                13.0,
            );
            return;
        }
        if let Some(wanted) = self.discard_for.clone() {
            ui.horizontal(|ui| {
                ui.add(Text::new("Throw away your unsaved changes?").px(12.5));
                if ui.add(Button::danger("Throw away")).clicked() {
                    self.discard_for = None;
                    self.load(&wanted);
                }
                if ui.add(Button::ghost("Keep editing")).clicked() {
                    self.discard_for = None;
                }
            });
        }
        let form = self.data.is_some() && !self.as_text;
        ui.horizontal(|ui| {
            ui.add_enabled_ui(form, |ui| {
                ui.add(
                    TextInput::new(&mut self.search)
                        .search()
                        .hint("Find a setting…")
                        .width(260.0)
                        .name("Find a setting"),
                );
            });
            let mut as_text = self.as_text;
            if ui.add(Button::ghost("Edit as text").checked(as_text)).clicked() {
                as_text = !as_text;
            }
            if as_text != self.as_text {
                self.switch_view(as_text);
            }
            if ui.add(Button::primary("Save")).clicked() {
                self.save(places, services);
            }
        });
        ui.add_space(6.0);
        let room = (ui.available_height() - 24.0).max(60.0);
        if form {
            let query = self.search.trim().to_lowercase();
            let mut changed = false;
            ScrollArea::vertical().id_salt("caelestia-form").max_height(room).show(ui, |ui| {
                if let Some(data) = &mut self.data {
                    changed = form_view(ui, data, &query, &mut self.typing, tokens);
                }
            });
            self.dirty |= changed;
        } else {
            let before = self.text.clone();
            ScrollArea::vertical().id_salt("caelestia-text").max_height(room).show(ui, |ui| {
                ui.add_sized(
                    [ui.available_width(), room],
                    TextArea::new(&mut self.text).mono().name("File text"),
                );
            });
            if self.text != before {
                self.dirty = true;
            }
        }
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        let line = match (&name, self.dirty, self.status.is_empty()) {
            (Some(n), true, _) => format!("{n} · unsaved changes"),
            (_, _, false) => self.status.clone(),
            (Some(n), false, true) => format!("{n} · saved. Caelestia picks up changes by itself."),
            _ => String::new(),
        };
        ui.add(Text::new(line).px(11.0).tone(Tone::Muted));
    }

    /// The form and the text show the same data: what was typed is read back before the view changes.
    fn switch_view(&mut self, as_text: bool) {
        if as_text {
            if let Some(v) = &self.data {
                self.text = pyjson::to_string(v, Style::indented(4));
            }
        } else if let Ok(v) = serde_json::from_str::<Value>(&self.text)
            && self.data.is_some()
        {
            self.data = Some(v);
        }
        self.as_text = as_text;
        self.typing.clear();
    }
}

/// Every value of a JSON object as a control. Returns whether anything was edited.
fn form_view(
    ui: &mut Ui,
    data: &mut Value,
    query: &str,
    typing: &mut HashMap<String, String>,
    tokens: &Tokens,
) -> bool {
    let Value::Object(map) = data else {
        muted(ui, "This file is not a JSON object; edit it as text.", 12.0);
        return false;
    };
    let mut changed = false;
    let general: Vec<String> = map.iter().filter(|(_, v)| !v.is_object()).map(|(k, _)| k.clone()).collect();
    if !general.is_empty() && group_matches(map, &general, "", query) {
        changed |= card_of(ui, "General", map, &general, "", query, typing, tokens);
    }
    let groups: Vec<String> = map.iter().filter(|(_, v)| v.is_object()).map(|(k, _)| k.clone()).collect();
    for key in groups {
        if let Some(Value::Object(inner)) = map.get_mut(&key) {
            let keys: Vec<String> = inner.keys().cloned().collect();
            if group_matches(inner, &keys, &key, query) {
                changed |= card_of(ui, &nice(&key), inner, &keys, &key, query, typing, tokens);
            }
        }
        ui.add_space(8.0);
    }
    changed
}

fn row_matches(path: &str, key: &str, query: &str) -> bool {
    query.is_empty() || path.to_lowercase().contains(query) || nice(key).to_lowercase().contains(query)
}

fn group_matches(obj: &Map<String, Value>, keys: &[String], path: &str, query: &str) -> bool {
    keys.iter().any(|k| {
        let full = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
        match obj.get(k) {
            Some(Value::Object(inner)) => {
                let inner_keys: Vec<String> = inner.keys().cloned().collect();
                group_matches(inner, &inner_keys, &full, query)
            }
            _ => row_matches(&full, k, query),
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn card_of(
    ui: &mut Ui,
    title: &str,
    obj: &mut Map<String, Value>,
    keys: &[String],
    path: &str,
    query: &str,
    typing: &mut HashMap<String, String>,
    tokens: &Tokens,
) -> bool {
    let mut changed = false;
    card(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(crate::text::caps(title).px(10.5).spacing(0.14).tone(Tone::Accent));
        ui.add_space(4.0);
        for k in keys {
            let full = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
            let Some(value) = obj.get_mut(k) else { continue };
            if let Value::Object(inner) = value {
                let inner_keys: Vec<String> = inner.keys().cloned().collect();
                if group_matches(inner, &inner_keys, &full, query) {
                    changed |= card_of(ui, &nice(k), inner, &inner_keys, &full, query, typing, tokens);
                }
                continue;
            }
            if !row_matches(&full, k, query) {
                continue;
            }
            ui.horizontal(|ui| {
                let label =
                    ui.add_sized([280.0, 24.0], Text::new(nice(k)).px(12.5).elide().sense(Sense::hover()));
                crate::widgets::tip(label, full.clone());
                changed |= editor(ui, value, &full, typing, tokens);
            });
        }
    });
    changed
}

fn editor(
    ui: &mut Ui,
    value: &mut Value,
    full: &str,
    typing: &mut HashMap<String, String>,
    tokens: &Tokens,
) -> bool {
    let id = Id::unique(("caelestia-field", full));
    match value {
        Value::Bool(b) => {
            let mut on = *b;
            let changed = ui.add(Checkbox::new(&mut on, "").name(full)).changed();
            *b = on;
            changed
        }
        Value::Number(n) => {
            let whole = n.is_i64() || n.is_u64();
            let mut x = n.as_f64().unwrap_or(0.0);
            let step = if x.abs() <= 1.0 { 0.05 } else { 1.0 };
            let mut spin = SpinBox::new(&mut x, -1_000_000.0..=1_000_000.0).width(130.0).name(full);
            spin = if whole { spin.decimals(0).step(1.0) } else { spin.decimals(3).step(step) };
            if !ui.add(spin).changed() {
                return false;
            }
            *value = if whole { json!(x as i64) } else { json!(x) };
            true
        }
        Value::String(s) if is_colour(s) => {
            let (rect, _) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::hover());
            let fill =
                lum_theme::Rgb::parse(s).map_or(Color32::TRANSPARENT, |c| Color32::from_rgb(c.r, c.g, c.b));
            ui.painter().rect_filled(rect, 5.0, fill);
            ui.painter().rect_stroke(rect, 5.0, Stroke::new(1.0, tokens.p.border), StrokeKind::Inside);
            let mut text = s.clone();
            let response = ui.add(TextInput::new(&mut text).mono().width(100.0).id(id).name(full));
            if response.changed() && is_colour(&text) {
                *s = text;
                return true;
            }
            false
        }
        Value::String(s) => {
            let mut text = s.clone();
            let response = ui.add(TextInput::new(&mut text).width(260.0).id(id).name(full));
            if response.changed() {
                *s = text;
                return true;
            }
            false
        }
        other => {
            // lists and null: as JSON text
            let buffer = typing.entry(full.to_owned()).or_insert_with(|| other.to_string());
            let valid = serde_json::from_str::<Value>(buffer).is_ok();
            let response =
                ui.add(TextInput::new(buffer).mono().width(260.0).id(id).name(full).invalid(!valid));
            if response.changed()
                && let Ok(v) = serde_json::from_str::<Value>(buffer)
            {
                *other = v;
                return true;
            }
            false
        }
    }
}
