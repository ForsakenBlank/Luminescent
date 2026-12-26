//! Caelestia look (shell settings, the extras) and glass (how see-through every app and Luminescent's own
//! windows are).

use egui::{Id, Ui};
use lum_desktop::caelestia::look::{self, EXTRAS, MirrorState, OPTIONS, PRESETS};
use serde_json::{Value, json};

use super::super::pages::{card, head};
use super::super::{Ask, EditorOut, ThemeEditor};
use super::{Current, Kind, note, put, set_row};
use crate::dialog::AskDialog;
use crate::text::{hint, label};
use crate::theme::Tone;
use crate::themes::{EditorAsk, Env};
use crate::widgets::{Button, Checkbox, tip};

/// The extras' rows: key, label, kind, what it is when the theme leaves it alone.
fn extra_rows() -> Vec<(&'static str, &'static str, Kind, Value)> {
    let mut rows: Vec<(&str, &str, Kind, Value)> = EXTRAS
        .iter()
        .map(|(key, text, kind)| {
            let (kind, default) = match *kind {
                "blur" => (Kind::Percent { lo: 0.0 }, json!(1.0)),
                _ => (Kind::Image, json!("")),
            };
            (*key, *text, kind, default)
        })
        .collect();
    rows.push(("glow", "A glow around the panels in the theme's accent", Kind::Bool, json!(false)));
    rows.push(("glow_strength", "How strong the glow is", Kind::Percent { lo: 0.0 }, json!(0.5)));
    rows
}

impl ThemeEditor {
    pub(super) fn caelestia_look(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut EditorOut) {
        head(
            ui,
            "Caelestia look",
            "How the Caelestia shell looks with this theme, besides its colours. Change a setting, or pin it, to have the theme set it; whatever is faint stays as it is, or goes back to what it was before another theme changed it.",
        );
        let Some(now) = env.now else {
            ui.add(hint("Reading Caelestia's settings…").px(12.0));
            return;
        };
        if !now.shell_found {
            ui.add(
                label("Caelestia's shell.json was not found (is Caelestia installed?).")
                    .px(12.0)
                    .tone(Tone::Secondary)
                    .wrap(),
            );
            return;
        }
        card(ui, "QUICK START", "", |ui| {
            ui.horizontal_wrapped(|ui| {
                for preset in PRESETS {
                    if tip(ui.add(Button::new(preset.name)), preset.about).clicked() {
                        let values = preset.values();
                        self.edit_part(&["caelestia", "shell"], |d| d.extend(values));
                    }
                }
            });
            note(ui, "Sets a few of the settings below. The others stay as they are.");
        });
        let shell = self.part(&["caelestia", "shell"]);
        for group in OPTIONS {
            let mut changes: Vec<(&str, Value)> = Vec::new();
            card(ui, group.title, "", |ui| {
                for row in group.rows {
                    let field = format!("caelestia/shell/{}", row.key);
                    let set = look::lookup(&now.shell, row.key);
                    let default = look::default_of(row.key).filter(|_| set.is_none());
                    // a key that is not in shell.json was shown (and, once ticked, set) as the least it can be
                    let current = Current { value: set.or(default.as_ref()), is_default: set.is_none() };
                    if let Some(v) = set_row(
                        ui,
                        row.label,
                        row.kind.into(),
                        shell.get(row.key),
                        current,
                        "",
                        &field,
                        &mut out.files,
                    ) {
                        changes.push((row.key, v));
                    }
                }
            });
            if !changes.is_empty() {
                self.edit_part(&["caelestia", "shell"], |d| {
                    for (k, v) in changes {
                        put(d, k, v);
                    }
                });
            }
        }
        self.extras_card(ui, env, now.mirror, out);
        card(ui, "TRY IT", "", |ui| {
            let lock = Button::new("Lock the screen now");
            if tip(
                ui.add(lock),
                "Caelestia's lock screen, the one after a while away. Your password unlocks it.",
            )
            .clicked()
            {
                let dialog = AskDialog::confirm(
                    Id::unique("theme-editor-ask"),
                    "Lock the screen",
                    "Lock the screen now? Type your password to come back.",
                    "Lock",
                    "Cancel",
                    false,
                );
                self.ask = Some((Ask::Lock, dialog));
            }
            note(ui, "Save first: the lock screen shows the theme that is applied.");
        });
    }

    fn extras_card(&mut self, ui: &mut Ui, env: &Env<'_>, mirror: Option<MirrorState>, out: &mut EditorOut) {
        let extras = self.part(&["caelestia", "extras"]);
        let mut changes: Vec<(&str, Value)> = Vec::new();
        card(
            ui,
            "EXTRAS",
            "Caelestia has no setting for these, so Luminescent adds them with a patched copy of a few of its files (in ~/.config/quickshell/caelestia, made of links to everything else; Caelestia's own files are never changed). Turning them on or off restarts Caelestia once.",
            |ui| {
                let on = env.desktop.extras;
                if mirror == Some(MirrorState::Foreign) {
                    ui.add(
                        label("~/.config/quickshell/caelestia is your own copy of the shell, so Luminescent leaves it alone and the extras are off.")
                            .px(11.5)
                            .tone(Tone::Secondary)
                            .wrap(),
                    );
                } else {
                    let state = if on && mirror == Some(MirrorState::On) {
                        "The extras are on."
                    } else {
                        "The extras are off: these settings are saved with the theme and show once they are on."
                    };
                    ui.add(label(state).px(11.5).tone(Tone::Secondary).wrap());
                    let text = if on { "Turn the extras off" } else { "Turn the extras on" };
                    if ui.add(Button::new(text)).clicked() {
                        let want = !on;
                        let what = if want {
                            "Luminescent makes ~/.config/quickshell/caelestia (links to Caelestia's files plus a few patched copies) and restarts Caelestia once."
                        } else {
                            "Luminescent removes its ~/.config/quickshell/caelestia and restarts Caelestia once, so it runs exactly as installed."
                        };
                        let dialog = AskDialog::confirm(
                            Id::unique("theme-editor-ask"),
                            "Caelestia extras",
                            &format!("{what} Go ahead?"),
                            "Do it",
                            "Cancel",
                            false,
                        );
                        self.ask = Some((Ask::Extras(want), dialog));
                    }
                }
                for (key, text, kind, default) in extra_rows() {
                    let field = format!("caelestia/extras/{key}");
                    if let Some(v) =
                        set_row(ui, text, kind, extras.get(key), Some(&default), "", &field, &mut out.files)
                    {
                        changes.push((key, v));
                    }
                }
                if !env.desktop.glow {
                    super::note(
                        ui,
                        "The glow is switched off in Settings (Caelestia & Glass), so it does not show.",
                    );
                } else if env.desktop.performance_mode {
                    super::note(ui, "Performance mode is on, so the glow does not show.");
                }
            },
        );
        if !changes.is_empty() {
            self.edit_part(&["caelestia", "extras"], |d| {
                for (k, v) in changes {
                    put(d, k, v);
                }
            });
        }
    }

    pub(super) fn glass(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut EditorOut) {
        head(
            ui,
            "Glass",
            "How see-through every app and Luminescent's own windows are with this theme, and how strong the blur behind them is. Apps with a row of their own in Caelestia & Glass keep it.",
        );
        let d = &env.desktop;
        let g = self.part(&["glass"]);
        let mut changes: Vec<(&str, Value)> = Vec::new();
        card(ui, "EVERY APP", "", |ui| {
            for (key, text, current) in [
                ("active", "Focused (the mouse is on it)", d.all_active),
                ("inactive", "Not focused", d.all_inactive),
            ] {
                let current = json!(if current > 0.0 { current } else { 1.0 });
                if let Some(v) = set_row(
                    ui,
                    text,
                    Kind::Percent { lo: 0.2 },
                    g.get(key),
                    Some(&current),
                    "",
                    key,
                    &mut out.files,
                ) {
                    changes.push((key, v));
                }
            }
        });
        card(
            ui,
            "LUMINESCENT'S OWN WINDOWS",
            "Glass blurs what is behind a window and lets it show through. Faint settings use the default for every theme.",
            |ui| {
                if let Some(v) = set_row(
                    ui,
                    "Glass on Luminescent's windows",
                    Kind::Bool,
                    g.get("luminescent"),
                    Some(&json!(d.panel_glass)),
                    "",
                    "luminescent",
                    &mut out.files,
                ) {
                    changes.push(("luminescent", v));
                }
                let own_list = g.get("parts").and_then(Value::as_array);
                let mut own = own_list.is_some();
                let parts: Vec<String> = match own_list {
                    Some(list) => list.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
                    None => d.glass_parts.clone(),
                };
                let mut new_parts = parts.clone();
                let mut parts_changed =
                    ui.add(Checkbox::new(&mut own, "Which windows (for this theme)")).changed();
                ui.add_enabled_ui(own, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(24.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for (kind, text) in crate::glass::PARTS {
                                let mut tick = new_parts.iter().any(|p| p == kind);
                                if ui.add(Checkbox::new(&mut tick, text)).changed() {
                                    parts_changed = true;
                                    new_parts.retain(|p| p != kind);
                                    if tick {
                                        new_parts.push(kind.to_owned());
                                    }
                                }
                            }
                        });
                    });
                });
                if parts_changed {
                    // in the order of the list, as the Python app keeps them
                    let ordered: Vec<Value> = crate::glass::PARTS
                        .iter()
                        .filter(|(k, _)| new_parts.iter().any(|p| p == k))
                        .map(|(k, _)| json!(k))
                        .collect();
                    changes.push(("parts", if own { Value::Array(ordered) } else { Value::Null }));
                }
                if let Some(v) = set_row(
                    ui,
                    "How solid their background is",
                    Kind::Percent { lo: 0.2 },
                    g.get("amount"),
                    Some(&json!(d.glass_amount)),
                    "",
                    "amount",
                    &mut out.files,
                ) {
                    changes.push(("amount", v));
                }
                let make = Button::ghost("Make these the default for every theme");
                if tip(ui.add(make), "Themes that do not pick their own glass use these").clicked() {
                    if let Some(on) = g.get("luminescent").and_then(Value::as_bool) {
                        self.asks.push(EditorAsk::Setting("ui.panel_glass".into(), json!(on)));
                    }
                    if let Some(list) = g.get("parts").filter(|v| v.is_array()) {
                        self.asks.push(EditorAsk::Setting("ui.glass_parts".into(), list.clone()));
                    }
                    if let Some(amount) = g.get("amount").and_then(Value::as_f64) {
                        self.asks.push(EditorAsk::Setting("ui.glass_amount".into(), json!(amount)));
                    }
                    self.asks.push(EditorAsk::Notify(
                        "Glass".into(),
                        "Saved as the default for every theme that does not pick its own.".into(),
                    ));
                }
            },
        );
        card(
            ui,
            "BLUR STRENGTH (THE WHOLE DESKTOP)",
            "Hyprland has one blur strength for everything it blurs (apps, Caelestia and Luminescent's glass windows alike); it can only turn blur on or off per window. So these change it everywhere while this theme is on.",
            |ui| {
                for (key, text, lo, hi, current) in [
                    ("blur_size", "Size", 1, 30, d.blur_size),
                    ("blur_passes", "Passes", 1, 6, d.blur_passes),
                ] {
                    let current = json!(if current > 0 { current } else { lo });
                    if let Some(v) = set_row(
                        ui,
                        text,
                        Kind::Int { lo, hi },
                        g.get(key),
                        Some(&current),
                        "",
                        key,
                        &mut out.files,
                    ) {
                        changes.push((key, v));
                    }
                }
            },
        );
        if !changes.is_empty() {
            self.edit_part(&["glass"], |d| {
                for (k, v) in changes {
                    put(d, k, v);
                }
            });
        }
    }
}
