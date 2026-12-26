//! The card "Mouse buttons and DPI" on the Mouse page: the speed, polling rate and speed buttons a gaming mouse
//! keeps in its own memory. Nothing is written until Apply.

use std::collections::HashMap;

use egui::Ui;
use lum_perf::settings::mouse::{Found, INSTALL, Mapping, Mouse, START, Turn, Want};

use crate::system::pages::{fixed_label, heading, hint, split_row, wide_card};
use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::{Button, Checkbox, Combo, Slider, SpinBox, tip};

const LABEL: f32 = 220.0;
/// The slider's end: mice go to 25 600 and more, which nobody can hit on a slider made for 800.
const SLIDER_MAX: f64 = 6400.0;

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Look,
    Copy(&'static str),
    Apply(String, Want),
    Restore(String),
}

/// What the card knows between frames.
#[derive(Debug, Default)]
pub struct Card {
    pub found: Option<Found>,
    pub asked: bool,
    /// Being written to or read again.
    pub busy: bool,
    /// What is set in the card, by mouse, and not applied yet.
    pub edits: HashMap<String, Want>,
    /// What came of the last Apply or Restore: the text, and whether it went well.
    pub said: HashMap<String, (String, bool)>,
}

impl Card {
    /// Where the card starts for a mouse: what was applied before, else what it is now with one speed ticked.
    fn start(mouse: &Mouse, saved: Option<Want>) -> Want {
        saved.unwrap_or_else(|| Want {
            dpi: mouse.dpi(),
            one_speed: true,
            rate: mouse.now().map(|p| p.rate).filter(|hz| *hz > 0),
            buttons: Vec::new(),
        })
    }

    pub fn show(&mut self, ui: &mut Ui, saved: impl Fn(&str) -> Option<Want>, acts: &mut Vec<Act>) {
        ui.add_space(10.0);
        heading(ui, "Mouse buttons and DPI");
        let command = |ui: &mut Ui, text: &str, command: &'static str, acts: &mut Vec<Act>| {
            hint(ui, text);
            ui.add(Text::new(command).px(12.0).mono().wrap());
            ui.horizontal(|ui| {
                if ui.add(Button::new("Copy the command")).clicked() {
                    acts.push(Act::Copy(command));
                }
                if ui.add(Button::ghost("Check again")).clicked() {
                    acts.push(Act::Look);
                }
            });
        };
        let again = |ui: &mut Ui, text: &str, acts: &mut Vec<Act>| {
            hint(ui, text);
            if ui.add(Button::ghost("Check again")).clicked() {
                acts.push(Act::Look);
            }
        };
        match &self.found {
            None => {
                hint(ui, "Asking the mouse…");
            }
            Some(Found::Missing) => command(
                ui,
                "The DPI buttons of a gaming mouse change its speed inside the mouse, where Hyprland can not see it. Luminescent can change that with ratbagd, a small service that is not installed. In a terminal:",
                INSTALL,
                acts,
            ),
            Some(Found::NotRunning(why)) => {
                tracing::debug!("ratbagd: {why}");
                command(ui, "ratbagd is installed but does not answer. In a terminal:", START, acts);
            }
            Some(Found::Refused(_)) => {
                again(
                    ui,
                    "ratbagd does not let you use it. It allows the user who is logged in at the computer, so log out and in once after installing it.",
                    acts,
                );
            }
            Some(Found::NoMouse) => {
                again(ui, "ratbagd knows no mouse here whose memory it can change.", acts);
            }
            Some(Found::Mice(mice)) => {
                for mouse in mice {
                    let edit = self
                        .edits
                        .entry(mouse.model.clone())
                        .or_insert_with(|| Card::start(mouse, saved(&mouse.model)));
                    let changed = saved(&mouse.model).is_some();
                    let said = self.said.get(&mouse.model);
                    ui.push_id(&mouse.model, |ui| {
                        wide_card(ui, |ui| one_mouse(ui, mouse, edit, self.busy, changed, said, acts));
                    });
                }
            }
        }
    }
}

fn one_mouse(
    ui: &mut Ui,
    mouse: &Mouse,
    want: &mut Want,
    busy: bool,
    changed: bool,
    said: Option<&(String, bool)>,
    acts: &mut Vec<Act>,
) {
    ui.add(Text::new(&mouse.name).px(13.0).semibold());
    let now = match mouse.dpi() {
        Some(dpi) if mouse.has_one_speed() => format!("Now {dpi} DPI on every step of its buttons."),
        Some(dpi) => format!("Now {dpi} DPI, and its buttons switch to other speeds."),
        None => "Its speed can not be read.".into(),
    };
    hint(ui, &now);

    let speeds = mouse.speeds();
    let (low, high) =
        (speeds.first().copied().unwrap_or(100).max(50), speeds.last().copied().unwrap_or(25_600));
    let mut dpi = f64::from(want.dpi.unwrap_or(800));
    let mut moved = false;
    ui.horizontal(|ui| {
        fixed_label(ui, "Speed", LABEL, Tone::Primary);
        let width = (ui.available_width() - 130.0).max(80.0);
        let range = f64::from(low)..=f64::from(high).min(SLIDER_MAX);
        let slider = Slider::new(&mut dpi, range).step(50.0).width(width).name("Mouse speed");
        moved |= ui.add(slider).changed();
        let exact =
            SpinBox::new(&mut dpi, f64::from(low)..=f64::from(high)).step(50.0).suffix(" DPI").name("DPI");
        moved |= ui.add(exact).changed();
    });
    ui.horizontal(|ui| {
        fixed_label(ui, "", LABEL, Tone::Primary);
        for quick in [400, 800, 1600, 3200] {
            if (low..=high).contains(&quick) && ui.add(Button::ghost(quick.to_string())).clicked() {
                dpi = f64::from(quick);
                moved = true;
            }
        }
    });
    if moved {
        want.dpi = Some(dpi.round() as u32);
    }

    let one = ui.add(Checkbox::new(&mut want.one_speed, "One speed only"));
    tip(one, "Every speed its DPI buttons step through becomes this one, so pressing them changes nothing");

    let rates = mouse.now().map(|p| p.rates.clone()).unwrap_or_default();
    if rates.len() > 1 {
        let names: Vec<String> = rates.iter().map(|hz| format!("{hz} Hz")).collect();
        let mut at = rates.iter().position(|hz| Some(*hz) == want.rate).unwrap_or(rates.len() - 1);
        ui.horizontal(|ui| {
            fixed_label(ui, "Polling rate", LABEL, Tone::Primary);
            let pick = Combo::new(ui.scope_id().with("rate"), &mut at, &names).width(220.0);
            if ui.add(pick).changed() {
                want.rate = rates.get(at).copied();
            }
        });
    }
    speed_buttons(ui, mouse, want);

    ui.add_space(4.0);
    split_row(
        ui,
        |ui| {
            if busy {
                ui.add(Text::new("Writing to the mouse…").px(12.0).tone(Tone::Secondary));
            } else if let Some((text, good)) = said {
                let tone = if *good { Tone::Secondary } else { Tone::Danger };
                ui.add(Text::new(text).px(12.0).tone(tone).wrap());
            }
        },
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ui.add_enabled(!busy, Button::primary("Apply")).clicked() {
                acts.push(Act::Apply(mouse.model.clone(), want.clone()));
            }
            let back = ui.add_enabled(!busy && changed, Button::ghost("Restore"));
            if back.clicked() {
                acts.push(Act::Restore(mouse.model.clone()));
            }
            tip(back, "Put back what the mouse had before Luminescent changed it");
        },
    );
}

/// The buttons that switch the speed or the profile, with what each should become.
fn speed_buttons(ui: &mut Ui, mouse: &Mouse, want: &mut Want) {
    let Some(profile) = mouse.now() else { return };
    let mut any = false;
    for button in &profile.buttons {
        let chosen = want.buttons.iter().position(|(i, _)| *i == button.index);
        if chosen.is_none() && !button.mapping.is_switch() {
            continue;
        }
        any = true;
        let as_it_is = format!("As it is ({})", button.mapping.text());
        let names = [as_it_is.as_str(), "Nothing", "A plain button, for Keybinds"];
        let mut at = match chosen.map(|i| want.buttons[i].1) {
            None => 0,
            Some(Turn::Nothing) => 1,
            Some(Turn::Plain) => 2,
        };
        ui.horizontal(|ui| {
            let name = match &button.mapping {
                Mapping::Special(_) => button.mapping.text(),
                _ => format!("Button {}", button.index + 1),
            };
            fixed_label(ui, &format!("Its button \u{201c}{name}\u{201d}"), LABEL, Tone::Primary);
            let pick = Combo::new(ui.scope_id().with(("button", button.index)), &mut at, &names).width(300.0);
            if ui.add(pick).changed() {
                want.buttons.retain(|(i, _)| *i != button.index);
                match at {
                    1 => want.buttons.push((button.index, Turn::Nothing)),
                    2 => want.buttons.push((button.index, Turn::Plain)),
                    _ => {}
                }
                want.buttons.sort_unstable_by_key(|(i, _)| *i);
            }
        });
    }
    if any {
        hint(ui, "A plain button does nothing by itself: record it in Keybinds to give it a job.");
    }
}
