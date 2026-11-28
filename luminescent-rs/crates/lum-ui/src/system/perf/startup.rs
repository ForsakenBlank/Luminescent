//! Startup apps: what starts by itself when you log in, with a switch each. The list is read on a worker
//! thread by the module (`lum_perf::startup`).

use std::sync::Arc;

use egui::{Rect, Ui, vec2};
use lum_perf::startup::StartupApp;

use super::apps::{Icons, draw_icon};
use crate::system::pages::{hint, scroll_page, wide_card};
use crate::text::Text;
use crate::theme::{Tokens, Tone};
use crate::widgets::{Button, Checkbox};

#[derive(Debug, Default)]
pub struct State {
    /// `None` while reading.
    pub apps: Option<Vec<StartupApp>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    Refresh,
    Toggle(StartupApp, bool),
}

pub fn page(ui: &mut Ui, rect: Rect, state: &mut State, icons: &mut Icons, tokens: &Tokens) -> Vec<Act> {
    let mut acts = Vec::new();
    let sub =
        "What starts by itself when you log in. Fewer makes logging in faster and leaves more memory free.";
    scroll_page(ui, rect, "perf-startup", "Startup apps", sub, |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            if ui.add(Button::new("Refresh")).clicked() {
                acts.push(Act::Refresh);
            }
        });
        let Some(apps) = state.apps.as_mut() else {
            hint(ui, "Reading…");
            return;
        };
        if apps.is_empty() {
            hint(ui, "Nothing starts by itself here.");
        }
        for app in apps.iter_mut() {
            wide_card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
                    let look_up = if app.icon.is_empty() { &app.name } else { &app.icon };
                    let meta = Arc::new(lum_perf::ProcMeta {
                        name: look_up.clone(),
                        proc: look_up.clone(),
                        exe: if cfg!(windows) { program_of(&app.command) } else { String::new() },
                        ..lum_perf::ProcMeta::default()
                    });
                    let texture = icons.get(ui.ctx(), &meta, 0);
                    draw_icon(ui.painter(), icon_rect, texture.as_ref(), &app.name, tokens);
                    let right = 150.0;
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - right).max(80.0));
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add(Text::new(&app.name).px(13.0).medium());
                        ui.add(Text::new(&app.command).px(11.0).mono().tone(Tone::Muted).elide())
                            .on_hover_text(&app.command);
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut on = app.enabled;
                        if ui.add(Checkbox::new(&mut on, "Starts")).changed() {
                            acts.push(Act::Toggle(app.clone(), on));
                            app.enabled = on;
                        }
                        ui.add(Text::new(format!("for {}", app.place)).px(11.0).tone(Tone::Muted));
                    });
                });
            });
        }
    });
    acts
}

/// The program in a Run key's command line: `"C:\x\app.exe" --tray` or `C:\x\app.exe -silent`.
pub fn program_of(command: &str) -> String {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").to_owned();
    }
    command.split(" -").next().unwrap_or("").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_in_run_keys() {
        assert_eq!(program_of(r#""C:\Program Files\App\app.exe" --tray"#), r"C:\Program Files\App\app.exe");
        assert_eq!(program_of(r"C:\Tools\sync.exe -silent"), r"C:\Tools\sync.exe");
        assert_eq!(program_of("steam"), "steam");
    }
}
