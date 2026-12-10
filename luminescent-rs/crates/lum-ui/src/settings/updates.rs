//! Settings → General → Updates (`UpdatesWidget` in `settings_ui.py`): the version you have, a check button,
//! and every release with a button to install it (newer ones update, older ones downgrade).

use std::collections::HashSet;

use egui::{Align, Layout, Ui};
use lum_core::version;
use lum_update::Release;

use super::{Ask, Env, SettingsUi, dialog_id};
use crate::dialog::AskDialog;
use crate::text::{hint, label, mono};
use crate::theme::Tone;
use crate::widgets::{Button, layout};

/// What the list knows so far.
#[derive(Debug, Clone, Default)]
pub enum Releases {
    /// Not asked yet: the list fills in by itself the first time you look.
    #[default]
    NotAsked,
    Asking,
    Got(Vec<Release>),
    Failed(String),
}

#[derive(Debug, Default)]
pub struct UpdatesView {
    releases: Releases,
    /// Tags whose notes are unfolded.
    notes: HashSet<String>,
    more: bool,
    /// "Getting v2.0.0…" after a button was pressed.
    getting: Option<String>,
}

/// A release to install, from the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallAsk {
    pub release: Release,
}

impl SettingsUi {
    /// The releases GitHub listed, or why it could not be asked.
    pub fn releases_got(&mut self, got: Result<Vec<Release>, String>) {
        self.updates.releases = match got {
            Ok(list) => Releases::Got(list),
            Err(e) => Releases::Failed(e),
        };
    }

    pub fn releases(&self) -> &Releases {
        &self.updates.releases
    }

    fn check_releases(&mut self) {
        self.updates.releases = Releases::Asking;
        self.out.check_releases = true;
    }

    pub(super) fn updates(&mut self, ui: &mut Ui, env: &Env<'_>) {
        if matches!(self.updates.releases, Releases::NotAsked) {
            self.check_releases();
        }
        let asking = matches!(self.updates.releases, Releases::Asking);
        ui.horizontal(|ui| {
            ui.add(label(format!("You have Luminescent {}", env.version)).px(14.0).semibold());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add_enabled(!asking, Button::primary("Check for updates")).clicked() {
                    self.check_releases();
                }
            });
        });
        let status = match (&self.updates.getting, &self.updates.releases) {
            (Some(tag), _) => format!("Getting {tag}… Luminescent restarts by itself when it is ready."),
            (None, Releases::Asking) => "Asking GitHub…".to_owned(),
            (None, Releases::Failed(e)) => format!("Could not reach GitHub: {e}"),
            (None, Releases::Got(list)) if list.is_empty() => "No releases found.".to_owned(),
            (None, Releases::Got(list)) if version::newer(&list[0].tag, env.version) => {
                format!("{} is out. Install it below; your notes and settings are kept.", list[0].tag)
            }
            (None, Releases::Got(_)) => {
                "You have the newest version. Older ones are listed if you want to go back.".to_owned()
            }
            (None, Releases::NotAsked) => String::new(),
        };
        let status = if env.can_update {
            status
        } else {
            let cannot = "This copy can not replace itself (it is not a download, or the folder is read-only); \
                          the buttons open the download page instead.";
            if status.is_empty() { cannot.to_owned() } else { format!("{status}\n{cannot}") }
        };
        if !status.is_empty() {
            ui.add(hint(status).px(12.0).wrap());
        }
        let Releases::Got(list) = &self.updates.releases else { return };
        let list = list.clone();
        // the newest few, the rest behind a button so a long history does not fill the page
        let shown = if list.len() > 6 { 5 } else { list.len() };
        for (i, release) in list.iter().take(shown).enumerate() {
            self.release_row(ui, release, i == 0, env);
        }
        let rest = &list[shown..];
        if !rest.is_empty() {
            let text =
                if self.updates.more { "Show fewer".to_owned() } else { format!("Show {} more", rest.len()) };
            if ui.add(Button::ghost(text)).clicked() {
                self.updates.more = !self.updates.more;
            }
            if self.updates.more {
                for release in rest {
                    self.release_row(ui, release, false, env);
                }
            }
        }
    }

    fn release_row(&mut self, ui: &mut Ui, release: &Release, newest: bool, env: &Env<'_>) {
        let installed = version::same(&release.tag, env.version);
        let (verb, button) = if installed {
            ("Reinstall", Button::ghost("Reinstall"))
        } else if version::newer(&release.tag, env.version) {
            ("Update", Button::primary("Update"))
        } else {
            ("Downgrade", Button::new("Downgrade"))
        };
        layout::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(mono(&release.tag).px(13.0).semibold());
                ui.add(label(&release.date).px(11.0).tone(Tone::Muted));
                if newest {
                    ui.add(mono("NEWEST").px(9.5).semibold().spacing(0.12).tone(Tone::Accent));
                }
                if installed {
                    ui.add(mono("INSTALLED").px(9.5).semibold().spacing(0.12).tone(Tone::Accent));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(button).clicked() {
                        self.install_pressed(release, verb);
                    }
                    if ui.add(Button::ghost("What changed")).clicked()
                        && !self.updates.notes.remove(&release.tag)
                    {
                        self.updates.notes.insert(release.tag.clone());
                    }
                });
            });
            if self.updates.notes.contains(&release.tag) {
                let notes: String = release.notes.replace("**", "").chars().take(1800).collect();
                let notes = if notes.is_empty() { "No notes.".to_owned() } else { notes };
                ui.add(label(notes).px(12.0).tone(Tone::Secondary).wrap());
            }
        });
    }

    fn install_pressed(&mut self, release: &Release, verb: &str) {
        if verb == "Downgrade" {
            let text = format!(
                "Go back to {}? Luminescent restarts into it. Your notes and settings are kept, but settings added in \
                 newer versions are ignored by the older one.",
                release.tag
            );
            let dialog = AskDialog::confirm(dialog_id(), "Downgrade", &text, "Downgrade", "Cancel", false);
            self.ask(Ask::Downgrade(release.clone()), dialog);
            return;
        }
        self.install(release.clone());
    }

    pub(super) fn install(&mut self, release: Release) {
        self.updates.getting = Some(release.tag.clone());
        self.out.install = Some(InstallAsk { release });
    }

    /// An install did not happen after all (it failed, or this copy can not update itself).
    pub fn install_ended(&mut self) {
        self.updates.getting = None;
    }
}
