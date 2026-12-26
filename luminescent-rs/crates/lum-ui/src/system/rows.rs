//! One setting's card, as Boost and System Settings draw them (Python's `option_row` and `OptionsPage._row`): a
//! switch, a list, a slider with its readout, or a text box. Sliders and text boxes do not change the system on
//! every tick or key: a slider waits until it has been still for a moment, a text box until you leave it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use egui::Ui;
use lum_perf::tweaks::{Kind, Tweak, Val, short_float};

use super::pages::{hint, split_row, wide_card};
use crate::text::Text;
use crate::widgets::{Checkbox, Combo, Slider, TextInput, tip};

/// Sliders that moved and text boxes being typed in, until their change is due.
#[derive(Debug)]
pub struct Pending {
    wait: Duration,
    /// Slider value and when it last moved, by key.
    sliders: HashMap<String, (f64, Instant)>,
    /// What is typed in a text box, by key, while it has the keyboard.
    texts: HashMap<String, String>,
}

impl Pending {
    pub fn new(wait: Duration) -> Pending {
        Pending { wait, sliders: HashMap::new(), texts: HashMap::new() }
    }

    /// A slider (or anything else that should wait) moved to `value` now.
    pub fn moved(&mut self, key: &str, value: f64, now: Instant) {
        self.sliders.insert(key.to_owned(), (value, now));
    }

    /// The value waiting for `key`, if one is.
    pub fn waiting(&self, key: &str) -> Option<f64> {
        self.sliders.get(key).map(|(v, _)| *v)
    }

    /// Every value waiting, by key.
    pub fn values(&self) -> std::collections::HashMap<String, f64> {
        self.sliders.iter().map(|(k, (v, _))| (k.clone(), *v)).collect()
    }

    /// Sliders that have been still long enough: key and value. The module asks every frame, so a change is
    /// not lost when the page is left right after moving one.
    pub fn settled(&mut self, now: Instant) -> Vec<(String, f64)> {
        let due: Vec<String> = self
            .sliders
            .iter()
            .filter(|(_, (_, at))| now.duration_since(*at) >= self.wait)
            .map(|(k, _)| k.clone())
            .collect();
        due.into_iter().filter_map(|k| self.sliders.remove(&k).map(|(v, _)| (k, v))).collect()
    }

    /// When the next slider settles, so the module can ask for a frame then.
    pub fn next_settle(&self, now: Instant) -> Option<Duration> {
        self.sliders.values().map(|(_, at)| (*at + self.wait).saturating_duration_since(now)).min()
    }
}

/// A settled slider's value as its kind wants it.
pub fn slider_value(kind: &Kind, value: f64) -> Val {
    match kind {
        Kind::Float { .. } => Val::Float((value * 10000.0).round() / 10000.0),
        _ => Val::Int(value.round() as i64),
    }
}

/// A value as the readout shows it.
pub fn readout(kind: &Kind, value: f64) -> String {
    match kind {
        Kind::Float { suffix, .. } => format!("{}{suffix}", short_float(value)),
        Kind::Int { suffix, .. } => format!("{}{suffix}", value.round() as i64),
        _ => String::new(),
    }
}

/// Draws `t` and gives back its new value when one was picked now. Sliders hand theirs over through
/// [`Pending::settled`] instead.
pub fn option_row(ui: &mut Ui, t: &mut Tweak, pending: &mut Pending, salt: &str) -> Option<Val> {
    option_row_with(ui, t, pending, salt, None)
}

/// The same for an option that is not as your own config has it: a note that says so, with a button that sets the flag.
pub fn option_row_with(
    ui: &mut Ui,
    t: &mut Tweak,
    pending: &mut Pending,
    salt: &str,
    reset: Option<&mut bool>,
) -> Option<Val> {
    let readable = t.value.is_some();
    let mut picked = None;
    let id = ui.scope_id().with((salt, &t.key));
    let response = ui
        .add_enabled_ui(readable, |ui| {
            wide_card(ui, |ui| {
                match &t.kind {
                    Kind::Bool => {
                        let mut on = t.value.as_ref().is_some_and(Val::as_bool);
                        if ui.add(Checkbox::new(&mut on, &t.label)).changed() {
                            picked = Some(Val::Bool(on));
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
                    }
                    Kind::Int { min, max, step, .. } => {
                        let (min, max, step) = (*min as f64, (*max).max(*min) as f64, (*step).max(1) as f64);
                        let now = t.value.as_ref().map_or(min, |v| v.as_int() as f64);
                        slider(ui, t, pending, (min, max, step), now);
                    }
                    Kind::Float { min, max, step, .. } => {
                        let max = max.max(*min);
                        let now = t.value.as_ref().map_or(*min, Val::as_float);
                        slider(ui, t, pending, (*min, max, step.max(0.001)), now);
                    }
                    Kind::Text => {
                        let now = t.value.as_ref().map(Val::text).unwrap_or_default();
                        let mut text = pending.texts.get(&t.key).cloned().unwrap_or_else(|| now.clone());
                        let mut response = None;
                        split_row(
                            ui,
                            |ui| {
                                ui.add(Text::new(&t.label).px(13.0));
                            },
                            |ui| {
                                response = Some(ui.add(TextInput::new(&mut text).width(220.0).id(id)));
                            },
                        );
                        if let Some(r) = response {
                            if r.has_focus() || r.changed() {
                                pending.texts.insert(t.key.clone(), text.clone());
                            }
                            if r.lost_focus() {
                                pending.texts.remove(&t.key);
                                let text = text.trim().to_owned();
                                if text != now {
                                    picked = Some(Val::Text(text));
                                }
                            }
                        }
                    }
                }
                if !t.help.is_empty() {
                    hint(ui, &t.help);
                }
                // under everything else, so a slider that is still being dragged stays the one it is
                if let Some(reset) = reset {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.add(Text::new("●  Changed here").px(11.0).tone(crate::theme::Tone::Accent));
                        let back = crate::widgets::Button::ghost("Reset").name(format!("Reset {}", t.label));
                        *reset = tip(ui.add(back), "Back to what your Hyprland config says").clicked();
                    });
                }
            })
        })
        .response;
    if !readable {
        tip(response, "Could not be read on this computer.");
    }
    if let Some(v) = &picked {
        t.value = Some(v.clone());
    }
    picked
}

fn slider(ui: &mut Ui, t: &Tweak, pending: &mut Pending, (min, max, step): (f64, f64, f64), now: f64) {
    let mut value = pending.sliders.get(&t.key).map_or(now, |(v, _)| *v);
    let shown = readout(&t.kind, value);
    split_row(
        ui,
        |ui| {
            ui.add(Text::new(&t.label).px(13.0));
        },
        |ui| {
            ui.add(Text::new(shown).px(12.0).medium().mono());
        },
    );
    let slider = Slider::new(&mut value, min..=max).step(step).width(ui.available_width()).name(&t.label);
    if ui.add(slider).changed() {
        pending.sliders.insert(t.key.clone(), (value, Instant::now()));
        ui.ctx().request_repaint_after(pending.wait);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readouts_and_values() {
        let float = Kind::Float { min: -1.0, max: 1.0, step: 0.05, suffix: "×" };
        assert_eq!(readout(&float, 0.5), "0.5×");
        assert_eq!(readout(&float, -0.0), "0×");
        assert_eq!(slider_value(&float, 0.30000000004), Val::Float(0.3));
        let int = Kind::Int { min: 0, max: 60, step: 1, suffix: " px" };
        assert_eq!(readout(&int, 4.6), "5 px");
        assert_eq!(slider_value(&int, 4.6), Val::Int(5));
    }

    #[test]
    fn sliders_settle_after_the_wait() {
        let mut p = Pending::new(Duration::from_millis(250));
        let start = Instant::now();
        p.sliders.insert("a".into(), (3.0, start));
        assert!(p.settled(start + Duration::from_millis(100)).is_empty());
        assert_eq!(p.next_settle(start + Duration::from_millis(100)), Some(Duration::from_millis(150)));
        assert_eq!(p.settled(start + Duration::from_millis(300)), [("a".to_owned(), 3.0)]);
        assert!(p.next_settle(start).is_none());
    }
}
