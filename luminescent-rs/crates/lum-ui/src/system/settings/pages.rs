//! The pages of System Settings besides Displays and Workspaces: a group of options, brightness and night
//! light, sound, and This computer.

use egui::Ui;
use lum_perf::settings::brightness::Screen;
use lum_perf::tweaks::{Tweak, Val};

use crate::system::pages::{fixed_label, heading, hint, split_row, wide_card};
use crate::system::rows::{Pending, option_row};
use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::{Button, Checkbox, Combo, Slider, tip};

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// key, label, value, and whether Keep my changes should remember it.
    Set {
        key: String,
        label: String,
        value: Val,
        keep: bool,
    },
    BackToHyprland,
    Brightness(String, u8),
    Night(Option<u32>),
    NightPreset(u32),
    NightSlider(u32),
    Device {
        output: bool,
        id: String,
    },
    Volume(u8),
    Mute(bool),
    WindowsSound,
    CopyAbout,
}

/// The line under each group's title.
pub fn group_sub(group: &str) -> &'static str {
    match group {
        "desktop" => "Gaps, borders, corners, see-through windows and blur, as Hyprland draws them.",
        "explorer" => "File Explorer and the taskbar. Explorer may take a moment to catch up.",
        "power" => {
            "When the login screen shows, the screen goes off and the computer sleeps, and how it balances speed against heat, noise and battery."
        }
        "time" => "The clock and calendar of this computer.",
        "system" => "Wi-Fi, Bluetooth and the other things you'd otherwise dig for.",
        _ => "",
    }
}

/// One group of options, a card each.
pub fn options(ui: &mut Ui, list: &mut [Tweak], group: &str, pending: &mut Pending, acts: &mut Vec<Act>) {
    let mut any_keep = false;
    for t in list.iter_mut().filter(|t| t.group == group) {
        any_keep |= t.keep;
        if let Some(value) = option_row(ui, t, pending, "syscontrol") {
            acts.push(Act::Set { key: t.key.clone(), label: t.label.clone(), value, keep: t.keep });
        }
    }
    if any_keep {
        ui.add_space(6.0);
        hint(
            ui,
            "Hyprland forgets these when its config reloads. With Settings → System Settings → Keep my changes on, Luminescent puts them back.",
        );
        split_row(
            ui,
            |_| {},
            |ui| {
                let r = ui.add(Button::new("Back to my Hyprland config"));
                if r.clicked() {
                    acts.push(Act::BackToHyprland);
                }
                tip(r, "Forget everything changed here and reload Hyprland's config");
            },
        );
    }
}

/// What the Brightness & night light page shows.
#[derive(Debug)]
pub struct ScreenData<'a> {
    pub screens: Option<&'a [Screen]>,
    /// Brightness sliders that moved and wait to be sent, by screen id.
    pub moving: &'a std::collections::HashMap<String, f64>,
    pub tool: &'static str,
    pub night_on: bool,
    pub kelvin: u32,
}

pub fn screen(ui: &mut Ui, data: &ScreenData<'_>, acts: &mut Vec<Act>) {
    heading(ui, "Brightness");
    match data.screens {
        None => {
            let more =
                if cfg!(windows) { "" } else { " (monitors answer over DDC/CI, which takes a second)" };
            hint(ui, &format!("Asking the screens…{more}"));
        }
        Some([]) => {
            let more =
                // We talk DDC/CI ourselves, but /dev/i2c-* is root's unless a udev rule hands it to you;
                // ddcutil's package ships that rule, which is why Python's hint asked for ddcutil.
                if cfg!(windows) {
                    ""
                } else {
                    ", the i2c-dev module loaded (sudo modprobe i2c-dev) and ddcutil installed, which lets you use /dev/i2c-*"
                };
            hint(
                ui,
                &format!(
                    "No screen here lets its brightness be changed. Monitors need DDC/CI switched on in their own menu{more}."
                ),
            );
        }
        Some(list) => {
            for s in list {
                let mut value = data.moving.get(&s.id).copied().unwrap_or(f64::from(s.value.unwrap_or(0)));
                let name = if s.monitor.is_empty() {
                    s.label.clone()
                } else {
                    format!("{}  ·  {}", s.label, lum_perf::settings::displays::short(&s.monitor))
                };
                ui.horizontal(|ui| {
                    fixed_label(ui, &name, 220.0, Tone::Primary);
                    let width = (ui.available_width() - 60.0).max(80.0);
                    let r = ui.add_enabled(
                        s.value.is_some(),
                        Slider::new(&mut value, 0.0..=100.0).step(1.0).width(width).name(&name),
                    );
                    ui.add(Text::new(format!("{} %", value.round())).px(12.0).medium().mono());
                    if r.changed() {
                        acts.push(Act::Brightness(s.id.clone(), value.round() as u8));
                    }
                });
            }
        }
    }
    ui.add_space(10.0);
    heading(ui, "Night light");
    if data.tool.is_empty() {
        hint(ui, "Night light needs hyprsunset, gammastep or wlsunset, and none of them is installed.");
        ui.horizontal(|ui| {
            const INSTALL: &str = "sudo pacman -S hyprsunset";
            ui.add(Text::new(INSTALL).px(12.0).mono());
            if ui.add(Button::ghost("Copy")).clicked() {
                ui.ctx().copy_text(INSTALL.to_owned());
            }
        });
        return;
    }
    let mut on = data.night_on;
    let mut kelvin = f64::from(data.kelvin);
    split_row(
        ui,
        |ui| {
            if ui.add(Checkbox::new(&mut on, "Warmer colours, easier on the eyes at night")).changed() {
                acts.push(Act::Night(on.then_some(data.kelvin)));
            }
        },
        |ui| {
            ui.add(Text::new(format!("{} K", data.kelvin)).px(12.0).medium().mono());
        },
    );
    let slider = Slider::new(&mut kelvin, 2000.0..=6400.0)
        .step(100.0)
        .width(ui.available_width())
        .name("Night light warmth");
    if ui.add(slider).changed() {
        acts.push(Act::NightSlider(kelvin.round() as u32));
    }
    ui.horizontal(|ui| {
        for (k, label) in [(5500, "A little"), (4500, "Evening"), (3500, "Night"), (2700, "Candle")] {
            if ui.add(Button::ghost(label)).clicked() {
                acts.push(Act::NightPreset(k));
            }
        }
    });
    if cfg!(windows) {
        hint(ui, "Changes the screen's colour ramp. Windows' own Night light is in Settings → Display.");
    } else {
        hint(ui, &format!("Uses {}.", data.tool));
    }
}

/// (outputs and the default one), (inputs and the default one), each `(id, name)`.
pub type Devices = ((Vec<(String, String)>, String), (Vec<(String, String)>, String));

/// What the Sound page shows.
#[derive(Debug)]
pub struct SoundData<'a> {
    /// (outputs, default), (inputs, default); `None` while being read.
    pub devices: Option<&'a Devices>,
    /// Percent and muted, `None` when it can not be read.
    pub volume: Option<(f64, bool)>,
}

pub fn sound(ui: &mut Ui, data: &SoundData<'_>, acts: &mut Vec<Act>) {
    let id = ui.scope_id().with("sound");
    let empty = (Vec::new(), String::new());
    for (output, label) in [(true, "Output (speakers, headphones)"), (false, "Input (microphone)")] {
        let (devs, default) = match data.devices {
            Some((outs, ins)) => {
                if output {
                    outs
                } else {
                    ins
                }
            }
            None => &empty,
        };
        let mut names: Vec<String> = devs.iter().map(|d| d.1.clone()).collect();
        if names.is_empty() {
            names.push(if data.devices.is_some() { "None found".into() } else { "…".into() });
        }
        let mut at = devs.iter().position(|d| d.0 == *default).unwrap_or(0);
        ui.horizontal(|ui| {
            fixed_label(ui, label, 220.0, Tone::Secondary);
            let r = ui.add_enabled_ui(!devs.is_empty(), |ui| {
                ui.add(Combo::new(id.with(output), &mut at, &names).width((ui.available_width()).max(200.0)))
            });
            if r.inner.changed()
                && let Some((dev, _)) = devs.get(at)
            {
                acts.push(Act::Device { output, id: dev.clone() });
            }
        });
    }
    heading(ui, "Volume");
    let (mut vol, mut muted) = data.volume.unwrap_or((0.0, false));
    vol = vol.min(100.0);
    ui.add_enabled_ui(data.volume.is_some(), |ui| {
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 130.0).max(80.0);
            if ui.add(Slider::new(&mut vol, 0.0..=100.0).step(1.0).width(width).name("Volume")).changed() {
                acts.push(Act::Volume(vol.round() as u8));
            }
            ui.add(Text::new(format!("{} %", vol.round())).px(12.0).medium().mono());
            if ui.add(Checkbox::new(&mut muted, "Mute")).changed() {
                acts.push(Act::Mute(muted));
            }
        });
    });
    if cfg!(windows) && ui.add(Button::new("Windows sound settings…")).clicked() {
        acts.push(Act::WindowsSound);
    }
}

pub fn about(ui: &mut Ui, info: Option<&[(String, String)]>, acts: &mut Vec<Act>) {
    match info {
        None => {
            hint(ui, "Reading…");
        }
        Some(rows) => {
            wide_card(ui, |ui| {
                egui::Grid::new(ui.scope_id().with("about")).num_columns(2).spacing([18.0, 8.0]).show(
                    ui,
                    |ui| {
                        for (k, v) in rows {
                            ui.add(Text::new(k).px(12.0).tone(Tone::Muted));
                            ui.add(Text::new(v).px(13.0).wrap());
                            ui.end_row();
                        }
                    },
                );
            });
        }
    }
    if ui.add(Button::new("Copy all")).clicked() {
        acts.push(Act::CopyAbout);
    }
}
