//! The Settings tab: every option the installed Caelestia has, by the part of the shell it belongs to. A change goes into
//! shell.json a moment later (Caelestia follows the file by itself), and Reset takes the key out again.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::{Align, Id, Layout, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2};
use lum_desktop::caelestia::look::{Look, lookup};
use lum_desktop::caelestia::options::{self, Group, Opt, Options, Type};
use lum_desktop::caelestia::{nice, scheme::is_colour};
use lum_desktop::{Places, Tools};
use serde_json::{Map, Value, json};

use super::{Cmd, muted};
use crate::text::{Text, caps};
use crate::theme::{Tokens, Tone};
use crate::widgets::sidebar::{Row, SideBar};
use crate::widgets::{
    Button, Checkbox, Combo, IconButton, IconShape, SpinBox, Switch, TextInput, card, drag_rows,
    label_column, tip,
};
use crate::{Inbox, Request, Services};

/// A slider or a text that is being changed is written once it is left alone.
const WAIT: Duration = Duration::from_millis(400);
const OWN: &str = "Caelestia's own";

/// What the threads of this tab found or did.
#[derive(Debug)]
pub enum Done {
    /// The options and shell.json as it is.
    Read(Options, Map<String, Value>),
    Written(Result<Map<String, Value>, String>),
}

#[derive(Default)]
pub struct Page {
    options: Option<Options>,
    shell: Map<String, Value>,
    /// The part of the shell that is shown, `bar`.
    part: String,
    search: String,
    /// Changed and not in the file yet; `null` takes a key out.
    waiting: Map<String, Value>,
    due: Option<Instant>,
    writing: bool,
    /// shell.json was copied to the backups since the panel was opened.
    backed_up: bool,
    /// Texts that are not their value yet (a list as JSON).
    typing: HashMap<String, String>,
    status: String,
}

/// The part of the shell a group belongs to: `bar` for `bar.clock`.
fn part_of(group: &str) -> &str {
    group.split('.').next().unwrap_or(group)
}

fn matches(o: &Opt, query: &str) -> bool {
    o.label.to_lowercase().contains(query)
        || o.key.to_lowercase().contains(query)
        || o.key.split('.').map(nice).collect::<Vec<_>>().join(" ").to_lowercase().contains(query)
}

/// A list of `{"id": "clock", "enabled": true}`, as the bar's entries are.
fn is_entries(v: &Value) -> bool {
    v.as_array().is_some_and(|l| !l.is_empty() && l.iter().all(|e| e.get("id").is_some_and(Value::is_string)))
}

impl Page {
    pub fn opened(&mut self) {
        self.backed_up = false;
        self.status.clear();
    }

    pub fn reload(&self, places: &Places, inbox: &Inbox<Cmd>) {
        let (places, inbox) = (places.clone(), inbox.clone());
        std::thread::spawn(move || {
            let shell = Look::new(places, Tools::system()).read_shell();
            let text = options::installed();
            inbox.push(Cmd::Options(Done::Read(options::read(text.as_deref(), &shell), shell)));
        });
    }

    pub fn done(&mut self, done: Done, services: &Services) {
        match done {
            Done::Read(options, shell) => {
                self.options = Some(options);
                self.take(shell);
            }
            Done::Written(Ok(shell)) => {
                self.writing = false;
                self.backed_up = true;
                self.status = "Saved. Caelestia picks up changes by itself.".to_owned();
                self.take(shell);
            }
            Done::Written(Err(e)) => {
                self.writing = false;
                self.waiting.clear();
                self.due = None;
                self.status.clone_from(&e);
                services.send(Request::Notify { title: super::TITLE.into(), text: e, ms: 6000 });
            }
        }
    }

    fn take(&mut self, shell: Map<String, Value>) {
        if self.shell != shell {
            self.typing.clear();
        }
        self.shell = shell;
    }

    /// Writes what has waited long enough, or all of it at once (`now`: the panel is closing).
    pub fn write(&mut self, ctx: &egui::Context, places: &Places, inbox: &Inbox<Cmd>, now: bool) {
        let Some(due) = self.due.filter(|_| !self.writing) else { return };
        let left = due.saturating_duration_since(Instant::now());
        if !left.is_zero() && !now {
            ctx.request_repaint_after(left);
            return;
        }
        self.due = None;
        self.writing = true;
        let changes = std::mem::take(&mut self.waiting);
        // the page shows the new values until the file is read again
        options_set(&mut self.shell, &changes);
        let (places, inbox, first) = (places.clone(), inbox.clone(), !self.backed_up);
        std::thread::spawn(move || {
            let look = Look::new(places, Tools::system());
            let done = look.change_shell(&changes, first).map(|()| look.read_shell());
            inbox.push(Cmd::Options(Done::Written(done)));
        });
    }

    fn change(&mut self, key: &str, value: Value) {
        self.waiting.insert(key.to_owned(), value);
        self.due = Some(Instant::now() + WAIT);
    }

    /// What is in the file for it, or on its way there.
    fn own(&self, key: &str) -> Option<&Value> {
        match self.waiting.get(key) {
            Some(Value::Null) => None,
            Some(v) => Some(v),
            None => lookup(&self.shell, key),
        }
    }

    pub fn show(&mut self, ui: &mut Ui, theme_sets: &[String], tokens: &Tokens) {
        let Some(options) = self.options.take() else {
            muted(ui, "Reading Caelestia's options\u{2026}", 12.5);
            return;
        };
        let room = ui.available_rect_before_wrap();
        ui.allocate_rect(room, Sense::hover());
        let side = Rect::from_min_size(room.min, vec2(200.0, room.height()));
        let main = Rect::from_min_max(pos2(side.max.x + 14.0, room.min.y), room.max);
        self.parts(&mut ui.new_child(UiBuilder::new().max_rect(side)), &options);
        self.rows(&mut ui.new_child(UiBuilder::new().max_rect(main)), &options, theme_sets, tokens);
        self.options = Some(options);
    }

    fn parts(&mut self, ui: &mut Ui, options: &Options) {
        let mut parts: Vec<&str> = Vec::new();
        for g in &options.groups {
            if !parts.contains(&part_of(&g.key)) {
                parts.push(part_of(&g.key));
            }
        }
        if !parts.contains(&self.part.as_str()) {
            // the bar is what most people come for
            self.part = if parts.contains(&"bar") { "bar" } else { parts.first().unwrap_or(&"") }.to_string();
        }
        ScrollArea::vertical().id_salt("caelestia-parts").show(ui, |ui| {
            let mut list = SideBar::begin(ui, Id::unique("caelestia-parts"));
            for part in parts {
                let name = if part.is_empty() { "General".to_owned() } else { nice(part) };
                let mine = options.groups.iter().filter(|g| part_of(&g.key) == part).flat_map(|g| &g.options);
                let set = mine.filter(|o| self.own(&o.key).is_some()).count();
                let selected = self.part == part && self.search.trim().is_empty();
                let badge = if set > 0 { set.to_string() } else { String::new() };
                if list.row(ui, &Row { label: &name, selected, badge, ..Default::default() }).chosen {
                    self.part = part.to_owned();
                    self.search.clear();
                }
            }
            list.end(ui);
        });
    }

    fn rows(&mut self, ui: &mut Ui, options: &Options, theme_sets: &[String], tokens: &Tokens) {
        ui.horizontal(|ui| {
            let field = TextInput::new(&mut self.search).search().hint("Find an option\u{2026}").width(280.0);
            ui.add(field.name("Find an option"));
            ui.add(Text::new(&self.status).px(11.0).tone(Tone::Muted).elide());
        });
        if !options.installed {
            let text = "The installed Caelestia does not say which options it has, so these are the ones Luminescent knows, and what is in your shell.json.";
            muted(ui, text, 11.5);
        }
        ui.add_space(6.0);
        let query = self.search.trim().to_lowercase();
        ScrollArea::vertical().id_salt("caelestia-options").auto_shrink([false, false]).show(ui, |ui| {
            let mut any = false;
            for group in &options.groups {
                let shown: Vec<&Opt> = if query.is_empty() {
                    if part_of(&group.key) == self.part { group.options.iter().collect() } else { Vec::new() }
                } else {
                    group.options.iter().filter(|o| matches(o, &query)).collect()
                };
                if !shown.is_empty() {
                    any = true;
                    self.group(ui, group, &shown, theme_sets, tokens);
                    ui.add_space(8.0);
                }
            }
            if !any {
                muted(ui, "No option is called that.", 12.5);
            }
        });
    }

    fn group(&mut self, ui: &mut Ui, group: &Group, shown: &[&Opt], theme_sets: &[String], tokens: &Tokens) {
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(caps(&group.title).px(10.5).spacing(0.14).tone(Tone::Accent));
            ui.add_space(4.0);
            for o in shown {
                self.row(ui, o, theme_sets.contains(&o.key), tokens);
            }
        });
    }

    fn row(&mut self, ui: &mut Ui, o: &Opt, by_theme: bool, tokens: &Tokens) {
        let own = self.own(&o.key).cloned();
        let value = own.clone().or_else(|| o.default.clone());
        let mut new = None;
        ui.horizontal(|ui| {
            let label = Text::new(&o.label).px(12.5).elide().sense(Sense::hover());
            tip(label_column(ui, 270.0, label), o.key.clone());
            if value.as_ref().is_some_and(is_entries) {
                ui.add(Text::new("Drag to change the order").px(11.5).tone(Tone::Muted));
            } else {
                new = self.editor(ui, o, own.as_ref(), value.as_ref(), tokens);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if own.is_some() {
                    let reset = IconButton::shape(IconShape::Undo).size(24.0).ghost();
                    if ui.add(reset.tooltip(format!("Reset {}: as Caelestia has it", o.label))).clicked() {
                        new = Some(Value::Null);
                    }
                    if by_theme {
                        let said = ui
                            .add(Text::new("by the theme").px(11.0).tone(Tone::Muted).sense(Sense::hover()));
                        tip(
                            said,
                            "The Luminescent theme in use sets this, and will again when it is applied.",
                        );
                    }
                } else {
                    ui.add(Text::new("not set").px(11.0).tone(Tone::Muted));
                }
            });
        });
        if let Some(list) = value.as_ref().filter(|v| is_entries(v)).and_then(Value::as_array)
            && let Some(changed) = entries(ui, &o.key, list)
        {
            new = Some(changed);
        }
        if let Some(new) = new {
            if new.is_null() {
                self.typing.remove(&o.key);
            }
            self.change(&o.key, new);
        }
    }

    fn editor(
        &mut self,
        ui: &mut Ui,
        o: &Opt,
        own: Option<&Value>,
        value: Option<&Value>,
        tokens: &Tokens,
    ) -> Option<Value> {
        let id = Id::unique(("caelestia-option", &o.key));
        match (&o.kind, value) {
            (Type::Bool, Some(Value::Bool(b))) => {
                let mut on = *b;
                ui.add(Checkbox::new(&mut on, "").name(&o.label)).changed().then(|| json!(on))
            }
            // it is not known what Caelestia does by itself
            (Type::Bool, None) => {
                let words = [OWN, "On", "Off"];
                let mut at = 0;
                ui.add(Combo::new(id, &mut at, &words).width(170.0));
                [None, Some(json!(true)), Some(json!(false))][at].clone()
            }
            (Type::Words(words), _) => {
                let now = value.and_then(Value::as_str);
                let at = words.iter().position(|(w, _)| Some(w.as_str()) == now);
                let mut names: Vec<&str> = words.iter().map(|(_, l)| l.as_str()).collect();
                // a word that is not one of them is shown as it is
                let extra = at.is_none();
                if extra {
                    names.insert(0, now.unwrap_or(OWN));
                }
                let before = at.unwrap_or(0);
                let mut picked = before;
                ui.add(Combo::new(id, &mut picked, &names).width(190.0));
                (picked != before).then(|| json!(words[picked - usize::from(extra)].0))
            }
            (Type::Int | Type::Real, Some(Value::Number(n))) => {
                let whole = o.kind == Type::Int;
                let mut x = n.as_f64().unwrap_or(0.0);
                let step = if whole || x.abs() > 2.0 { 1.0 } else { 0.05 };
                let spin = SpinBox::new(&mut x, -1_000_000.0..=1_000_000.0).width(130.0).name(&o.label);
                let spin = spin.decimals(if whole { 0 } else { 3 }).step(step);
                let changed = ui.add(spin).changed();
                changed.then(|| {
                    if whole { json!(x.round() as i64) } else { json!((x * 1000.0).round() / 1000.0) }
                })
            }
            (Type::Int | Type::Real, _) => {
                let whole = o.kind == Type::Int;
                let read = move |t: &str| {
                    if whole {
                        t.parse::<i64>().ok().map(|n| json!(n))
                    } else {
                        t.parse::<f64>().ok().map(|n| json!(n))
                    }
                };
                self.typed(ui, o, id, "", 130.0, read)
            }
            (Type::Text, _) => {
                let now = own.and_then(Value::as_str).unwrap_or_default();
                if is_colour(now) {
                    super::colour_chip(ui, now, &format!("option:{}", o.key), &o.label, tokens);
                }
                let hint = o.default.as_ref().and_then(Value::as_str).unwrap_or(OWN);
                let mut text = now.to_owned();
                let field = TextInput::new(&mut text).hint(hint).width(260.0).id(id).name(&o.label);
                ui.add(field).changed().then(|| json!(text))
            }
            (kind, _) => {
                // lists and what else there may be: as JSON
                let texts = *kind == Type::Texts;
                let now = value.map(Value::to_string).unwrap_or_default();
                let read = move |t: &str| {
                    let v = serde_json::from_str::<Value>(t).ok()?;
                    let fits = !texts || v.as_array().is_some_and(|l| l.iter().all(Value::is_string));
                    fits.then_some(v)
                };
                self.typed(ui, o, id, &now, 320.0, read)
            }
        }
    }

    /// A text that only counts once it can be read; until then it is marked.
    fn typed(
        &mut self,
        ui: &mut Ui,
        o: &Opt,
        id: Id,
        now: &str,
        width: f32,
        read: impl Fn(&str) -> Option<Value>,
    ) -> Option<Value> {
        let buffer = self.typing.entry(o.key.clone()).or_insert_with(|| now.to_owned());
        let bad = !buffer.trim().is_empty() && read(buffer.trim()).is_none();
        let field = TextInput::new(buffer).mono().hint(OWN).width(width).id(id).name(&o.label).invalid(bad);
        if !ui.add(field).changed() {
            return None;
        }
        // emptied again: as Caelestia has it
        if buffer.trim().is_empty() { Some(Value::Null) } else { read(buffer.trim()) }
    }

    /// The picker's colour for a text that is one.
    pub fn picked(&mut self, key: &str, hex: &str) {
        let old = self.own(key).and_then(Value::as_str).unwrap_or_default().to_owned();
        let new = super::with_alpha_of(hex, &old);
        if new != old {
            self.change(key, json!(new));
        }
    }
}

fn options_set(shell: &mut Map<String, Value>, changes: &Map<String, Value>) {
    for (k, v) in changes {
        lum_desktop::caelestia::look::put(shell, k, v);
    }
}

/// The things of a list in their order, each with a switch; a spacer can be added and taken out. The new list when
/// something was done to it.
fn entries(ui: &mut Ui, key: &str, list: &[Value]) -> Option<Value> {
    let id = Id::unique(("caelestia-entries", key));
    let mut new: Option<Vec<Value>> = None;
    let mut rows = Vec::new();
    let is_spacer = |e: &Value| e["id"] == json!("spacer");
    for (i, entry) in list.iter().enumerate() {
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 30.0), Sense::drag());
        let mut row = ui.new_child(
            UiBuilder::new()
                .max_rect(rect.shrink2(vec2(8.0, 0.0)))
                .layout(Layout::left_to_right(Align::Center)),
        );
        row.add(Text::new("\u{2630}").px(12.0).tone(Tone::Muted));
        let name = nice(entry["id"].as_str().unwrap_or_default());
        row.add(Text::new(&name).px(12.5));
        row.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if is_spacer(entry) {
                let out = IconButton::close().size(22.0).tooltip("Take this spacer out");
                if ui.add(out).clicked() {
                    let mut l = list.to_vec();
                    l.remove(i);
                    new = Some(l);
                }
            } else {
                let mut on = entry.get("enabled").and_then(Value::as_bool).unwrap_or(true);
                if ui.add(Switch::new(&mut on, "").name(&name)).changed() {
                    let mut l = list.to_vec();
                    l[i]["enabled"] = json!(on);
                    new = Some(l);
                }
            }
        });
        rows.push((rect, response));
    }
    if let Some((from, to)) = drag_rows(ui, id, &rows) {
        let mut l = list.to_vec();
        let moved = l.remove(from);
        l.insert(to.min(l.len()), moved);
        new = Some(l);
    }
    if list.iter().any(is_spacer) && ui.add(Button::ghost("+ Spacer")).clicked() {
        let mut l = list.to_vec();
        l.push(json!({"id": "spacer", "enabled": true}));
        new = Some(l);
    }
    new.map(Value::Array)
}
