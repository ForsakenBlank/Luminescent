//! Caelestia colours: every colour of the Caelestia shell for this theme, in groups by what it does on screen,
//! with search, favourites, recent changes and the quick tools (`CaelestiaPage` in `ui/colour_tools.py`).

use egui::{Align, Layout, Sense, Ui, vec2};
use lum_theme::tones::Colours;
use lum_theme::{Rgb, Role, ThemeStore};
use serde_json::{Map, Value, json};

use super::super::pages::{card, head};
use super::super::tools::Scope as ToolScope;
use super::super::{EditorOut, ThemeEditor};
use super::note;
use super::table::{self, MATCH};
use crate::picker::{ColourDialog, Picked, swatch};
use crate::text::{hint, label};
use crate::theme::{Tokens, Tone, alpha};
use crate::themes::Env;
use crate::widgets::{Checkbox, IconButton, TextInput};

impl ThemeEditor {
    /// The colours this theme gives Caelestia (`caelestia.colours`).
    pub(in crate::themes::editor) fn cael_own(&self) -> Map<String, Value> {
        self.part(&["caelestia", "colours"])
    }

    /// Every Caelestia colour as it would be with this theme: Caelestia's own with the theme's on top.
    pub(in crate::themes::editor) fn cael_values(&self) -> Colours {
        let mut out: Colours = self.cael_now.iter().cloned().collect();
        for (k, v) in self.cael_own() {
            if let Some(s) = v.as_str() {
                out.insert(k, s.to_uppercase());
            }
        }
        out
    }

    /// How solid Caelestia's panels are with this theme (1 = not see-through).
    pub(in crate::themes::editor) fn cael_solid(&self, env: &Env<'_>) -> f32 {
        let shell = self.part(&["caelestia", "shell"]);
        let empty = Map::new();
        let now = env.now.map_or(&empty, |n| &n.shell);
        let opt = |key: &str| {
            shell.get(key).cloned().or_else(|| lum_desktop::caelestia::look::lookup(now, key).cloned())
        };
        let on = opt("appearance.transparency.enabled").and_then(|v| v.as_bool()).unwrap_or(false);
        if on {
            opt("appearance.transparency.base").and_then(|v| v.as_f64()).unwrap_or(0.85) as f32
        } else {
            1.0
        }
    }

    /// One Caelestia colour for this theme, upper case; `None` takes it out (Caelestia's own then).
    pub(in crate::themes::editor) fn set_cael(&mut self, key: &str, value: Option<Rgb>) {
        let mut changes = Map::new();
        changes.insert(key.to_owned(), value.map_or(Value::Null, |c| json!(c.hex())));
        let name = table::info(key).1;
        self.edit_desktop_colours("cael", changes, &name);
    }

    pub(super) fn caelestia_colours(
        &mut self,
        ui: &mut Ui,
        store: &mut ThemeStore,
        picker: &mut ColourDialog,
        env: &Env<'_>,
        out: &mut EditorOut,
    ) {
        head(
            ui,
            "Caelestia colours",
            "The Caelestia shell's colours for this theme: its bar, launcher, dashboard and notifications, and the apps Caelestia themes (terminal, btop, GTK and Qt apps...). They go in whenever you switch to this theme; colours you leave alone follow Caelestia. Quickest: Main colours, then fine-tune any colour below.",
        );
        if !env.desktop.caelestia_running {
            note(
                ui,
                "Caelestia & Glass is turned off, so these are only saved. Turn it on in Settings to have them applied.",
            );
        }
        if env.now.is_none() {
            ui.add(hint("Reading Caelestia's colours…").px(12.0));
            return;
        }
        if self.cael_now.is_empty() {
            ui.add(
                label("Caelestia's colour scheme was not found (is Caelestia installed and running?).")
                    .px(12.0)
                    .tone(Tone::Secondary)
                    .wrap(),
            );
            return;
        }
        self.cael_solid_now = self.cael_solid(env);
        ui.add(crate::text::caps("QUICK TOOLS").px(10.5).semibold().spacing(0.14).tone(Tone::Muted));
        if let Some(tool) = self.tool_grid(ui, "cael") {
            self.open_scoped_tool_out(ToolScope::Cael, tool, out);
        }
        self.cael_search_bar(ui, store);
        let own = self.cael_own();
        let n = own.len();
        let status = if n > 0 {
            format!(
                "{n} colour{} set for this theme. Hover a colour to see where it is in the preview, or click the preview to find a colour.",
                if n == 1 { "" } else { "s" }
            )
        } else {
            "None set yet: Caelestia keeps its own colours with this theme. Hover a colour to see where it shows, or click the preview to find one.".to_owned()
        };
        ui.add(hint(status).px(11.0).wrap());
        self.recent_card_in(ui, "cael");
        let values = self.cael_values();
        let favourites: Vec<String> = store
            .favourites()
            .iter()
            .filter_map(|f| f.strip_prefix("cael:"))
            .filter(|k| values.contains_key(*k))
            .map(str::to_owned)
            .collect();
        if !favourites.is_empty() {
            card(ui, "★ FAVOURITES", "", |ui| {
                for key in &favourites {
                    if let Some(on) = self.cael_row(ui, picker, key, &values, &own, Some(true)) {
                        store.set_favourite(&format!("cael:{key}"), on);
                    }
                }
            });
        }
        let starred = store.favourites();
        let closed: Vec<String> = store
            .extra("cael_collapsed")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
            .unwrap_or_default();
        let q = self.cael_search.trim().to_lowercase();
        let family = if q.is_empty() { None } else { table::search_family(&q) };
        let only = self.cael_only_set;
        let mut fold: Option<(String, bool)> = None;
        for (gid, title, about, keys) in table::groups(values.keys().map(String::as_str)) {
            let hits: Vec<&String> = keys
                .iter()
                .filter(|k| {
                    let (_, name, place) = table::info(k);
                    let value = values.get(*k).cloned().unwrap_or_default();
                    let looks = family.is_some_and(|f| {
                        Rgb::parse_strict(&value).is_some_and(|c| lum_theme::tones::family(c) == f)
                    });
                    let hit = q.is_empty()
                        || looks
                        || k.to_lowercase().contains(&q)
                        || name.to_lowercase().contains(&q)
                        || place.to_lowercase().contains(&q)
                        || value.to_lowercase().trim_start_matches('#').contains(q.trim_start_matches('#'));
                    hit && (!only || own.contains_key(*k))
                })
                .collect();
            if hits.is_empty() {
                continue;
            }
            let jumping = self.cael_jump.as_deref().is_some_and(|j| table::info(j).0 == gid);
            let collapsed = closed.iter().any(|c| c == gid) && q.is_empty() && !only && !jumping;
            let set = keys.iter().filter(|k| own.contains_key(*k)).count();
            let count = format!(
                "{} colours{}",
                keys.len(),
                if set > 0 { format!(" · {set} set") } else { String::new() }
            );
            let surface = crate::widgets::Surface::card(&Tokens::of(ui.ctx())).margin(egui::Margin {
                left: 16,
                right: 16,
                top: 10,
                bottom: 12,
            });
            surface.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.0;
                let head = ui.horizontal(|ui| {
                    ui.add(label(if collapsed { "▸" } else { "▾" }).px(12.0).tone(Tone::Muted));
                    ui.add(label(title).px(13.0).semibold());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add(hint(count.clone()).px(10.5));
                    });
                });
                let click =
                    ui.interact(head.response.rect, egui::Id::unique(("cael-group", gid)), Sense::click());
                if click.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if click.clicked() {
                    fold = Some((gid.to_owned(), !collapsed));
                }
                if !collapsed {
                    ui.add(hint(about).px(11.0).wrap());
                    for key in hits {
                        let fav = starred.contains(&format!("cael:{key}"));
                        if let Some(on) = self.cael_row(ui, picker, key, &values, &own, Some(fav)) {
                            store.set_favourite(&format!("cael:{key}"), on);
                        }
                    }
                }
            });
        }
        if let Some((gid, close)) = fold {
            set_folded(store, &[gid], close);
        }
    }

    fn cael_search_bar(&mut self, ui: &mut Ui, store: &mut ThemeStore) {
        let mut action: Option<&str> = None;
        ui.horizontal(|ui| {
            let room = (ui.available_width() - 230.0).max(160.0);
            ui.add(
                TextInput::new(&mut self.cael_search)
                    .search()
                    .hint("Find a colour: name, where it shows or #hex…")
                    .width(room)
                    .name("Find a colour"),
            );
            ui.add(Checkbox::new(&mut self.cael_only_set, "Only ones set"));
            let more = ui.add(crate::widgets::Button::ghost("More").menu());
            egui::Popup::menu(&more).show(|ui| {
                if crate::widgets::menu::item(ui, "Match Caelestia to this theme's colours").clicked() {
                    action = Some("match");
                }
                if crate::widgets::menu::item(ui, "Fold every group").clicked() {
                    action = Some("fold");
                }
                if crate::widgets::menu::item(ui, "Open every group").clicked() {
                    action = Some("open");
                }
                crate::widgets::menu::separator(ui);
                if crate::widgets::menu::item(ui, "Use Caelestia's own colours (forget the theme's)")
                    .clicked()
                {
                    action = Some("forget");
                }
            });
        });
        match action {
            Some("match") => self.match_caelestia(),
            Some("forget") => {
                let own = self.cael_own();
                let n = own.len();
                if n > 0 {
                    let changes: Map<String, Value> = own.keys().map(|k| (k.clone(), Value::Null)).collect();
                    self.apply_bulk_in("cael", changes, &format!("Caelestia's own colours ({n})"));
                }
            }
            Some(fold) => {
                let values = self.cael_values();
                let all: Vec<String> = table::groups(values.keys().map(String::as_str))
                    .into_iter()
                    .map(|g| g.0.to_owned())
                    .collect();
                set_folded(store, &all, fold == "fold");
            }
            None => {}
        }
    }

    /// Caelestia's colours matched to this theme's own (`_match_caelestia`).
    pub(in crate::themes::editor) fn match_caelestia(&mut self) {
        let mut changes = Map::new();
        for (key, role) in MATCH {
            if self.cael_now.iter().any(|(k, _)| k == key)
                && let Some(role) = Role::from_key(role)
            {
                changes.insert(key.to_owned(), json!(mid_of(&self.global(role)).hex()));
            }
        }
        let n = changes.len();
        self.apply_bulk_in("cael", changes, &format!("Matched to this theme ({n} colours)"));
    }

    /// One Caelestia colour: a star, its plain name and where it shows, its colour, and a button to give it
    /// back to Caelestia when the theme sets it. Gives back a new favourite state when the star was clicked.
    fn cael_row(
        &mut self,
        ui: &mut Ui,
        picker: &mut ColourDialog,
        key: &str,
        values: &Colours,
        own: &Map<String, Value>,
        fav: Option<bool>,
    ) -> Option<bool> {
        let (_, name, place) = table::info(key);
        let value = values.get(key).and_then(|v| Rgb::parse(v)).unwrap_or(Rgb::BLACK);
        let set = own.contains_key(key);
        let mut starred = None;
        let mut clear = false;
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            if let Some(on) = fav {
                let star = IconButton::new(if on { "★" } else { "☆" })
                    .size(24.0)
                    .font_px(14.0)
                    .ghost()
                    .tooltip("Favourite: pin it at the top");
                if ui.add(star).clicked() {
                    starred = Some(!on);
                }
            }
            let room = (ui.available_width() - 150.0 - 26.0 - 30.0).max(80.0);
            ui.vertical(|ui| {
                ui.set_width(room);
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.horizontal(|ui| {
                    ui.add(label(name.clone()).px(12.5));
                    if set {
                        ui.add(label("●").px(10.5).tone(Tone::Accent)).on_hover_text("Set for this theme");
                    }
                });
                ui.add(hint(format!("{place}  ·  {key}")).px(10.5).wrap());
            });
            if swatch(ui, Some(&Picked::Colour(value)), "", 150.0, &name).clicked() {
                self.pick_optional(
                    picker,
                    format!("editor:cael:{key}"),
                    &format!("Caelestia: {name}"),
                    Picked::Colour(value),
                    set,
                );
            }
            ui.add_enabled_ui(set, |ui| {
                let back = IconButton::close()
                    .size(26.0)
                    .font_px(11.0)
                    .ghost()
                    .tooltip("Back to Caelestia's own colour");
                clear = ui.add(back).clicked();
            });
        });
        let rect = row.response.rect;
        if ui.rect_contains_pointer(rect) {
            self.cael_hover = Some(key.to_owned());
        }
        let tokens = Tokens::of(ui.ctx());
        if self.cael_flash.as_ref().is_some_and(|(k, _)| k == key) {
            ui.painter().rect_filled(
                rect.expand2(vec2(4.0, 2.0)),
                crate::theme::Tokens::of(ui.ctx()).p.chip(8.0),
                alpha(tokens.p.primary, 0.12),
            );
        }
        if self.cael_jump.as_deref() == Some(key) {
            ui.scroll_to_rect(rect.expand(40.0), Some(Align::Center));
            self.cael_flash = Some((key.to_owned(), ui.input(|i| i.time) + 1.4));
            self.cael_jump = None;
        }
        if clear {
            let changes = Map::from_iter([(key.to_owned(), Value::Null)]);
            self.apply_bulk_in("cael", changes, &name);
        }
        starred
    }
}

/// Folds or opens groups, remembered in the theme store (`cael_collapsed`).
fn set_folded(store: &mut ThemeStore, groups: &[String], closed: bool) {
    let mut list: Vec<String> = store
        .extra("cael_collapsed")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    for g in groups {
        list.retain(|x| x != g);
        if closed {
            list.push(g.clone());
        }
    }
    list.sort();
    store.set_extra("cael_collapsed", json!(list));
}

/// One colour for a role: a gradient's middle.
fn mid_of(picked: &crate::picker::Picked) -> Rgb {
    match picked {
        crate::picker::Picked::Colour(c) => *c,
        crate::picker::Picked::Gradient(g) => g.mid(),
    }
}
