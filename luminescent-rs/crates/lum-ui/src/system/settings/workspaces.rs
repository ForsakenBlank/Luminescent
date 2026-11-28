//! Workspaces: workspace sets on Hyprland, said plainly: what the keys do, how many workspaces, what happens at
//! the end of a set. The engine is `lum_hypr::workspaces`; this page edits its settings.

use egui::Ui;
use serde_json::Value;
#[cfg(unix)]
use serde_json::json;

use crate::system::pages::hint;
#[cfg(unix)]
use crate::system::pages::{heading, split_row, wide_card};
#[cfg(unix)]
use crate::text::Text;
#[cfg(unix)]
use crate::widgets::{Checkbox, Combo, SpinBox};

#[cfg(unix)]
use lum_hypr::workspaces::{ANIMS, Config, WRAPS, config, layout};

/// The settings changed: key and new value.
pub type Put = (&'static str, Value);

/// The map of workspaces as Python's page writes it, one line per set.
#[cfg(unix)]
pub fn map_text(cfg: &Config, order: &[String]) -> String {
    let mut rows = Vec::new();
    for (name, sets) in layout(cfg, order) {
        if !name.is_empty() {
            rows.push(name.clone());
        }
        for (n, nums) in sets.iter().enumerate() {
            let indent = if name.is_empty() { "" } else { "  " };
            let nums: Vec<String> = nums.iter().map(|i| format!("{i:>2}")).collect();
            rows.push(format!("{indent}Set {}:  {}", n + 1, nums.join("  ")));
        }
    }
    rows.join("\n")
}

/// What the keys do with these settings.
#[cfg(unix)]
pub fn keys_text(cfg: &Config) -> String {
    let mut keys = vec!["Ctrl+Super+← / →   the workspace before / after, along a row".to_owned()];
    if cfg.sets > 1 {
        keys.push("Ctrl+Super+↑ / ↓   the same spot in the row above / below".into());
    }
    if cfg.move_keys {
        keys.push("…with Shift   the window comes along".into());
    }
    if cfg.digits {
        keys.push(format!("Ctrl+Super+1…{}   straight to that workspace of the row", cfg.per.min(9)));
    }
    keys.join("\n")
}

/// `available`: Hyprland with a Lua config (None while it is being asked); `order`: the monitors in the order
/// their blocks go.
#[cfg(unix)]
pub fn page(ui: &mut Ui, saved: &Value, available: Option<bool>, order: &[String]) -> Vec<Put> {
    let mut puts = Vec::new();
    match available {
        None => {
            hint(ui, "Asking Hyprland…");
            return puts;
        }
        Some(false) => {
            hint(ui, "This needs Hyprland 0.55 or newer with a Lua config (hyprland.lua).");
            return puts;
        }
        Some(true) => {}
    }
    let cfg = config(saved);
    let id = ui.scope_id().with("workspaces");
    let mut on = cfg.on;
    if ui.add(Checkbox::new(&mut on, "Use workspace sets")).changed() {
        puts.push(("on", json!(on)));
    }
    hint(
        ui,
        "On: Luminescent takes over Ctrl+Super+arrow keys. Off: your own Hyprland keys come back (its config is reloaded). Nothing below does anything while this is off.",
    );
    let many = order.len() > 1;
    ui.add_enabled_ui(cfg.on, |ui| {
        card(ui, "Your workspaces", |ui| {
            ui.add(Text::new(map_text(&cfg, order)).px(12.0).medium().mono());
            hint(ui, &keys_text(&cfg));
        });
        card(ui, "How many", |ui| {
            for (key, label, help, now) in [
                ("per", "Workspaces in a set", "How many workspaces Left / Right go through (one row).", cfg.per),
                ("sets", "Number of sets", "How many rows Up / Down go through. 1 = no Up / Down.", cfg.sets),
            ] {
                let mut n = now as f64;
                split_row(
                    ui,
                    |ui| {
                        ui.add(Text::new(label).px(13.0));
                    },
                    |ui| {
                        if ui.add(SpinBox::new(&mut n, 1.0..=10.0).width(80.0).name(label)).changed() {
                            puts.push((key, json!(n.round() as i64)));
                        }
                    },
                );
                hint(ui, help);
            }
            if many {
                check(ui, &cfg, &mut puts, "split", "Every monitor has its own sets", "Each monitor gets its own rows, so the keys never move you to the other screen. Off: all monitors share the same workspaces.");
                let mut names = order.to_vec();
                names.sort();
                let mut labels = vec!["Automatic".to_owned()];
                labels.extend(names.iter().cloned());
                let mut at = names.iter().position(|n| *n == cfg.first).map_or(0, |p| p + 1);
                split_row(
                    ui,
                    |ui| {
                        ui.add(Text::new("Monitor that gets workspace 1").px(13.0));
                    },
                    |ui| {
                        if ui.add(Combo::new(id.with("first"), &mut at, &labels).width(200.0)).changed() {
                            let first = if at == 0 { String::new() } else { names[at - 1].clone() };
                            puts.push(("first", json!(first)));
                        }
                    },
                );
                hint(ui, "Automatic: the monitor your Hyprland config gives workspace 1 to, else the leftmost. The other monitor carries on after it.");
            }
        });
        card(ui, "At the end of a set", |ui| {
            pick(ui, id.with("wrap"), "Right on the last workspace (or Left on the first)", WRAPS, &cfg.wrap, "wrap", &mut puts);
            hint(ui, "The same goes for Up on the first set and Down on the last.");
            check(ui, &cfg, &mut puts, "named", "Include named workspaces (like \"gaming\")", "A workspace with a name instead of a number comes after the last workspace of the set, so the arrow keys reach the windows on it. Off: the arrow keys skip it.");
        });
        card(ui, "Animation", |ui| {
            pick(ui, id.with("anim"), "Switching workspaces looks like", ANIMS, &cfg.anim, "anim", &mut puts);
            hint(ui, "Slide: Right brings the next workspace in from the right, Left from the left, Up from the top and Down from the bottom, also when it goes round from the last to the first.");
        });
        card(ui, "More keys", |ui| {
            check(ui, &cfg, &mut puts, "move_keys", "Hold Shift as well to take the window along", "Ctrl+Super+Shift+arrow moves the window you are using to that workspace and follows it.");
            check(ui, &cfg, &mut puts, "digits", "Ctrl+Super+1…9 jump to that workspace of the set you are in", "On the second set, Ctrl+Super+2 is its second workspace. Takes over your own Ctrl+Super+number keys.");
            check(ui, &cfg, &mut puts, "scroll", "Super + scroll wheel goes left / right too", "");
            check(ui, &cfg, &mut puts, "scroll_invert", "Scroll the other way", "Scrolling down goes right instead of left.");
        });
        card(ui, "Extras", |ui| {
            check(ui, &cfg, &mut puts, "persistent", "Keep every workspace even when it is empty", "All workspaces of all sets exist from the start, so the bar shows them and they stay on their monitor.");
            check(ui, &cfg, &mut puts, "bar", "Caelestia's bar shows the set you are in", "The bar shows one set at a time (sets bar.workspaces.shown in Caelestia's shell.json).");
        });
    });
    puts
}

#[cfg(not(unix))]
pub fn page(ui: &mut Ui, _saved: &Value, _available: Option<bool>, _order: &[String]) -> Vec<Put> {
    hint(ui, "This needs Hyprland 0.55 or newer with a Lua config (hyprland.lua).");
    Vec::new()
}

#[cfg(unix)]
fn card(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    ui.add_space(4.0);
    heading(ui, title);
    wide_card(ui, add);
}

#[cfg(unix)]
fn check(ui: &mut Ui, cfg: &Config, puts: &mut Vec<Put>, key: &'static str, label: &str, help: &str) {
    let mut on = match key {
        "split" => cfg.split,
        "named" => cfg.named,
        "move_keys" => cfg.move_keys,
        "digits" => cfg.digits,
        "scroll" => cfg.scroll,
        "scroll_invert" => cfg.scroll_invert,
        "persistent" => cfg.persistent,
        _ => cfg.bar,
    };
    if ui.add(Checkbox::new(&mut on, label)).changed() {
        puts.push((key, json!(on)));
    }
    if !help.is_empty() {
        hint(ui, help);
    }
}

#[cfg(unix)]
fn pick(
    ui: &mut Ui,
    id: egui::Id,
    label: &str,
    list: &[(&str, &str)],
    now: &str,
    key: &'static str,
    puts: &mut Vec<Put>,
) {
    let labels: Vec<&str> = list.iter().map(|(_, t)| *t).collect();
    let mut at = list.iter().position(|(v, _)| *v == now).unwrap_or(0);
    split_row(
        ui,
        |ui| {
            ui.add(Text::new(label).px(13.0));
        },
        |ui| {
            if ui.add(Combo::new(id, &mut at, &labels).width(320.0)).changed() {
                puts.push((key, json!(list[at].0)));
            }
        },
    );
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn the_map_reads_as_python_wrote_it() {
        let cfg = config(&json!({"on": true, "per": 3, "sets": 2}));
        assert_eq!(map_text(&cfg, &["DP-1".into()]), "Set 1:   1   2   3\nSet 2:   4   5   6");
        let two = map_text(&cfg, &["DP-1".into(), "HDMI-A-1".into()]);
        assert!(two.starts_with("DP-1\n  Set 1:   1   2   3"), "{two}");
        assert!(two.ends_with("  Set 2:  10  11  12"), "{two}");
        let keys = keys_text(&config(&json!({"digits": true, "per": 12})));
        assert!(keys.contains("Ctrl+Super+1…9") && keys.contains("with Shift"));
    }
}
