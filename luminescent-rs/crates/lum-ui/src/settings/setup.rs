//! Settings → General → Check my setup: what did not start, which hotkeys were refused and which optional
//! programs are missing, with the command that installs each. It used to be spread over notifications and the
//! log.

use egui::Ui;

use super::SettingsUi;
use crate::text::{hint, label};
use crate::theme::Tone;
use crate::widgets::Button;

/// One line of the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub good: bool,
    pub what: String,
    /// What it means, or what to do about it.
    pub text: String,
    /// A command that puts it right, to copy.
    pub command: String,
}

impl Check {
    pub fn good(what: impl Into<String>) -> Check {
        Check { good: true, what: what.into(), text: String::new(), command: String::new() }
    }

    pub fn bad(what: impl Into<String>, text: impl Into<String>) -> Check {
        Check { good: false, what: what.into(), text: text.into(), command: String::new() }
    }

    pub fn fix(self, command: impl Into<String>) -> Check {
        Check { command: command.into(), ..self }
    }
}

#[derive(Debug, Default)]
pub struct SetupView {
    asking: bool,
    found: Option<Vec<Check>>,
}

impl SettingsUi {
    /// The app looked: what it found.
    pub fn setup_checked(&mut self, found: Vec<Check>) {
        self.setup.asking = false;
        self.setup.found = Some(found);
    }

    pub(super) fn setup_check(&mut self, ui: &mut Ui) {
        let asking = self.setup.asking;
        let text = if asking { "Looking…" } else { "Check now" };
        if ui.add_enabled(!asking, Button::new(text)).clicked() {
            self.setup.asking = true;
            self.out.check_setup = true;
        }
        let Some(found) = &self.setup.found else {
            ui.add(
                hint("Shows what did not start, hotkeys that are not registered and missing programs.")
                    .px(12.0),
            );
            return;
        };
        let bad = found.iter().filter(|c| !c.good).count();
        let summary = match bad {
            0 => "Everything works.".to_owned(),
            1 => "One thing needs a look.".to_owned(),
            n => format!("{n} things need a look."),
        };
        ui.add(label(summary).px(13.0).semibold());
        let mut copy = None;
        for check in found.iter().filter(|c| !c.good).chain(found.iter().filter(|c| c.good)) {
            let (mark, tone) = if check.good { ("✓", Tone::Muted) } else { ("⚠", Tone::Primary) };
            ui.add(label(format!("{mark}  {}", check.what)).px(12.5).tone(tone).wrap());
            if !check.text.is_empty() {
                ui.add(hint(check.text.as_str()).px(12.0).wrap());
            }
            if !check.command.is_empty() {
                ui.horizontal(|ui| {
                    ui.add(crate::text::mono(check.command.as_str()).px(11.5).tone(Tone::Secondary));
                    if ui.add(Button::ghost("Copy")).clicked() {
                        copy = Some(check.command.clone());
                    }
                });
            }
        }
        if let Some(command) = copy
            && let Err(e) = lum_platform::clipboard::set_text(&command)
        {
            tracing::warn!("could not copy the command: {e}");
        }
    }
}
