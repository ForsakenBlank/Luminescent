//! Boost: the settings that trade speed against heat, noise and battery, grouped as `perftweaks.GROUPS`, and
//! cleaning up (freeing the file cache, emptying the thumbnail cache). Reading and changing them happens on a
//! worker thread; the module owns that and hands this page what it found.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Rect, Ui};
use lum_perf::format::bytes;
use lum_perf::tweaks::{GROUPS, Kind, Tweak, Val};

use super::pages::{heading, hint, scroll_page, split_row, wide_card};
use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::{Button, Checkbox, Combo, Slider, tip};

/// A slider waits this long after the last move before it changes the setting: a password prompt per tick
/// would be awful.
const SETTLE: Duration = Duration::from_millis(600);

#[derive(Debug, Default)]
pub struct State {
    /// `None` while the settings are being read.
    pub tweaks: Option<Vec<Tweak>>,
    /// The folders Clean up can empty, with their size once it is known.
    pub places: Vec<(&'static str, PathBuf, Option<u64>)>,
    /// Sliders that moved and have not been sent yet: key, value and when it last moved.
    sliders: HashMap<String, (f64, Instant)>,
}

impl State {
    /// Shows what a setting is now (after a change went through, or was refused and read again).
    pub fn put(&mut self, key: &str, value: Option<Val>) {
        if let Some(t) = self.tweaks.iter_mut().flatten().find(|t| t.key == key) {
            t.value = value;
        }
    }

    /// Sliders that have been still long enough: their changes are due. The module asks every frame, so a
    /// change is not lost when the page is left right after moving one.
    pub fn settled(&mut self, now: Instant) -> Vec<Act> {
        let due: Vec<String> = self
            .sliders
            .iter()
            .filter(|(_, (_, at))| now.duration_since(*at) >= SETTLE)
            .map(|(k, _)| k.clone())
            .collect();
        let mut acts = Vec::new();
        for key in due {
            let Some((value, _)) = self.sliders.remove(&key) else { continue };
            let label = self
                .tweaks
                .iter()
                .flatten()
                .find(|t| t.key == key)
                .map(|t| t.label.clone())
                .unwrap_or_default();
            let value = Val::Int(value.round() as i64);
            self.put(&key, Some(value.clone()));
            acts.push(Act::Set { key, label, value });
        }
        acts
    }

    /// When the next slider settles, so the module can ask for a frame then.
    pub fn next_settle(&self, now: Instant) -> Option<Duration> {
        self.sliders.values().map(|(_, at)| (*at + SETTLE).saturating_duration_since(now)).min()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Set { key: String, label: String, value: Val },
    FreeMemory,
    Empty { name: &'static str, path: PathBuf },
    AddUltimate,
}

pub fn page(ui: &mut Ui, rect: Rect, state: &mut State) -> Vec<Act> {
    let sub = if cfg!(windows) {
        "Settings that trade speed against heat, noise and battery. These change Windows' own settings and stay as you leave them."
    } else {
        "Settings that trade speed against heat, noise and battery. Changes to the processor, memory and graphics card ask for your password (they need root) and last until you restart, unless noted."
    };
    let mut acts = Vec::new();
    scroll_page(ui, rect, "perf-boost", "Boost", sub, |ui| {
        match &state.tweaks {
            None => {
                hint(ui, "Reading this computer's settings…");
            }
            Some(list) if list.is_empty() => {
                hint(ui, "No speed settings could be read on this computer.");
            }
            Some(_) => groups(ui, state, &mut acts),
        }
        clean_up(ui, state, &mut acts);
    });
    acts
}

fn groups(ui: &mut Ui, state: &mut State, acts: &mut Vec<Act>) {
    let Some(list) = state.tweaks.take() else { return };
    let mut list = list;
    for (gid, title, icon) in GROUPS {
        if !list.iter().any(|t| t.group == *gid) {
            continue;
        }
        heading(ui, &format!("{icon}  {title}"));
        for t in list.iter_mut().filter(|t| t.group == *gid) {
            if let Some(act) = row(ui, t, &mut state.sliders) {
                acts.push(act);
            }
        }
    }
    state.tweaks = Some(list);
}

/// One setting's card: a switch, a list or a slider (Python's `option_row`).
fn row(ui: &mut Ui, t: &mut Tweak, sliders: &mut HashMap<String, (f64, Instant)>) -> Option<Act> {
    let readable = t.value.is_some();
    let mut act = None;
    let id = ui.scope_id().with(("boost", &t.key));
    let response = ui
        .add_enabled_ui(readable, |ui| {
            wide_card(ui, |ui| {
                match &t.kind {
                    Kind::Bool => {
                        let mut on = t.value.as_ref().is_some_and(Val::as_bool);
                        if ui.add(Checkbox::new(&mut on, &t.label)).changed() {
                            t.value = Some(Val::Bool(on));
                            act = Some(Act::Set {
                                key: t.key.clone(),
                                label: t.label.clone(),
                                value: Val::Bool(on),
                            });
                        }
                    }
                    Kind::Choice(choices) => {
                        let mut labels: Vec<String> = choices.iter().map(|(_, l)| l.clone()).collect();
                        let mut at = choices.iter().position(|(v, _)| Some(v) == t.value.as_ref());
                        if at.is_none()
                            && let Some(v) = &t.value
                        {
                            labels.push(v.text());
                            at = Some(labels.len() - 1);
                        }
                        let mut at = at.unwrap_or(0);
                        let mut picked = None;
                        split_row(
                            ui,
                            |ui| {
                                ui.add(Text::new(&t.label).px(13.0));
                            },
                            |ui| {
                                if ui.add(Combo::new(id, &mut at, &labels).width(300.0)).changed() {
                                    picked = choices.get(at).map(|(v, _)| v.clone());
                                }
                            },
                        );
                        if let Some(v) = picked {
                            t.value = Some(v.clone());
                            act = Some(Act::Set { key: t.key.clone(), label: t.label.clone(), value: v });
                        }
                    }
                    Kind::Int { min, max, step, suffix } => {
                        let now = t.value.as_ref().map_or(*min, Val::as_int) as f64;
                        let mut value = sliders.get(&t.key).map_or(now, |(v, _)| *v);
                        let readout = format!("{}{suffix}", value.round() as i64);
                        split_row(
                            ui,
                            |ui| {
                                ui.add(Text::new(&t.label).px(13.0));
                            },
                            |ui| {
                                ui.add(Text::new(readout).px(12.0).medium().mono());
                            },
                        );
                        let range = (*min as f64)..=((*max).max(*min) as f64);
                        let slider = Slider::new(&mut value, range)
                            .step((*step).max(1) as f64)
                            .width(ui.available_width());
                        if ui.add(slider).changed() {
                            sliders.insert(t.key.clone(), (value, Instant::now()));
                            ui.ctx().request_repaint_after(SETTLE);
                        }
                    }
                }
                if !t.help.is_empty() {
                    hint(ui, &t.help);
                }
            })
        })
        .response;
    if !readable {
        tip(response, "Could not be read on this computer.");
    }
    act
}

fn clean_up(ui: &mut Ui, state: &State, acts: &mut Vec<Act>) {
    heading(ui, "✧  Clean up");
    if cfg!(not(windows)) {
        wide_card(ui, |ui| {
            split_row(
                ui,
                |ui| {
                    ui.add(Text::new("Free cached memory").px(13.0));
                },
                |ui| {
                    if ui.add(Button::new("Free it")).clicked() {
                        acts.push(Act::FreeMemory);
                    }
                },
            );
            hint(
                ui,
                "Gives back the memory Linux keeps as file cache. It refills as you use files, so this only helps right before something that needs a lot of RAM. Asks for your password.",
            );
        });
    }
    for (name, path, size) in &state.places {
        wide_card(ui, |ui| {
            split_row(
                ui,
                |ui| {
                    ui.add(Text::new(*name).px(13.0));
                },
                |ui| {
                    if ui.add(Button::new("Empty")).clicked() {
                        acts.push(Act::Empty { name, path: path.clone() });
                    }
                    let size = size.map_or_else(|| "…".to_owned(), bytes);
                    ui.add(Text::new(size).px(12.0).mono().tone(Tone::Secondary));
                },
            );
            hint(ui, &path.to_string_lossy());
        });
    }
    if cfg!(windows) {
        wide_card(ui, |ui| {
            split_row(
                ui,
                |ui| {
                    ui.add(Text::new("Ultimate Performance power plan").px(13.0));
                },
                |ui| {
                    if ui.add(Button::new("Add it")).clicked() {
                        acts.push(Act::AddUltimate);
                    }
                },
            );
            hint(ui, "Windows' hidden fastest plan: no power saving at all. Best on desktops.");
        });
    }
}
