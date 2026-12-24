//! Game mode: one switch for the fastest settings while you play, what it does, and the three lists of apps
//! (start by itself, lower the priority, close). Everything it changes goes back when it stops.

use std::collections::HashMap;

use egui::{Rect, Sense, Ui, vec2};
use serde_json::Value;

use super::apps::{App, Icons, draw_icon};
use crate::system::pages::{heading, hint, scroll_page, split_row, wide_card};
use crate::text::Text;
use crate::theme::Tokens;
use crate::widgets::{Button, Checkbox, menu};

/// The lists: key in `game`, title and hint.
pub const LISTS: &[(&str, &str, &str)] = &[
    (
        "auto",
        "Start by itself when one of these runs",
        "Game mode turns on when the app starts and off when the last one closes. Steam games, Minecraft (java), Roblox…",
    ),
    (
        "lower",
        "Lower the priority of these",
        "Browsers, Discord, launchers: they keep running but give way to the game.",
    ),
    (
        "close",
        "Close these when Game mode starts",
        "Asked politely to quit, like clicking ✕. They don't come back by themselves.",
    ),
];

/// The page's own state: the name picked in each list.
#[derive(Debug, Default)]
pub struct State {
    selected: HashMap<&'static str, String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Toggle,
    Choice(&'static str, bool),
    Add(&'static str, String),
    Remove(&'static str, String),
    /// "+ Running app" before the list of running apps is known.
    NeedApps,
    /// "Type a name…".
    Type(&'static str),
}

/// What the switch at the top says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub on: bool,
    pub auto: bool,
    /// Stopped by hand while a game that starts it is still running.
    pub held: bool,
}

fn choices() -> Vec<(&'static str, &'static str)> {
    let mut out = vec![
        ("power", "Switch to the fastest power mode"),
        (
            "effects",
            if cfg!(windows) {
                "Turn off transparency and animations, turn on Windows Game Mode"
            } else {
                "Turn off desktop animations, blur and shadows"
            },
        ),
        ("hud", "Show the gaming HUD"),
    ];
    if cfg!(not(windows)) {
        out.push(("dnd", "Do not disturb (no notification pop-ups)"));
        out.push(("free_memory", "Free cached memory first (asks for your password)"));
    }
    out
}

/// A running app's short name for the lists: the script for `python · bot.py`.
pub fn short_name(app: &App) -> String {
    let name = app.name();
    name.rsplit_once(" · ").map_or(name, |(_, s)| s).to_owned()
}

#[allow(clippy::too_many_arguments)]
pub fn page(
    ui: &mut Ui,
    rect: Rect,
    game: &Value,
    status: Status,
    apps: Option<&[App]>,
    state: &mut State,
    icons: &mut Icons,
    tokens: &Tokens,
) -> Vec<Act> {
    let mut acts = Vec::new();
    let sub =
        "One switch for the fastest settings while you play. Everything it changes goes back when it stops.";
    scroll_page(ui, rect, "perf-game", "Game mode", sub, |ui| {
        wide_card(ui, |ui| {
            let text = if status.on { "🎮  Game mode is on" } else { "Game mode is off" };
            split_row(
                ui,
                |ui| {
                    ui.add(Text::new(text).px(15.0).semibold());
                },
                |ui| {
                    let label = if status.on { "Stop Game mode" } else { "Start Game mode" };
                    if ui.add(Button::primary(label).min_width(170.0)).clicked() {
                        acts.push(Act::Toggle);
                    }
                },
            );
            let mut sub = String::new();
            if status.auto {
                sub.push_str("Started by itself because a game from the list is running. ");
            }
            sub.push_str(if status.on {
                "Stop it to put everything back."
            } else if status.held {
                "Stopped by you. It starts by itself again the next time the game is opened."
            } else {
                "It can also be switched with a key: Settings → Performance."
            });
            hint(ui, &sub);
        });
        heading(ui, "What it does");
        wide_card(ui, |ui| {
            for (key, text) in choices() {
                let mut on = game[key].as_bool().unwrap_or(false);
                if ui.add(Checkbox::new(&mut on, text)).changed() {
                    acts.push(Act::Choice(key, on));
                }
            }
        });
        for (key, title, help) in LISTS {
            name_list(ui, key, title, help, game, apps, state, icons, tokens, &mut acts);
        }
    });
    acts
}

#[allow(clippy::too_many_arguments)]
fn name_list(
    ui: &mut Ui,
    key: &'static str,
    title: &str,
    help: &str,
    game: &Value,
    apps: Option<&[App]>,
    state: &mut State,
    icons: &mut Icons,
    tokens: &Tokens,
    acts: &mut Vec<Act>,
) {
    let names = lum_perf::watch::names(&game[key]);
    wide_card(ui, |ui| {
        ui.add(Text::new(title).px(13.0).medium());
        hint(ui, help);
        let frame = egui::Frame::new()
            .fill(tokens.p.bg_frame)
            .stroke(egui::Stroke::new(1.0, tokens.p.border))
            .corner_radius(tokens.rs())
            .inner_margin(4);
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.set_min_height(60.0);
            egui::ScrollArea::vertical().id_salt(("perf-game-list", key)).max_height(102.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for name in &names {
                    let picked = state.selected.get(key) == Some(name);
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
                    response
                        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, picked, name));
                    if picked {
                        ui.painter().rect_filled(rect, tokens.rs(), tokens.p.primary_muted);
                    } else if response.hovered() {
                        ui.painter().rect_filled(rect, tokens.rs(), tokens.p.bg_card_hover);
                    }
                    let meta = std::sync::Arc::new(lum_perf::ProcMeta {
                        name: name.clone(),
                        proc: name.clone(),
                        ..lum_perf::ProcMeta::default()
                    });
                    let icon = icons.get(ui.ctx(), &meta, 0);
                    let at = Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(16.0, 16.0));
                    draw_icon(ui.painter(), at, icon.as_ref(), name, tokens);
                    ui.painter().text(
                        rect.left_center() + vec2(30.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        name,
                        tokens.font(13.0, crate::fonts::Weight::Regular, false),
                        tokens.p.text_primary,
                    );
                    if response.clicked() {
                        state.selected.insert(key, name.clone());
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            let add = ui.add(Button::new("+ Running app").menu());
            match apps {
                Some(apps) if !apps.is_empty() => {
                    egui::Popup::menu(&add).show(|ui| {
                        ui.set_min_width(220.0);
                        egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                            let mut by_memory: Vec<&App> = apps.iter().collect();
                            by_memory.sort_by_key(|a| std::cmp::Reverse(a.mem));
                            for app in by_memory.into_iter().take(40) {
                                let name = short_name(app);
                                if menu::item(ui, &name).clicked() {
                                    acts.push(Act::Add(key, name));
                                }
                            }
                        });
                    });
                }
                _ => {
                    if add.clicked() {
                        acts.push(Act::NeedApps);
                    }
                    egui::Popup::menu(&add).show(|ui| {
                        ui.set_min_width(220.0);
                        hint(ui, "Reading the running apps…");
                    });
                }
            }
            if ui.add(Button::new("Type a name…")).clicked() {
                acts.push(Act::Type(key));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add(Button::new("Remove")).clicked()
                    && let Some(name) = state.selected.remove(key)
                {
                    acts.push(Act::Remove(key, name));
                }
            });
        });
    });
}
