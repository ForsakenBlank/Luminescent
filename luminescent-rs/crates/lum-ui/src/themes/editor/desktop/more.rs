//! The mouse cursor, cava's and cmatrix's colours and the GIF speed outside Luminescent, per theme.

use egui::{Id, Ui};
use lum_desktop::cava::MAX_STEPS;
use lum_desktop::cursor::DEFAULT_SIZE;
use lum_theme::{Rgb, Role};
use serde_json::{Value, json};

use super::super::pages::{card, head};
use super::super::{EditorOut, ThemeEditor};
use super::{Kind, note, put, row_label, set_row};
use crate::picker::{ColourDialog, Picked, swatch};
use crate::themes::Env;
use crate::widgets::{Button, Checkbox, Combo, IconButton, SpinBox, tip};

impl ThemeEditor {
    pub(super) fn more(
        &mut self,
        ui: &mut Ui,
        picker: &mut ColourDialog,
        env: &Env<'_>,
        out: &mut EditorOut,
    ) {
        head(
            ui,
            "Cursor and more",
            "The mouse cursor, the colours of cava and cmatrix in the terminal, and how fast GIFs play on the desktop. Every file Luminescent changes for these is backed up first and put back when a theme stops using it.",
        );
        self.cursor_card(ui, picker, env);
        self.cava_card(ui, env);
        self.cmatrix_card(ui, picker, env);
        self.gif_card(ui, env, out);
    }

    fn cursor_card(&mut self, ui: &mut Ui, picker: &mut ColourDialog, env: &Env<'_>) {
        let c = self.part(&["cursor"]);
        let mut changes: Vec<(&str, Value)> = Vec::new();
        let mut clear = false;
        card(
            ui,
            "MOUSE CURSOR",
            if cfg!(windows) {
                "One of the cursor schemes of Control Panel, and its size."
            } else {
                "A cursor theme from ~/.local/share/icons or /usr/share/icons, its size, and a colour if you like: a coloured copy is made in ~/.local/share/icons. Hyprland and GTK apps use it."
            },
            |ui| {
                if !env.desktop.theme_cursor {
                    note(
                        ui,
                        "Themes changing the cursor is off in Settings (Overlay & Interface), so this is only saved.",
                    );
                }
                let installed = env.now.map(|n| n.cursors.clone()).unwrap_or_default();
                let mut names = vec!["Keep the desktop's own".to_owned()];
                names.extend(installed.iter().cloned());
                let theme = c.get("theme").and_then(Value::as_str).unwrap_or_default();
                if !theme.is_empty() && !installed.iter().any(|n| n == theme) {
                    names.push(format!("{theme} (not installed)"));
                }
                let mut at = if theme.is_empty() {
                    0
                } else {
                    installed.iter().position(|n| n == theme).map_or(names.len() - 1, |i| i + 1)
                };
                ui.horizontal(|ui| {
                    row_label(ui, "Cursor");
                    if ui
                        .add(Combo::new(Id::unique("theme-editor-cursor"), &mut at, &names).width(280.0))
                        .changed()
                    {
                        if at == 0 {
                            clear = true;
                        } else if let Some(name) = installed.get(at - 1) {
                            changes.push(("theme", json!(name)));
                        }
                    }
                });
                ui.add_enabled_ui(!theme.is_empty(), |ui| {
                    ui.horizontal(|ui| {
                        row_label(ui, "Size");
                        let mut size = c.get("size").and_then(Value::as_f64).unwrap_or(DEFAULT_SIZE as f64);
                        if ui
                            .add(SpinBox::new(&mut size, 8.0..=256.0).width(96.0).name("Cursor size"))
                            .changed()
                        {
                            changes.push(("size", json!(size as i64)));
                        }
                    });
                    if !cfg!(windows) {
                        let set = c.get("colour").and_then(Value::as_str).and_then(Rgb::parse_strict);
                        ui.horizontal(|ui| {
                            row_label(ui, "Colour");
                            let title = "Cursor colour";
                            if swatch(ui, set.map(Picked::Colour).as_ref(), "Its own", 130.0, title).clicked()
                            {
                                let start = set.unwrap_or_else(|| self.palette().get(Role::Primary));
                                self.pick_optional(
                                    picker,
                                    "editor:cursor:colour".into(),
                                    title,
                                    Picked::Colour(start),
                                    set.is_some(),
                                );
                            }
                            let back = IconButton::close()
                                .size(22.0)
                                .font_px(10.0)
                                .ghost()
                                .tooltip("Its own colours");
                            if ui.add(back).clicked() {
                                changes.push(("colour", Value::Null));
                            }
                        });
                    }
                });
            },
        );
        if clear {
            self.edit_part(&[], |t| {
                t.shift_remove("cursor");
            });
        } else if !changes.is_empty() {
            self.edit_part(&["cursor"], |d| {
                for (k, v) in changes {
                    put(d, k, v);
                }
            });
        }
    }

    fn cava_card(&mut self, ui: &mut Ui, env: &Env<'_>) {
        let c = self.part(&["cava"]);
        let mut changes: Vec<(&str, Value)> = Vec::new();
        card(
            ui,
            "CAVA",
            "The music bars in the terminal, in the theme's accent. Only the [color] part of ~/.config/cava/config is changed (a copy goes to data/desktop-backups first), and running cava picks it up at once.",
            |ui| {
                if !env.desktop.theme_cava {
                    note(
                        ui,
                        "Themes colouring cava is off in Settings (Overlay & Interface), so this is only saved.",
                    );
                } else if env.now.is_some_and(|n| !n.cava_config) {
                    note(
                        ui,
                        "cava has no config file yet (~/.config/cava/config), so there is nothing to colour.",
                    );
                }
                let mut on = c.get("on").and_then(Value::as_bool).unwrap_or(false);
                if ui.add(Checkbox::new(&mut on, "Colour cava with this theme")).changed() {
                    changes.push(("on", json!(on)));
                }
                ui.add_enabled_ui(on, |ui| {
                    ui.horizontal(|ui| {
                        row_label(ui, "Gradient steps (0: one colour)");
                        let mut steps = c.get("steps").and_then(Value::as_f64).unwrap_or(0.0);
                        let spin = SpinBox::new(&mut steps, 0.0..=MAX_STEPS as f64)
                            .width(96.0)
                            .name("Gradient steps");
                        if ui.add(spin).changed() {
                            changes.push(("steps", json!(steps as i64)));
                        }
                    });
                    let mut bg = c.get("background").and_then(Value::as_bool).unwrap_or(false);
                    if ui.add(Checkbox::new(&mut bg, "The theme's background behind the bars")).changed() {
                        changes.push(("background", json!(bg)));
                    }
                });
            },
        );
        if !changes.is_empty() {
            self.edit_part(&["cava"], |d| {
                for (k, v) in changes {
                    put(d, k, v);
                }
            });
        }
    }

    fn cmatrix_card(&mut self, ui: &mut Ui, picker: &mut ColourDialog, env: &Env<'_>) {
        let set = self.part(&["cmatrix"]).get("colour").and_then(Value::as_str).and_then(Rgb::parse_strict);
        let mut change: Option<Value> = None;
        card(
            ui,
            "CMATRIX",
            "The falling letters in a colour of your choice. cmatrix only knows eight colours, so in kitty Luminescent lends it the colour for as long as it runs; elsewhere it gets the nearest of its own.",
            |ui| {
                if !env.desktop.theme_cmatrix {
                    note(
                        ui,
                        "Themes colouring cmatrix is off in Settings (Overlay & Interface), so this is only saved.",
                    );
                }
                ui.horizontal(|ui| {
                    row_label(ui, "Colour");
                    let title = "cmatrix colour";
                    if swatch(ui, set.map(Picked::Colour).as_ref(), "As it is", 130.0, title).clicked() {
                        let start = set.unwrap_or_else(|| self.palette().get(Role::Primary));
                        self.pick_optional(
                            picker,
                            "editor:cmatrix:colour".into(),
                            title,
                            Picked::Colour(start),
                            set.is_some(),
                        );
                    }
                    if tip(ui.add(Button::ghost("The accent")), "The theme's accent colour").clicked() {
                        change = Some(json!(self.palette().get(Role::Primary).hex()));
                    }
                    let back = IconButton::close()
                        .size(22.0)
                        .font_px(10.0)
                        .ghost()
                        .tooltip("Leave cmatrix as it is");
                    if ui.add(back).clicked() {
                        change = Some(Value::Null);
                    }
                });
            },
        );
        if let Some(v) = change {
            self.edit_part(&["cmatrix"], |d| put(d, "colour", v));
        }
    }

    fn gif_card(&mut self, ui: &mut Ui, env: &Env<'_>, out: &mut EditorOut) {
        let value = self.t.0.get("gif_speed").cloned();
        let mut change = None;
        card(
            ui,
            "GIF SPEED ON THE DESKTOP",
            "How fast a GIF wallpaper and the Caelestia extras' pictures play with this theme. Left alone: the GIF speed in Settings (Appearance).",
            |ui| {
                if !env.desktop.gif_speed_desktop {
                    note(
                        ui,
                        "\"GIF speed for the wallpaper and Caelestia too\" is off in Settings (Appearance), so wallpapers play as made.",
                    );
                }
                let current = json!(env.desktop.gif_speed);
                change = set_row(
                    ui,
                    "Its own GIF speed (0: paused)",
                    Kind::Real { lo: 0.0, hi: 4.0, step: 0.25 },
                    value.as_ref(),
                    Some(&current),
                    "",
                    "gif_speed",
                    &mut out.files,
                );
            },
        );
        if let Some(v) = change {
            self.edit_part(&[], |t| put(t, "gif_speed", v));
        }
    }
}
