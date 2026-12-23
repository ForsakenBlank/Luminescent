//! Alerts & rules: a notification when something stays too high, and priorities that are set for an app every
//! time it starts. The module does the watching (`lum_perf::watch`); this page edits `alerts` and `rules`.

use std::collections::HashMap;

use egui::{Rect, Ui, vec2};
use lum_perf::Priority;
use serde_json::{Value, json};

use crate::system::pages::{heading, hint, scroll_page, wide_card};
use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::{Button, Checkbox, Combo, IconButton, SpinBox, TextInput};

/// The alerts: key, label, unit and whether it waits a while before it tells you.
pub const ALERTS: &[(&str, &str, &str, bool)] = &[
    ("cpu", "Processor busy", "%", true),
    ("mem", "Memory nearly full", "%", true),
    ("vram", "VRAM nearly full", "%", true),
    ("cpu_temp", "Processor too hot", "°C", true),
    ("gpu_temp", "GPU too hot", "°C", true),
    ("app_cpu", "One app using a lot of CPU", "%", true),
    ("disk_full", "A drive nearly full", "%", false),
    ("battery", "Battery low", "%", false),
];

/// The rule fields being typed into: (rule, field) to the text so far. A field is saved when it loses the
/// keyboard, as Python's `editingFinished`.
#[derive(Debug, Default)]
pub struct State {
    typing: HashMap<(usize, &'static str), String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Master(bool),
    /// An alert's field: key, field (`on`, `over`, `under`, `for`) and value.
    Set(&'static str, &'static str, Value),
    /// A rule's field: index, field (`match`, `priority`, `cores`) and value.
    Rule(usize, &'static str, Value),
    RemoveRule(usize),
    AddRule,
}

pub fn page(
    ui: &mut Ui,
    rect: Rect,
    data: &Value,
    cores: usize,
    drives: &[String],
    state: &mut State,
) -> Vec<Act> {
    let mut acts = Vec::new();
    let sub = "A notification when something stays too high, and priorities that are set for an app every time it starts.";
    scroll_page(ui, rect, "perf-alerts", "Alerts & rules", sub, |ui| {
        let alerts = &data["alerts"];
        let mut master = alerts["on"].as_bool().unwrap_or(false);
        if ui
            .add(Checkbox::new(&mut master, "Watch in the background (also when this window is closed)"))
            .changed()
        {
            acts.push(Act::Master(master));
        }
        wide_card(ui, |ui| {
            egui::Grid::new(ui.scope_id().with("perf-alerts-grid"))
                .num_columns(5)
                .spacing(vec2(10.0, 6.0))
                .show(ui, |ui| {
                    for (key, label, unit, has_for) in ALERTS {
                        let r = &alerts[*key];
                        let mut on = r["on"].as_bool().unwrap_or(false);
                        if ui.add(Checkbox::new(&mut on, *label)).changed() {
                            acts.push(Act::Set(key, "on", json!(on)));
                        }
                        let battery = *key == "battery";
                        let field = if battery { "under" } else { "over" };
                        ui.add(Text::new(if battery { "below" } else { "over" }).px(12.0).tone(Tone::Muted));
                        let top = if *unit == "°C" { 150.0 } else { 100.0 };
                        let mut limit = r[field].as_f64().unwrap_or(90.0);
                        let spin = SpinBox::new(&mut limit, 1.0..=top).suffix(format!(" {unit}")).width(90.0);
                        if ui.add(spin).changed() {
                            acts.push(Act::Set(key, field, json!(limit.round() as i64)));
                        }
                        if *has_for {
                            ui.add(Text::new("for").px(12.0).tone(Tone::Muted));
                            let mut secs = r["for"].as_f64().unwrap_or(30.0);
                            if ui
                                .add(SpinBox::new(&mut secs, 0.0..=3600.0).suffix(" s").width(90.0))
                                .changed()
                            {
                                acts.push(Act::Set(key, "for", json!(secs.round() as i64)));
                            }
                        }
                        ui.end_row();
                    }
                });
            let skip = lum_perf::watch::names(&alerts["disk_full"]["skip"]);
            let mounts: Vec<&String> =
                drives.iter().chain(skip.iter().filter(|s| !drives.contains(s))).collect();
            if alerts["disk_full"]["on"].as_bool() == Some(true) && mounts.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    ui.add(Text::new("Watch these drives:").px(12.0).tone(Tone::Muted));
                    for mount in &mounts {
                        let mut on = !skip.contains(*mount);
                        if ui.add(Checkbox::new(&mut on, mount.as_str())).changed() {
                            let mut list: Vec<&String> = skip.iter().filter(|s| s != mount).collect();
                            if !on {
                                list.push(*mount);
                            }
                            acts.push(Act::Set("disk_full", "skip", json!(list)));
                        }
                    }
                });
            }
            hint(ui, "Each alert waits 10 minutes before it tells you again. A full drive is told once.");
        });
        ui.add_space(6.0);
        heading(ui, "Priority rules");
        hint(
            ui,
            "Every time a matching app starts it gets this priority (and these cores, if you pick any). Raising a priority above normal needs root on Linux, so rules there can only lower it. Right-click an app on the Processes page for a quick rule.",
        );
        rules(ui, data, cores, state, &mut acts);
        if ui.add(Button::new("+ Add a rule")).clicked() {
            acts.push(Act::AddRule);
        }
    });
    acts
}

fn rules(ui: &mut Ui, data: &Value, cores: usize, state: &mut State, acts: &mut Vec<Act>) {
    let list = data["rules"].as_array().map(Vec::as_slice).unwrap_or_default();
    if list.is_empty() {
        hint(ui, "No rules yet.");
    }
    let priorities: Vec<&str> = Priority::ALL.iter().map(|p| p.label()).collect();
    for (i, rule) in list.iter().enumerate() {
        wide_card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let room = ui.available_width() - 34.0 - 16.0;
                let name = rule["match"].as_str().unwrap_or("").to_owned();
                if let Some(text) = typed(ui, state, (i, "match"), name, "App name", room * 0.5) {
                    acts.push(Act::Rule(i, "match", json!(text.trim())));
                }
                let mut at = Priority::ALL
                    .iter()
                    .position(|p| Some(p.key()) == rule["priority"].as_str())
                    .unwrap_or(3);
                let id = ui.scope_id().with(("perf-rule-priority", i));
                if ui.add(Combo::new(id, &mut at, &priorities).width(room * 0.25)).changed() {
                    acts.push(Act::Rule(i, "priority", json!(Priority::ALL[at].key())));
                }
                let now: Vec<String> = rule["cores"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_u64)
                    .map(|c| c.to_string())
                    .collect();
                let hint_text = format!("cores (all; 0-{})", cores.saturating_sub(1));
                let field = typed(ui, state, (i, "cores"), now.join(","), &hint_text, room * 0.25);
                if let Some(text) = field {
                    acts.push(Act::Rule(i, "cores", json!(lum_perf::watch::parse_cores(&text, cores))));
                }
                let remove =
                    ui.add(IconButton::new("✕").size(26.0).font_px(11.0).ghost().tooltip("Remove this rule"));
                if remove.clicked() {
                    acts.push(Act::RemoveRule(i));
                }
            });
        });
    }
}

/// A text field that hands back its text once it loses the keyboard after a change.
fn typed(
    ui: &mut Ui,
    state: &mut State,
    slot: (usize, &'static str),
    saved: String,
    hint_text: &str,
    width: f32,
) -> Option<String> {
    let text = state.typing.entry(slot).or_insert(saved.clone());
    let id = ui.scope_id().with(("perf-rule", slot));
    let response = ui.add(TextInput::new(text).hint(hint_text).width(width.max(60.0)).id(id));
    if response.has_focus() {
        return None;
    }
    let text = state.typing.remove(&slot)?;
    (response.lost_focus() && text != saved).then_some(text)
}
