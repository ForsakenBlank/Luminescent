//! The Colours tab: every colour of the scheme Caelestia is using now (`~/.local/state/caelestia/scheme.json`),
//! each one editable. "Apply to Caelestia" writes them into scheme.json (a backup first); the shell watches that
//! file and recolours itself. Changed colours can also be kept for a Caelestia scheme or for a Luminescent theme.
//! Caelestia draws every colour flat (one value per colour role), so gradients can not go into its scheme.

use std::collections::{BTreeMap, HashMap};

use egui::{Color32, Id, ScrollArea, Sense, Stroke, StrokeKind, Ui, vec2};
use lum_core::settings::Settings;
use lum_desktop::Places;
use lum_desktop::caelestia::nice;
use lum_desktop::caelestia::scheme::{self, is_colour};
use serde_json::{Map, Value, json};

use super::{Cmd, muted};
use crate::module::{CaelestiaAsk, ThemeNotes};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, TextInput};
use crate::{Inbox, Request, Services};

#[derive(Default)]
pub struct Colours {
    scheme: Vec<(String, String)>,
    scheme_id: String,
    /// Colours changed here and not applied yet, upper case.
    edits: BTreeMap<String, String>,
    /// What is being typed into a colour's box.
    typing: HashMap<String, String>,
    search: String,
    status: String,
    wallpaper: Option<String>,
}

/// The scheme as a thread read it.
#[derive(Debug)]
pub struct Read {
    scheme: Vec<(String, String)>,
    id: String,
    wallpaper: Option<String>,
}

fn colour32(text: &str) -> Color32 {
    lum_theme::Rgb::parse(text.get(..7).unwrap_or(text))
        .map_or(Color32::TRANSPARENT, |c| Color32::from_rgb(c.r, c.g, c.b))
}

impl Colours {
    pub fn reload(&self, places: &Places, inbox: &Inbox<Cmd>) {
        let (places, inbox) = (places.clone(), inbox.clone());
        std::thread::spawn(move || {
            inbox.push(Cmd::Scheme(Read {
                scheme: scheme::colours(&places),
                id: scheme::scheme_id(scheme::file(&places).as_ref()),
                wallpaper: scheme::wallpaper(&places).map(|p| p.to_string_lossy().into_owned()),
            }));
        });
    }

    /// Caelestia switched schemes or made one from a wallpaper: show the new one while nothing is being edited.
    pub fn disk_changed(&self, places: &Places, inbox: &Inbox<Cmd>) {
        if self.edits.is_empty() {
            self.reload(places, inbox);
        }
    }

    pub fn arrived(&mut self, read: Read) {
        if (&self.scheme, &self.scheme_id) != (&read.scheme, &read.id) {
            self.typing.clear();
        }
        self.scheme = read.scheme;
        self.scheme_id = read.id;
        self.wallpaper = read.wallpaper;
    }

    fn saved_for_scheme(&self, settings: &Settings) -> Map<String, Value> {
        settings
            .get("caelestia.scheme_colours")
            .and_then(|d| d.get(&self.scheme_id))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    }

    fn keep_for_scheme(&mut self, settings: &Settings, services: &Services, changed: &Map<String, Value>) {
        let mut all =
            settings.get("caelestia.scheme_colours").and_then(Value::as_object).cloned().unwrap_or_default();
        if changed.is_empty() {
            all.shift_remove(&self.scheme_id);
        } else {
            all.insert(self.scheme_id.clone(), Value::Object(changed.clone()));
        }
        services
            .send(Request::SetSetting { key: "caelestia.scheme_colours".into(), value: Value::Object(all) });
    }

    fn apply(&mut self, services: &Services) {
        let changes: Vec<(String, String)> = self.edits.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let n = changes.len();
        services.send(Request::Caelestia(CaelestiaAsk::Colours(changes)));
        // the thread writes it a moment later; what is shown is what was asked for
        for (k, v) in std::mem::take(&mut self.edits) {
            if let Some(slot) = self.scheme.iter_mut().find(|(name, _)| *name == k) {
                slot.1 = v;
            }
        }
        self.typing.clear();
        self.status = format!(
            "Applied {n} colour{}. The old scheme is in data/caelestia-backups.",
            if n == 1 { "" } else { "s" }
        );
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        places: &Places,
        settings: &Settings,
        services: &Services,
        notes: &ThemeNotes,
        tokens: &Tokens,
    ) {
        let saved = self.saved_for_scheme(settings);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let title = if self.scheme.is_empty() {
                    "No Caelestia scheme".to_owned()
                } else {
                    self.scheme_id.split(' ').map(title_case).collect::<Vec<_>>().join(" ")
                };
                ui.add(Text::new(title).px(15.0).semibold());
                let info = if self.scheme.is_empty() {
                    "Caelestia's colour scheme was not found (is Caelestia installed and running?).".to_owned()
                } else {
                    let kept = if saved.is_empty() { String::new() } else { format!(" · {} kept for this scheme", saved.len()) };
                    format!("{} colours · {}{kept}", self.scheme.len(), scheme::path(places).display())
                };
                muted(ui, &info, 11.5);
                if let Some(w) = &self.wallpaper {
                    muted(ui, &format!("Wallpaper: {w}"), 11.0);
                }
                muted(
                    ui,
                    "Type a colour to change it. Caelestia draws its colours flat, so they are plain colours (no gradients).",
                    11.0,
                );
            });
        });
        ui.add_space(6.0);
        let n = self.edits.len();
        ui.horizontal(|ui| {
            ui.add(TextInput::new(&mut self.search).search().hint("Find a colour…").width(220.0).name("Find a colour"));
            let apply = ui.add_enabled(n > 0, Button::primary("Apply to Caelestia"));
            crate::widgets::tip(apply.clone(), "Write the changed colours into its scheme now");
            if apply.clicked() {
                self.apply(services);
            }
            if ui.add_enabled(n > 0, Button::ghost("Undo changes")).clicked() {
                self.edits.clear();
                self.typing.clear();
            }
            ui.menu_button("Save for…", |ui| {
                let mut changed = saved.clone();
                for (k, v) in &self.edits {
                    changed.insert(k.clone(), json!(v));
                }
                let label = format!("This Caelestia scheme ({})", if self.scheme_id.is_empty() { "none" } else { &self.scheme_id });
                if ui.add_enabled(!self.scheme_id.is_empty() && !changed.is_empty(), egui::Button::new(label)).clicked() {
                    self.keep_for_scheme(settings, services, &changed);
                    if !self.edits.is_empty() {
                        self.apply(services);
                    }
                    self.status = format!(
                        "Kept {} colours for {}. They come back whenever Caelestia uses this scheme again.",
                        changed.len(),
                        self.scheme_id
                    );
                    ui.close();
                }
                crate::widgets::menu::submenu(ui, "A Luminescent theme", |ui| {
                    for (id, name) in &notes.themes {
                        if ui.button(name).clicked() {
                            let mut colours: BTreeMap<String, String> = self.scheme.iter().cloned().collect();
                            colours.extend(self.edits.clone());
                            services.send(Request::Caelestia(CaelestiaAsk::KeepForTheme {
                                id: id.clone(),
                                colours: colours.into_iter().collect(),
                            }));
                            self.status = format!(
                                "Kept for the theme {name}: Caelestia gets these colours whenever it is applied."
                            );
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if ui.add_enabled(!saved.is_empty(), egui::Button::new("Forget the colours kept for this scheme")).clicked() {
                    self.keep_for_scheme(settings, services, &Map::new());
                    ui.close();
                }
            });
            let make = ui.add(Button::ghost("Luminescent theme from it"));
            crate::widgets::tip(make.clone(), "Make a Luminescent theme in these colours and switch to it");
            if make.clicked() {
                services.send(Request::Caelestia(CaelestiaAsk::ThemeFromScheme(self.scheme.clone())));
            }
        });
        let line = if n > 0 {
            format!("{n} colour{} changed, not applied yet.", if n == 1 { "" } else { "s" })
        } else {
            self.status.clone()
        };
        if !line.is_empty() {
            muted(ui, &line, 11.0);
        }
        ui.add_space(6.0);
        let q = self.search.trim().to_lowercase();
        let shown: Vec<(String, String)> = {
            let mut v: Vec<(String, String)> = self
                .scheme
                .iter()
                .filter(|(k, _)| {
                    q.is_empty() || k.to_lowercase().contains(&q) || nice(k).to_lowercase().contains(&q)
                })
                .cloned()
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        };
        let room = ui.available_height().max(60.0);
        ScrollArea::vertical().id_salt("caelestia-colours").max_height(room).show(ui, |ui| {
            egui::Grid::new("caelestia-swatches").num_columns(6).spacing([10.0, 6.0]).show(ui, |ui| {
                for (i, (key, original)) in shown.iter().enumerate() {
                    let now = self.edits.get(key).cloned().unwrap_or_else(|| original.clone());
                    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 24.0), Sense::hover());
                    ui.painter().rect_filled(rect, 5.0, colour32(&now));
                    ui.painter().rect_stroke(
                        rect,
                        5.0,
                        Stroke::new(1.0, tokens.p.border),
                        StrokeKind::Inside,
                    );
                    let buffer = self.typing.entry(key.clone()).or_insert_with(|| now.clone());
                    let valid = is_colour(buffer);
                    let r = ui.add(
                        TextInput::new(buffer)
                            .mono()
                            .width(96.0)
                            .invalid(!valid)
                            .id(Id::unique(("caelestia-colour", key)))
                            .name(nice(key)),
                    );
                    if r.changed() && is_colour(buffer) {
                        let typed = buffer.to_uppercase();
                        if typed.eq_ignore_ascii_case(original) {
                            self.edits.remove(key);
                        } else {
                            self.edits.insert(key.clone(), typed);
                        }
                    }
                    let changed = self.edits.contains_key(key);
                    let name = if changed { format!("{}  ●", nice(key)) } else { nice(key) };
                    let tone = if changed { Tone::Primary } else { Tone::Secondary };
                    let label = ui.add(Text::new(name).px(11.5).tone(tone).sense(Sense::hover()));
                    if changed {
                        crate::widgets::tip(label, format!("Changed from {original}"));
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
        });
    }
}

fn title_case(word: &str) -> String {
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
