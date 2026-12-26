//! Boost: the settings that trade speed against heat, noise and battery, grouped as `perftweaks.GROUPS`, and
//! cleaning up (freeing the file cache, emptying the thumbnail cache). Reading and changing them happens on a
//! worker thread; the module owns that and hands this page what it found.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Rect, Ui};
use lum_perf::format::bytes;
use lum_perf::tweaks::{GROUPS, Tweak, Val};

use crate::system::pages::{heading, hint, scroll_page, split_row, wide_card};
use crate::system::rows::{Pending, option_row, slider_value};
use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::{Button, Checkbox, IconButton, TextInput};

/// A slider waits this long after the last move before it changes the setting: a password prompt per tick
/// would be awful.
const SETTLE: Duration = Duration::from_millis(600);

#[derive(Debug)]
pub struct State {
    /// `None` while the settings are being read.
    pub tweaks: Option<Vec<Tweak>>,
    /// The folders Clean up can empty, with their size once it is known.
    pub places: Vec<(&'static str, PathBuf, Option<u64>)>,
    /// Sliders that moved and have not been sent yet.
    pending: Pending,
    /// Your own profiles, by name, and the one applied last.
    pub profiles: Vec<String>,
    pub last: String,
    /// `performance.boost_restore`: the last one is put back at login.
    pub restore: bool,
    /// The name being typed for a new one.
    naming: String,
}

/// The profiles that are always there: what they are called and [`lum_perf::tweaks::preset`]'s name.
pub const PRESETS: [(&str, &str); 3] = [("Quiet", "quiet"), ("Balanced", "balanced"), ("Gaming", "gaming")];

impl Default for State {
    fn default() -> State {
        State {
            tweaks: None,
            places: Vec::new(),
            pending: Pending::new(SETTLE),
            profiles: Vec::new(),
            last: String::new(),
            restore: false,
            naming: String::new(),
        }
    }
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
        let mut acts = Vec::new();
        for (key, value) in self.pending.settled(now) {
            let Some(t) = self.tweaks.iter().flatten().find(|t| t.key == key) else { continue };
            let (label, value) = (t.label.clone(), slider_value(&t.kind, value));
            self.put(&key, Some(value.clone()));
            acts.push(Act::Set { key, label, value });
        }
        acts
    }

    /// When the next slider settles, so the module can ask for a frame then.
    pub fn next_settle(&self, now: Instant) -> Option<Duration> {
        self.pending.next_settle(now)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Set {
        key: String,
        label: String,
        value: Val,
    },
    FreeMemory,
    Empty {
        name: &'static str,
        path: PathBuf,
    },
    AddUltimate,
    /// A profile by its name.
    Apply(String),
    /// What is set now, under this name.
    Keep(String),
    Forget(String),
    Restore(bool),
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
            Some(_) => {
                profiles(ui, state, &mut acts);
                groups(ui, state, &mut acts);
            }
        }
        if !lum_perf::reads::gpu() {
            hint(
                ui,
                "The graphics card's settings show up here once Settings → Performance → Read the graphics card is on.",
            );
        }
        clean_up(ui, state, &mut acts);
    });
    acts
}

/// Several settings at once under one name.
fn profiles(ui: &mut Ui, state: &mut State, acts: &mut Vec<Act>) {
    heading(ui, "✦  Profiles");
    wide_card(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            for (name, _) in PRESETS {
                if ui.add(Button::new(name).checked(state.last == name)).clicked() {
                    acts.push(Act::Apply(name.to_owned()));
                }
            }
            for name in &state.profiles {
                if ui.add(Button::new(name).checked(state.last == *name)).clicked() {
                    acts.push(Act::Apply(name.clone()));
                }
                let forget = IconButton::close().size(22.0).tooltip(format!("Delete the profile {name}"));
                if ui.add(forget).clicked() {
                    acts.push(Act::Forget(name.clone()));
                }
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let field =
                TextInput::new(&mut state.naming).hint("Name").width(170.0).name("Name of the profile");
            let enter = ui.add(field).lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let name = state.naming.trim().to_owned();
            let own = !name.is_empty() && !PRESETS.iter().any(|(p, _)| p.eq_ignore_ascii_case(&name));
            let save = ui.add_enabled(own, Button::ghost("Keep what is set now under this name"));
            if own && (save.clicked() || enter) {
                acts.push(Act::Keep(name));
                state.naming.clear();
            }
        });
        let mut on = state.restore;
        if ui.add(Checkbox::new(&mut on, "Put the last one back at login")).changed() {
            state.restore = on;
            acts.push(Act::Restore(on));
        }
        let note = if cfg!(windows) {
            "Only what differs is changed."
        } else {
            "Only what differs is changed, with one password for all of it. At login that means a password question as well when the processor, memory or graphics card has to be set."
        };
        hint(ui, note);
    });
}

fn groups(ui: &mut Ui, state: &mut State, acts: &mut Vec<Act>) {
    let Some(mut list) = state.tweaks.take() else { return };
    for (gid, title, icon) in GROUPS {
        if !list.iter().any(|t| t.group == *gid) {
            continue;
        }
        heading(ui, &format!("{icon}  {title}"));
        for t in list.iter_mut().filter(|t| t.group == *gid) {
            if let Some(value) = option_row(ui, t, &mut state.pending, "boost") {
                acts.push(Act::Set { key: t.key.clone(), label: t.label.clone(), value });
            }
        }
    }
    state.tweaks = Some(list);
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
