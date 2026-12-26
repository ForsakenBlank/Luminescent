//! The Colours tab: every colour of the scheme Caelestia is using now (`~/.local/state/caelestia/scheme.json`),
//! each one editable. "Apply to Caelestia" writes them into scheme.json (a backup first); the shell watches that
//! file and recolours itself. Changed colours can also be kept for a Caelestia scheme or for a Luminescent theme.
//! Caelestia draws every colour flat (one value per colour role), so gradients can not go into its scheme.

use std::collections::{BTreeMap, HashMap};

use egui::{Color32, Id, ScrollArea, Sense, Ui};
use lum_core::settings::Settings;
use lum_desktop::Places;
use lum_desktop::caelestia::nice;
use lum_desktop::caelestia::scheme::{self, is_colour};
use serde_json::{Map, Value, json};

use super::{Cmd, muted};
use crate::module::{CaelestiaAsk, ThemeNotes};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, TextInput, menu};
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
    /// What the live preview has put into the scheme so far.
    shown_live: BTreeMap<String, String>,
    /// When a colour last changed (`ctx` time), so a drag in the picker is written once it rests.
    changed_at: f64,
}

/// How long a colour rests before the live preview shows it.
const LIVE_AFTER: f64 = 0.3;

/// The scheme as a thread read it.
#[derive(Debug)]
pub struct Read {
    scheme: Vec<(String, String)>,
    id: String,
    wallpaper: Option<String>,
}

pub(super) fn colour32(text: &str) -> Color32 {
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

    /// A colour was picked or typed.
    pub fn set(&mut self, key: &str, hex: &str, now: f64) {
        let Some((_, original)) = self.scheme.iter().find(|(k, _)| k == key) else { return };
        let hex = super::with_alpha_of(hex, original).to_uppercase();
        self.typing.insert(key.to_owned(), hex.clone());
        self.keep(key, hex, now);
    }

    fn keep(&mut self, key: &str, hex: String, now: f64) {
        let original = self.scheme.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v);
        if hex.eq_ignore_ascii_case(original) {
            self.edits.remove(key);
        } else {
            self.edits.insert(key.to_owned(), hex);
        }
        self.changed_at = now;
    }

    /// `caelestia.live_colours`: the scheme follows the changes while they are made, and goes back when they are
    /// undone.
    pub fn preview(&mut self, ctx: &egui::Context, settings: &Settings, services: &Services) {
        let on = settings.get_bool("caelestia.live_colours", false);
        let wanted = if on { self.edits.clone() } else { BTreeMap::new() };
        if wanted == self.shown_live {
            return;
        }
        let wait = self.changed_at + LIVE_AFTER - ctx.input(|i| i.time);
        if wait > 0.0 {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(wait));
            return;
        }
        self.show_live(wanted, services);
    }

    fn show_live(&mut self, wanted: BTreeMap<String, String>, services: &Services) {
        let mut changes: Vec<(String, String)> = wanted
            .iter()
            .filter(|(k, v)| self.shown_live.get(*k) != Some(*v))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        for key in self.shown_live.keys().filter(|k| !wanted.contains_key(*k)) {
            changes.extend(self.scheme.iter().find(|(k, _)| k == key).cloned());
        }
        if !changes.is_empty() {
            // the first one keeps a copy of the scheme as it was
            let ask = if self.shown_live.is_empty() {
                CaelestiaAsk::Colours(changes)
            } else {
                CaelestiaAsk::MoreColours(changes)
            };
            services.send(Request::Caelestia(ask));
        }
        self.shown_live = wanted;
    }

    /// The panel closed: a preview that was not applied does not stay.
    pub fn put_back(&mut self, services: &Services) {
        if !self.shown_live.is_empty() {
            self.show_live(BTreeMap::new(), services);
        }
    }

    fn apply(&mut self, services: &Services) {
        let n = self.edits.len();
        self.show_live(self.edits.clone(), services);
        self.shown_live.clear();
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
                    "Click a colour to pick another, or type it. Caelestia draws its colours flat, so they are plain colours (no gradients).",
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
            let mut live = settings.get_bool("caelestia.live_colours", false);
            let tick = ui.add(crate::widgets::Checkbox::new(&mut live, "Live preview"));
            if tick.changed() {
                let key = "caelestia.live_colours".to_owned();
                services.send(Request::SetSetting { key, value: json!(live) });
            }
            crate::widgets::tip(tick, "Caelestia shows a colour while you change it. Undo changes puts the old ones back.");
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
                    let chip = super::colour_chip(ui, &now, &format!("scheme:{key}"), &nice(key), tokens);
                    let time = ui.input(|i| i.time);
                    chip.context_menu(|ui| {
                        if menu::item(ui, "Copy").clicked() {
                            services.copy(super::TITLE, now.to_uppercase());
                        }
                        ui.add_enabled_ui(self.edits.contains_key(key), |ui| {
                            if menu::item(ui, "Reset").clicked() {
                                self.set(key, original, time);
                            }
                        });
                    });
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
                        self.keep(key, typed, time);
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
