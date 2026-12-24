//! Options & HUD: how often it measures, how an app's CPU is counted, and the gaming HUD.

use egui::{Align, Layout, Rect, Ui, UiBuilder, vec2};
use serde_json::{Value, json};

use super::data::{CPU_MODES, HUD_ITEMS, INTERVALS};
use crate::text::Text;
use crate::theme::Tone;
use crate::widgets::{Button, Checkbox, Combo, Slider, SpinBox};

/// The nine places, as Settings names them.
pub const ANCHORS: &[(&str, &str)] = &[
    ("tl", "Top left"),
    ("tc", "Top centre"),
    ("tr", "Top right"),
    ("ml", "Middle left"),
    ("mc", "Centre of screen"),
    ("mr", "Middle right"),
    ("bl", "Bottom left"),
    ("bc", "Bottom centre"),
    ("br", "Bottom right"),
];
const LAYOUTS: &[(&str, &str)] = &[("column", "One under the other"), ("row", "In a row")];

const FILLS: &[(&str, &str)] = &[
    ("stretch", "The graphs fill the row"),
    ("pack", "Packed, the next one moves up"),
    ("as_is", "As they are"),
];

const ACCENTS: &[(&str, &str)] = &[
    ("", "The theme's accent"),
    ("#FFFFFF", "White"),
    ("#3DBE96", "Green"),
    ("#4FC3D9", "Cyan"),
    ("#E5C14B", "Yellow"),
    ("#E0894E", "Orange"),
    ("#D6409F", "Pink"),
];

/// Ready-made HUDs: name, what it is, the values.
fn presets() -> [(&'static str, &'static str, Value); 3] {
    [
        (
            "Minimal",
            "How busy the graphics card and the processor are, and nothing else",
            json!({"elements": ["cpu", "gpu"], "layout": "column", "graphs": false, "size": 11}),
        ),
        (
            "Full",
            "Everything there is to read, with small graphs",
            json!({"elements": HUD_ITEMS.iter().map(|i| i.0).collect::<Vec<_>>(), "layout": "column",
                   "graphs": true, "size": 11}),
        ),
        (
            "Bar",
            "One line at the top of the screen",
            json!({"elements": ["cpu", "cpu_temp", "gpu", "gpu_temp", "vram", "ram", "clock"], "layout": "row",
                   "graphs": false, "anchor": "tc", "y": 0}),
        ),
    ]
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// A top-level value changed (`interval`, `cpu_mode`).
    Put(&'static str, Value),
    /// A HUD value changed.
    Hud(&'static str, Value),
    /// Several of them at once.
    HudPreset(Value),
    ToggleHud,
    /// Read again what was left out after a freeze.
    RetryReads,
}

fn index_of<T: PartialEq>(list: &[(T, &str)], value: &T) -> usize {
    list.iter().position(|(v, _)| v == value).unwrap_or(0)
}

pub fn page(ui: &mut Ui, rect: Rect, data: &Value) -> Vec<Act> {
    let mut acts = Vec::new();
    let inner = rect.shrink2(vec2(20.0, 16.0));
    let mut ui = ui.new_child(UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
    egui::ScrollArea::vertical().id_salt("perf-options-page").auto_shrink([false, false]).show(
        &mut ui,
        |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            body(ui, data, &mut acts);
        },
    );
    acts
}

fn body(ui: &mut Ui, data: &Value, acts: &mut Vec<Act>) {
    crate::widgets::page_header(ui, "Options", "How often it measures, and the gaming HUD.", |_| {});
    egui::Grid::new("perf-options").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
        let mut at = index_of(INTERVALS, &data["interval"].as_f64().unwrap_or(1.0));
        let labels: Vec<&str> = INTERVALS.iter().map(|i| i.1).collect();
        ui.add(Text::new("Measure").px(13.0));
        if ui.add(Combo::new(ui.scope_id().with("perf-interval"), &mut at, &labels).width(300.0)).changed() {
            acts.push(Act::Put("interval", json!(INTERVALS[at].0)));
        }
        ui.end_row();
        let mut at = index_of(CPU_MODES, &data["cpu_mode"].as_str().unwrap_or("total"));
        let labels: Vec<&str> = CPU_MODES.iter().map(|i| i.1).collect();
        ui.add(Text::new("CPU % of an app").px(13.0));
        if ui.add(Combo::new(ui.scope_id().with("perf-cpu-mode"), &mut at, &labels).width(300.0)).changed() {
            acts.push(Act::Put("cpu_mode", json!(CPU_MODES[at].0)));
        }
        ui.end_row();
        let fill = data["card_fill"].as_str().unwrap_or("stretch");
        let mut at = index_of(FILLS, &fill);
        let labels: Vec<&str> = FILLS.iter().map(|i| i.1).collect();
        ui.add(Text::new("Cards of different height").px(13.0));
        if ui.add(Combo::new(ui.scope_id().with("perf-fill"), &mut at, &labels).width(300.0)).changed() {
            acts.push(Act::Put("card_fill", json!(FILLS[at].0)));
        }
        ui.end_row();
    });
    for (key, text) in
        [("graph_hover", "Values where the mouse is on a graph"), ("graph_grid", "Lines across the graphs")]
    {
        let mut on = data[key].as_bool().unwrap_or(true);
        if ui.add(Checkbox::new(&mut on, text)).changed() {
            acts.push(Act::Put(key, json!(on)));
        }
    }
    ui.add(
        Text::new("It only measures while a Performance page or the HUD is on screen, or while alerts, rules or automatic Game mode need it.")
            .px(12.0)
            .tone(Tone::Muted)
            .wrap(),
    );
    let skipped = lum_perf::reads::skipped();
    if !skipped.is_empty() {
        let text = format!(
            "Left out, because the computer or Luminescent stopped while reading it: {}.",
            skipped.join(", ")
        );
        ui.add(Text::new(text).px(12.0).tone(Tone::Secondary).wrap());
        if ui.add(Button::new("Try them again")).clicked() {
            acts.push(Act::RetryReads);
        }
    }
    ui.add_space(4.0);
    ui.add(Text::new("GAMING HUD").px(10.5).semibold().mono().spacing(0.14).tone(Tone::Muted));
    let hud = &data["hud"];
    ui.horizontal(|ui| {
        ui.add(
            Text::new("A small readout that stays on top of games in a corner of the screen. Give it a key in Settings → Performance.")
                .px(12.0)
                .tone(Tone::Muted)
                .wrap(),
        );
    });
    ui.horizontal(|ui| {
        if ui.add(Button::primary("Show / hide the HUD")).clicked() {
            acts.push(Act::ToggleHud);
        }
        for (name, about, values) in presets() {
            if crate::widgets::tip(ui.add(Button::new(name)), about).clicked() {
                acts.push(Act::HudPreset(values));
            }
        }
    });
    let on: Vec<&str> = hud["elements"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    egui::Grid::new("perf-hud-items").num_columns(3).spacing(vec2(16.0, 4.0)).show(ui, |ui| {
        for (i, (key, label)) in HUD_ITEMS.iter().enumerate() {
            let mut checked = on.contains(key);
            if ui.add(Checkbox::new(&mut checked, *label)).changed() {
                // kept in the order of the list, as Python sorts them
                let next: Vec<&str> = HUD_ITEMS
                    .iter()
                    .map(|(k, _)| *k)
                    .filter(|k| if k == key { checked } else { on.contains(k) })
                    .collect();
                acts.push(Act::Hud("elements", json!(next)));
            }
            if i % 3 == 2 {
                ui.end_row();
            }
        }
    });
    egui::Grid::new("perf-hud-form").num_columns(2).spacing(vec2(12.0, 8.0)).show(ui, |ui| {
        let mut at = index_of(ANCHORS, &hud["anchor"].as_str().unwrap_or("tl"));
        let labels: Vec<&str> = ANCHORS.iter().map(|a| a.1).collect();
        ui.add(Text::new("Where").px(13.0));
        if ui.add(Combo::new(ui.scope_id().with("perf-hud-anchor"), &mut at, &labels).width(200.0)).changed()
        {
            acts.push(Act::Hud("anchor", json!(ANCHORS[at].0)));
        }
        ui.end_row();
        let mut screens = vec![("cursor".to_owned(), "The one the mouse is on when it opens".to_owned())];
        screens.extend(crate::window::screens().into_iter().map(|s| (s.name.clone(), s.name)));
        let set = hud["screen"].as_str().unwrap_or("cursor");
        if !screens.iter().any(|(key, _)| key == set) {
            screens.push((set.to_owned(), format!("{set} (not there now)")));
        }
        let mut at = screens.iter().position(|(key, _)| key == set).unwrap_or(0);
        let labels: Vec<&str> = screens.iter().map(|(_, label)| label.as_str()).collect();
        ui.add(Text::new("Screen").px(13.0));
        if ui.add(Combo::new(ui.scope_id().with("perf-hud-screen"), &mut at, &labels).width(300.0)).changed()
        {
            acts.push(Act::Hud("screen", json!(screens[at].0)));
        }
        ui.end_row();
        ui.add(Text::new("Away from the edge").px(13.0));
        ui.horizontal(|ui| {
            for (key, name) in [("x", "Across"), ("y", "Down")] {
                let mut away = hud[key].as_f64().unwrap_or(12.0);
                let spin = SpinBox::new(&mut away, 0.0..=600.0).suffix(" px").width(96.0).name(name);
                if crate::widgets::tip(ui.add(spin), name).changed() {
                    acts.push(Act::Hud(key, json!(away.round() as i64)));
                }
            }
        });
        ui.end_row();
        let mut at = index_of(LAYOUTS, &hud["layout"].as_str().unwrap_or("column"));
        let labels: Vec<&str> = LAYOUTS.iter().map(|a| a.1).collect();
        ui.add(Text::new("Layout").px(13.0));
        if ui.add(Combo::new(ui.scope_id().with("perf-hud-layout"), &mut at, &labels).width(200.0)).changed()
        {
            acts.push(Act::Hud("layout", json!(LAYOUTS[at].0)));
        }
        ui.end_row();
        let mut size = hud["size"].as_f64().unwrap_or(11.0);
        ui.add(Text::new("Text size").px(13.0));
        if ui.add(SpinBox::new(&mut size, 8.0..=28.0).suffix(" px").width(90.0)).changed() {
            acts.push(Act::Hud("size", json!(size.round() as i64)));
        }
        ui.end_row();
        let mut opacity = hud["opacity"].as_f64().unwrap_or(0.78) * 100.0;
        ui.add(Text::new("Background").px(13.0));
        if ui.add(Slider::new(&mut opacity, 0.0..=100.0).step(1.0).width(200.0)).changed() {
            acts.push(Act::Hud("opacity", json!(opacity.round() / 100.0)));
        }
        ui.end_row();
        let mut at = index_of(ACCENTS, &hud["accent"].as_str().unwrap_or(""));
        let labels: Vec<&str> = ACCENTS.iter().map(|a| a.1).collect();
        ui.add(Text::new("Colour of the names").px(13.0));
        if ui.add(Combo::new(ui.scope_id().with("perf-hud-accent"), &mut at, &labels).width(200.0)).changed()
        {
            acts.push(Act::Hud("accent", json!(ACCENTS[at].0)));
        }
        ui.end_row();
        let mut radius = hud["radius"].as_f64().unwrap_or(8.0);
        ui.add(Text::new("Rounded corners").px(13.0));
        if ui.add(SpinBox::new(&mut radius, 0.0..=30.0).suffix(" px").width(90.0)).changed() {
            acts.push(Act::Hud("radius", json!(radius.round() as i64)));
        }
        ui.end_row();
    });
    let mut through = hud["click_through"].as_bool().unwrap_or(true);
    if ui.add(Checkbox::new(&mut through, "Clicks go through it (to the game underneath)")).changed() {
        acts.push(Act::Hud("click_through", json!(through)));
    }
    for (key, usual, text) in [
        ("graphs", false, "Small graphs of the last minute beside CPU, GPU, VRAM and RAM"),
        ("border", false, "A thin border"),
        ("remember", true, "On again after a restart when it was on"),
    ] {
        let mut on = hud[key].as_bool().unwrap_or(usual);
        if ui.add(Checkbox::new(&mut on, text)).changed() {
            acts.push(Act::Hud(key, json!(on)));
        }
    }
}
