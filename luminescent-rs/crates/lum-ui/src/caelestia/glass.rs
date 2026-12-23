//! The Glass tab: per app how see-through it is when focused and when not, whether what is behind it is blurred,
//! the opacity of every other app and Hyprland's blur strength. Luminescent adds Hyprland window rules while it
//! runs; the Hyprland config is not changed.

use std::time::{Duration, Instant};

use lum_core::settings::Settings;
use lum_desktop::caelestia::glass::Rule;
use serde_json::{Value, json};

use super::{Cmd, muted};
use crate::module::{CaelestiaAsk, ThemeNotes};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, Checkbox, IconButton, Slider, TextInput, card};
use crate::{Inbox, Request, Services};
use egui::Ui;

/// Window classes of the apps that are open, without Luminescent's own.
pub fn open_classes() -> Vec<String> {
    #[cfg(unix)]
    {
        let Some(hypr) = lum_hypr::Hypr::from_env() else { return Vec::new() };
        let clients = hypr.query("clients").unwrap_or(Value::Null);
        let mut out: Vec<String> = Vec::new();
        for c in clients.as_array().into_iter().flatten() {
            let class = c["class"].as_str().unwrap_or_default();
            if !class.is_empty() && class != lum_platform::desktop::APP_ID && !out.iter().any(|o| o == class)
            {
                out.push(class.to_owned());
            }
        }
        out.sort_by_key(|c| c.to_lowercase());
        out
    }
    #[cfg(not(unix))]
    Vec::new()
}

const PICK_TIME: Duration = Duration::from_secs(5);

/// Waits for a click on another program's window and gives its class. Not for the focus to move: with focus following
/// the mouse, that took the first window the mouse crossed on its way.
fn wait_for_click() -> Option<String> {
    #[cfg(unix)]
    {
        let hypr = lum_hypr::Hypr::from_env()?;
        let window = hypr.clicked_window(PICK_TIME, |w| {
            matches!(w["class"].as_str(), None | Some("" | lum_platform::desktop::APP_ID))
        })?;
        window["class"].as_str().map(str::to_owned)
    }
    #[cfg(not(unix))]
    None
}

#[derive(Default)]
pub struct Glass {
    loaded: bool,
    rules: Vec<Rule>,
    blur_size: f64,
    blur_passes: f64,
    every_on: bool,
    every_active: f64,
    every_inactive: f64,
    new_class: String,
    pub classes: Vec<String>,
    /// When "Add the app I click next" was pressed.
    picking: Option<Instant>,
    blur_dirty: bool,
    status: String,
}

impl Glass {
    pub fn reload_needed(&mut self) {
        self.loaded = false;
    }

    fn load(&mut self, settings: &Settings) {
        self.loaded = true;
        self.rules = settings
            .get("caelestia.glass")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Rule::from_value).collect())
            .unwrap_or_default();
        self.blur_size = settings.get_f64("caelestia.blur_size").unwrap_or(0.0).clamp(0.0, 30.0);
        self.blur_passes = settings.get_f64("caelestia.blur_passes").unwrap_or(0.0).clamp(0.0, 6.0);
        let (a, i) = (
            settings.get_f64("caelestia.all_active").unwrap_or(0.0),
            settings.get_f64("caelestia.all_inactive").unwrap_or(0.0),
        );
        self.every_on = a != 0.0 || i != 0.0;
        self.every_active = ((if a == 0.0 { 1.0 } else { a }) * 100.0).round();
        self.every_inactive = ((if i == 0.0 { 0.9 } else { i }) * 100.0).round();
    }

    fn set(services: &Services, key: &str, value: Value) {
        services.send(Request::SetSetting { key: format!("caelestia.{key}"), value });
    }

    fn apply(&mut self, services: &Services) {
        services.send(Request::Caelestia(CaelestiaAsk::Glass));
        self.status = "Applied. Focus another window to see the unfocused look.".into();
    }

    fn save_rules(&mut self, services: &Services) {
        Self::set(services, "glass", Value::Array(self.rules.iter().map(Rule::to_value).collect()));
        self.apply(services);
    }

    fn save_blur(&mut self, services: &Services) {
        Self::set(services, "blur_size", json!(self.blur_size as i64));
        Self::set(services, "blur_passes", json!(self.blur_passes as i64));
        self.apply(services);
    }

    fn save_every(&mut self, services: &Services) {
        let (a, i) =
            if self.every_on { (self.every_active / 100.0, self.every_inactive / 100.0) } else { (0.0, 0.0) };
        Self::set(services, "all_active", json!(a));
        Self::set(services, "all_inactive", json!(i));
        self.apply(services);
    }

    fn add(&mut self, class: &str, services: &Services) {
        let class = class.trim();
        if class.is_empty() || self.rules.iter().any(|r| r.cls == class) {
            return;
        }
        self.rules.push(Rule { cls: class.to_owned(), active: 0.92, inactive: 0.78, blur: true });
        self.new_class.clear();
        self.save_rules(services);
    }

    pub fn picked(&mut self, class: Option<String>, services: &Services) {
        self.picking = None;
        match class {
            Some(c) => {
                self.add(&c, services);
                self.status = format!("Added {c}.");
            }
            None => self.status = "No other window was clicked.".into(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ui: &mut Ui,
        settings: &Settings,
        services: &Services,
        notes: &ThemeNotes,
        live: bool,
        inbox: &Inbox<Cmd>,
        _tokens: &Tokens,
    ) {
        if !self.loaded {
            self.load(settings);
        }
        muted(
            ui,
            "See-through windows per app: how clear each app is when it has focus and when it does not, and whether what is behind it is blurred. Luminescent adds these as Hyprland window rules while it runs; your config file is not changed.",
            12.0,
        );
        ui.add_space(8.0);
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(crate::text::caps("Blur strength").px(10.5).spacing(0.14).tone(Tone::Accent));
            for (label, value, hi) in [
                ("Size (0 = keep Hyprland's)", &mut self.blur_size, 30.0),
                ("Passes (0 = keep Hyprland's)", &mut self.blur_passes, 6.0),
            ] {
                ui.horizontal(|ui| {
                    crate::widgets::label_column(ui, 240.0, Text::new(label).px(12.5));
                    let r = ui.add(Slider::new(value, 0.0..=hi).step(1.0).width(260.0).name(label));
                    ui.add(Text::new(format!("{:.0}", *value)).px(12.0).mono());
                    if r.drag_stopped() || (r.changed() && !r.dragged()) {
                        self.status.clear();
                        self.blur_dirty = true;
                    }
                });
            }
        });
        if std::mem::take(&mut self.blur_dirty) {
            self.save_blur(services);
        }
        ui.add_space(8.0);
        self.every_card(ui, services, notes);
        ui.add_space(8.0);
        let room = (ui.available_height() - 110.0).max(60.0);
        egui::ScrollArea::vertical().id_salt("caelestia-glass").max_height(room).show(ui, |ui| {
            if self.rules.is_empty() {
                muted(ui, "No apps yet. Pick one below and press Add app.", 12.0);
            }
            let mut remove = None;
            let mut dirty = false;
            for (i, r) in self.rules.iter_mut().enumerate() {
                card(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        crate::widgets::label_column(
                            ui,
                            180.0,
                            Text::new(r.cls.clone()).px(13.0).semibold().mono().elide(),
                        );
                        for (label, value) in [("Focused", &mut r.active), ("Not focused", &mut r.inactive)] {
                            ui.add(Text::new(label).px(11.5).tone(Tone::Secondary));
                            let mut pct = (*value * 100.0).round();
                            let s = ui
                                .add(Slider::new(&mut pct, 20.0..=100.0).step(1.0).width(110.0).name(label));
                            ui.add_sized([44.0, 22.0], Text::new(format!("{pct:.0} %")).px(11.5).mono());
                            if s.changed() {
                                *value = pct / 100.0;
                            }
                            dirty |= s.drag_stopped() || (s.changed() && !s.dragged());
                        }
                        dirty |= ui.add(Checkbox::new(&mut r.blur, "Blur")).changed();
                        if ui.add(IconButton::new("✕").size(24.0).ghost().tooltip("Remove")).clicked() {
                            remove = Some(i);
                        }
                    });
                });
                ui.add_space(4.0);
            }
            if let Some(i) = remove {
                self.rules.remove(i);
                dirty = true;
            }
            if dirty {
                self.save_rules(services);
            }
        });
        ui.add_space(6.0);
        if !self.classes.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.add(Text::new("Open now:").px(11.5).tone(Tone::Muted));
                let free: Vec<String> = self
                    .classes
                    .iter()
                    .filter(|c| !self.rules.iter().any(|r| &r.cls == *c))
                    .cloned()
                    .collect();
                for c in free.into_iter().take(14) {
                    if ui.add(Button::ghost(&c)).clicked() {
                        self.add(&c, services);
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                TextInput::new(&mut self.new_class)
                    .hint("Window class, e.g. kitty")
                    .width(300.0)
                    .name("Window class"),
            );
            if ui.add(Button::primary("Add app")).clicked() {
                let class = self.new_class.clone();
                self.add(&class, services);
            }
            let text = match self.picking {
                None => "Add the app I click next".to_owned(),
                Some(since) => {
                    let left = PICK_TIME.saturating_sub(since.elapsed()).as_secs_f32();
                    ui.ctx().request_repaint_after(Duration::from_secs_f32((left.fract()).max(0.05)));
                    format!("Click a window… {:.0} s", left.ceil())
                }
            };
            let pick = ui.add_enabled(self.picking.is_none() && live, Button::new(&text));
            crate::widgets::tip(
                pick.clone(),
                "Click any window within 5 seconds and it is added to the list",
            );
            if pick.clicked() {
                self.picking = Some(Instant::now());
                self.status.clear();
                let inbox = inbox.clone();
                std::thread::spawn(move || inbox.push(Cmd::Picked(wait_for_click())));
            }
            if ui.add(Button::new("Apply now")).clicked() {
                self.apply(services);
            }
        });
        if !self.status.is_empty() {
            muted(ui, &self.status, 11.0);
        }
    }

    fn every_card(&mut self, ui: &mut Ui, services: &Services, notes: &ThemeNotes) {
        let mut dirty = false;
        card(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(crate::text::caps("Every other app").px(10.5).spacing(0.14).tone(Tone::Accent));
            dirty |= ui
                .add(Checkbox::new(
                    &mut self.every_on,
                    "Change how see-through every app without its own row below is",
                ))
                .changed();
            ui.add_enabled_ui(self.every_on, |ui| {
                for (label, value) in [
                    ("Focused (the mouse is on it)", &mut self.every_active),
                    ("Not focused", &mut self.every_inactive),
                ] {
                    ui.horizontal(|ui| {
                        crate::widgets::label_column(ui, 240.0, Text::new(label).px(12.5));
                        let s = ui.add(Slider::new(value, 20.0..=100.0).step(1.0).width(260.0).name(label));
                        ui.add(Text::new(format!("{:.0}", *value)).px(12.0).mono());
                        dirty |= s.drag_stopped() || (s.changed() && !s.dragged());
                    });
                }
            });
            let note = if notes.glass.is_empty() {
                "A theme can have its own every-app and blur settings: theme editor \u{2192} Glass."
                    .to_owned()
            } else {
                format!(
                    "The theme {} has its own every-app and blur settings (theme editor \u{2192} Glass), so those are used while it is on.",
                    notes.active_name
                )
            };
            muted(ui, &note, 11.0);
        });
        if dirty {
            self.save_every(services);
        }
    }
}
