//! Window borders: the line Hyprland draws around every app's window, per theme.

use egui::Ui;
use lum_theme::{Rgb, Role};
use serde_json::{Map, Value, json};

use super::super::ThemeEditor;
use super::super::pages::{card, head};
use super::{note, put};
use crate::picker::{ColourDialog, Picked, swatch};
use crate::themes::Env;
use crate::widgets::{Button, Checkbox, Slider, tip};

impl ThemeEditor {
    pub(super) fn borders(&mut self, ui: &mut Ui, picker: &mut ColourDialog, env: &Env<'_>) {
        head(
            ui,
            "Window borders",
            "The line around every app's window: one colour (or two in a gradient) for the window you're using, another for the rest. Left unticked, Hyprland's own colours stay.",
        );
        let b = self.part(&["borders"]);
        let base = self.palette();
        let (now_active, now_inactive) =
            env.now.map(|n| (n.border_active.clone(), n.border_inactive.clone())).unwrap_or_default();
        let fallback = |list: &[String], i: usize, role: Role| {
            list.get(i).and_then(|c| Rgb::parse(c)).unwrap_or_else(|| base.get(role))
        };
        let mut changes: Vec<(&str, Value)> = Vec::new();
        card(ui, "THE WINDOW YOU'RE USING", "", |ui| {
            changes.extend(self.border_row(
                ui,
                picker,
                &b,
                "active",
                "Colour",
                fallback(&now_active, 0, Role::Primary),
            ));
            changes.extend(self.border_row(
                ui,
                picker,
                &b,
                "active2",
                "Second colour (a gradient)",
                fallback(&now_active, 1, Role::PrimaryText),
            ));
            if has(&b, "active") && has(&b, "active2") {
                ui.horizontal(|ui| {
                    ui.add(crate::text::label("Gradient angle").px(12.0));
                    let mut angle = b.get("angle").and_then(Value::as_f64).unwrap_or(45.0);
                    if ui
                        .add(
                            Slider::new(&mut angle, 0.0..=359.0)
                                .step(1.0)
                                .width(170.0)
                                .name("Gradient angle"),
                        )
                        .changed()
                    {
                        changes.push(("angle", json!(angle as i64)));
                    }
                    ui.add(crate::text::mono(format!("{}°", angle as i64)).px(11.5));
                });
            }
        });
        card(ui, "EVERY OTHER WINDOW", "", |ui| {
            changes.extend(self.border_row(
                ui,
                picker,
                &b,
                "inactive",
                "Colour",
                fallback(&now_inactive, 0, Role::Border),
            ));
        });
        let mut fill: Option<Map<String, Value>> = None;
        ui.horizontal(|ui| {
            let use_theme = Button::ghost("Use this theme's colours");
            if tip(
                ui.add(use_theme),
                "The accent for the window you're using, the theme's border colour for the rest",
            )
            .clicked()
            {
                let mut m = Map::new();
                m.insert("active".into(), json!(base.get(Role::Primary).hex()));
                m.insert("active2".into(), json!(base.get(Role::PrimaryText).hex()));
                m.insert("angle".into(), b.get("angle").cloned().unwrap_or(json!(45)));
                m.insert("inactive".into(), json!(base.get(Role::Border).hex()));
                fill = Some(m);
            }
            let keep = Button::ghost("Keep Hyprland's own");
            if tip(ui.add(keep), "Untick everything: your Hyprland config's colours stay").clicked() {
                fill = Some(Map::new());
            }
        });
        note(
            ui,
            "Changes show on your windows when you save the theme while it's the active one. Turning Luminescent off puts Hyprland's own colours back.",
        );
        if let Some(m) = fill {
            self.edit_part(&["borders"], |d| *d = m);
        } else if !changes.is_empty() {
            self.edit_part(&["borders"], |d| {
                for (k, v) in changes {
                    put(d, k, v);
                }
                if has(d, "active2") && !d.contains_key("angle") {
                    d.insert("angle".into(), json!(45));
                }
            });
        }
    }

    /// One colour: ticked, the theme sets it. Gives back the change when there is one.
    fn border_row(
        &mut self,
        ui: &mut Ui,
        picker: &mut ColourDialog,
        b: &Map<String, Value>,
        key: &'static str,
        text: &str,
        fallback: Rgb,
    ) -> Option<(&'static str, Value)> {
        let set = b.get(key).and_then(Value::as_str).and_then(Rgb::parse_strict);
        let mut on = set.is_some();
        let shown = set.unwrap_or(fallback);
        let mut out = None;
        ui.horizontal(|ui| {
            let room = (ui.available_width() - 150.0).max(120.0);
            ui.scope(|ui| {
                ui.set_width(room);
                if ui.add(Checkbox::new(&mut on, text)).changed() {
                    out = Some((key, if on { json!(shown.hex()) } else { Value::Null }));
                }
            });
            ui.add_enabled_ui(on, |ui| {
                let title = format!("Window borders: {text}");
                if swatch(ui, Some(&Picked::Colour(shown)), "", 130.0, &title).clicked() {
                    self.pick_optional(
                        picker,
                        format!("editor:border:{key}"),
                        &title,
                        Picked::Colour(shown),
                        true,
                    );
                }
            });
        });
        out
    }
}

fn has(b: &Map<String, Value>, key: &str) -> bool {
    b.get(key).and_then(Value::as_str).is_some_and(|s| !s.is_empty())
}
