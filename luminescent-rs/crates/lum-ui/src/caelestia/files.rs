//! The Shell files tab: everything in `~/.config/caelestia`. A `.json` file opens as a form (switches, numbers,
//! text, colours with a swatch), anything else as plain text. Save keeps a copy of the old file in
//! `data/caelestia-backups` first; Caelestia reloads its config by itself when the file changes.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use egui::{Id, ScrollArea, Sense, Ui, vec2};
use lum_core::pyjson::{self, Style};
use lum_desktop::Places;
use lum_desktop::caelestia::{backup, config_dir, config_files, nice, replace_file, scheme::is_colour};
use serde_json::{Map, Value, json};

use super::{Cmd, muted};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, Checkbox, SpinBox, TextArea, TextInput, card};
use crate::{Inbox, Request, Services};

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
    /// The file whose contents are on screen (another one may be on its way).
    shown: Option<PathBuf>,
    stamp: Stamp,
    saving: bool,
    /// Something else wrote to the file while it was being edited here, and Save was pressed.
    changed_on_disk: bool,
    /// Why the text can not be saved or shown as a form, until it is edited.
    problem: String,
}

fn is_json(path: &Path) -> bool {
    path.extension().is_some_and(|e| e == "json")
}

/// What a file was when it was read: a different one means that something else wrote to it.
type Stamp = Option<(SystemTime, u64)>;

fn stamp_of(path: &Path) -> Stamp {
    let meta = fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// What a thread of this tab found or did.
#[derive(Debug)]
pub enum Done {
    /// The files there are, and the one that was asked for.
    List(Vec<PathBuf>, Option<PathBuf>),
    Read {
        path: PathBuf,
        text: Result<String, String>,
        stamp: Stamp,
    },
    Saved {
        path: PathBuf,
        stamp: Stamp,
    },
    /// Not saved: the file is not the one that was opened any more.
    Changed,
    Failed(String),
}

fn on_thread(inbox: &Inbox<Cmd>, work: impl FnOnce() -> Done + Send + 'static) {
    let inbox = inbox.clone();
    std::thread::spawn(move || inbox.push(Cmd::Files(work())));
}

impl Files {
    /// The list again, and the file that is open unless there are unsaved changes in it.
    pub fn reload(&self, places: &Places, inbox: &Inbox<Cmd>) {
        let places = places.clone();
        on_thread(inbox, move || Done::List(config_files(&places), None));
    }

    /// Something in Caelestia's folder was written, by us or by something else.
    pub fn disk_changed(&self, places: &Places, inbox: &Inbox<Cmd>) {
        self.reload(places, inbox);
    }

    /// Opens a file, dropping what was edited.
    fn open(&mut self, path: &Path, inbox: &Inbox<Cmd>) {
        self.shown = None;
        self.load(path, inbox);
    }

    fn load(&mut self, path: &Path, inbox: &Inbox<Cmd>) {
        self.path = Some(path.to_path_buf());
        self.dirty = false;
        self.changed_on_disk = false;
        let path = path.to_path_buf();
        on_thread(inbox, move || {
            let stamp = stamp_of(&path);
            Done::Read { text: fs::read_to_string(&path).map_err(|e| e.to_string()), path, stamp }
        });
    }

    pub fn done(&mut self, done: Done, services: &Services, inbox: &Inbox<Cmd>) {
        match done {
            Done::List(list, wanted) => {
                self.list = list;
                let keep = wanted.or_else(|| self.path.clone()).filter(|p| self.list.contains(p));
                if self.dirty && keep == self.path && keep.is_some() {
                    return;
                }
                match keep.or_else(|| self.list.first().cloned()) {
                    Some(next) => self.load(&next, inbox),
                    None => self.path = None,
                }
            }
            Done::Read { path, text, stamp } if self.path.as_ref() == Some(&path) && !self.dirty => {
                self.stamp = stamp;
                match text {
                    // nothing new: what is open (as a form or as text) stays as it is
                    Ok(text) if text == self.raw && self.shown.as_ref() == Some(&path) => {}
                    Ok(text) => self.fill(&path, text),
                    Err(e) => {
                        self.fill(&path, String::new());
                        self.status = format!("Could not read it: {e}");
                    }
                }
            }
            Done::Read { .. } => {}
            Done::Saved { path, stamp } => {
                self.saving = false;
                self.changed_on_disk = false;
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if self.path.as_ref() == Some(&path) {
                    self.dirty = false;
                    self.stamp = stamp;
                    self.status = format!("{name} · saved. Caelestia picks up changes by itself.");
                }
                services.send(Request::Notify {
                    title: "Caelestia".into(),
                    text: format!("Saved {name} (the old one is in data/caelestia-backups)"),
                    ms: 3000,
                });
            }
            Done::Changed => {
                self.saving = false;
                self.changed_on_disk = true;
            }
            Done::Failed(e) => {
                self.saving = false;
                self.status = e.clone();
                services.send(Request::Notify { title: "Caelestia".into(), text: e, ms: 5000 });
            }
        }
    }

    fn fill(&mut self, path: &Path, raw: String) {
        self.shown = Some(path.to_path_buf());
        self.status.clear();
        self.raw = raw;
        self.data = None;
        if is_json(path) {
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
        self.typing.clear();
    }

    /// Writes the file on a thread. `over` also when something else changed it since it was opened.
    fn save(&mut self, places: &Places, inbox: &Inbox<Cmd>, over: bool) {
        let Some(path) = self.path.clone().filter(|_| !self.saving) else { return };
        let as_form = self.data.is_some() && !self.as_text;
        let text = if as_form {
            pyjson::to_string(self.data.as_ref().unwrap_or(&Value::Null), Style::indented(4)) + "\n"
        } else {
            if is_json(&path) {
                match serde_json::from_str::<Value>(&self.text) {
                    Ok(v) => self.data = Some(v),
                    Err(e) => {
                        self.problem = format!("That is not valid JSON, so it was not saved: {e}");
                        return;
                    }
                }
            }
            self.text.clone()
        };
        self.problem.clear();
        self.saving = true;
        self.raw.clone_from(&text);
        let (places, opened) = (places.clone(), self.stamp);
        on_thread(inbox, move || {
            if !over && stamp_of(&path) != opened {
                return Done::Changed;
            }
            match backup(&places, &path).and_then(|_| replace_file(&path, &text)) {
                Ok(()) => Done::Saved { stamp: stamp_of(&path), path },
                Err(e) => Done::Failed(format!("Could not save it: {e}")),
            }
        });
    }

    fn new_shell_json(&self, places: &Places, inbox: &Inbox<Cmd>) {
        let places = places.clone();
        on_thread(inbox, move || {
            let dir = config_dir(&places);
            let path = dir.join("shell.json");
            if !path.exists()
                && let Err(e) = fs::create_dir_all(&dir).and_then(|()| fs::write(&path, "{}\n"))
            {
                return Done::Failed(format!("Could not make shell.json: {e}"));
            }
            Done::List(config_files(&places), Some(path))
        });
    }

    pub fn show(&mut self, ui: &mut Ui, places: &Places, inbox: &Inbox<Cmd>, tokens: &Tokens) {
        let height = ui.available_height();
        ui.horizontal_top(|ui| {
            ui.allocate_ui(vec2(220.0, height), |ui| self.left(ui, places, inbox));
            ui.add_space(10.0);
            let width = ui.available_width();
            ui.allocate_ui(vec2(width, height), |ui| self.right(ui, places, inbox, tokens));
        });
    }

    fn left(&mut self, ui: &mut Ui, places: &Places, inbox: &Inbox<Cmd>) {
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
                            self.open(&p, inbox);
                        }
                    }
                }
            });
            ui.add_space(6.0);
            let new = ui.add(Button::ghost("New shell.json"));
            crate::widgets::tip(new.clone(), "Caelestia uses its defaults until you have one");
            if new.clicked() {
                self.new_shell_json(places, inbox);
            }
            if ui.add(Button::ghost("Open the folder")).clicked() {
                let places = places.clone();
                on_thread(inbox, move || {
                    let dir = config_dir(&places);
                    let made = fs::create_dir_all(&dir)
                        .map_err(|e| format!("Could not make {}: {e}", dir.display()));
                    match made
                        .and_then(|()| lum_platform::runner::open_path(&dir.to_string_lossy()).map(|_| ()))
                    {
                        Ok(()) => Done::List(config_files(&places), None),
                        Err(e) => Done::Failed(e),
                    }
                });
            }
        });
    }

    fn right(&mut self, ui: &mut Ui, places: &Places, inbox: &Inbox<Cmd>, tokens: &Tokens) {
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
                    self.open(&wanted, inbox);
                }
                if ui.add(Button::ghost("Keep editing")).clicked() {
                    self.discard_for = None;
                }
            });
        }
        if self.changed_on_disk {
            ui.horizontal(|ui| {
                let name = self.path.as_ref().and_then(|p| p.file_name()).unwrap_or_default();
                let text = format!("{} changed on disk while you were editing it.", name.to_string_lossy());
                ui.add(Text::new(text).px(12.5));
                if ui.add(Button::danger("Overwrite it")).clicked() {
                    self.save(places, inbox, true);
                }
                if ui.add(Button::ghost("Load the new one")).clicked()
                    && let Some(path) = self.path.clone()
                {
                    self.open(&path, inbox);
                }
                if ui.add(Button::ghost("Keep editing")).clicked() {
                    self.changed_on_disk = false;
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
                self.save(places, inbox, false);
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
                self.problem.clear();
                self.dirty = true;
            }
        }
        let name = self.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
        if !self.problem.is_empty() {
            ui.add(Text::new(&self.problem).px(11.0).tone(Tone::Danger));
            return;
        }
        let line = match (&name, self.dirty, self.status.is_empty()) {
            (Some(n), true, _) => format!("{n} · unsaved changes"),
            (_, _, false) => self.status.clone(),
            (Some(n), false, true) => format!("{n} · saved. Caelestia picks up changes by itself."),
            _ => String::new(),
        };
        ui.add(Text::new(line).px(11.0).tone(Tone::Muted));
    }

    /// A colour of the form was picked: `path` is its place, as in `border.colour`.
    pub fn picked(&mut self, path: &str, hex: &str) {
        let mut at = self.data.as_mut();
        for key in path.split('.') {
            at = at.and_then(|v| v.get_mut(key));
        }
        if let Some(Value::String(s)) = at {
            let picked = super::with_alpha_of(hex, s);
            if *s != picked {
                *s = picked;
                self.dirty = true;
            }
        }
    }

    /// The form and the text show the same data: what was typed is read back before the view changes.
    fn switch_view(&mut self, as_text: bool) {
        if as_text {
            if let Some(v) = &self.data {
                self.text = pyjson::to_string(v, Style::indented(4));
            }
        } else if self.data.is_some() {
            match serde_json::from_str::<Value>(&self.text) {
                Ok(v) => self.data = Some(v),
                Err(e) => {
                    // the form can not show it, and going there would drop what was typed
                    self.problem = format!("The form can not show this, it is not valid JSON: {e}");
                    return;
                }
            }
        }
        self.problem.clear();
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
                let label = crate::widgets::label_column(
                    ui,
                    280.0,
                    Text::new(nice(k)).px(12.5).elide().sense(Sense::hover()),
                );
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
            super::colour_chip(ui, s, &format!("file:{full}"), full, tokens);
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
