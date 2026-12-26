//! Settings → General → Updates (`UpdatesWidget` in `settings_ui.py`): the version you have, a check button,
//! and every release with a button to install it (newer ones update, older ones downgrade).

use std::collections::HashSet;
use std::time::{Duration, Instant};

use egui::{Align, Layout, Sense, Ui, vec2};
use lum_core::version;
use lum_update::Release;

use super::{Ask, Env, SettingsUi, dialog_id};
use crate::dialog::AskDialog;
use crate::text::{hint, label, mono};
use crate::theme::{Tokens, Tone};
use crate::tools::notes::markdown;
use crate::widgets::{Button, layout};

/// How long the list waits for GitHub before it offers to try again. The request itself gives up after 15 s; this
/// covers an answer that never arrives at all.
const GIVE_UP: Duration = Duration::from_secs(20);

/// Notes longer than this are folded behind "Show all".
const NOTES_FOLD: usize = 1800;

/// The whole history of changes, for "Full changelog".
pub fn changelog_url() -> String {
    format!("https://github.com/{}/blob/main/CHANGELOG.md", lum_core::paths::REPO)
}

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
    step: Option<lum_update::Step>,
    /// Why the last install did not work.
    failed: String,
    /// When the list was asked for, so a lost answer does not leave the page waiting for ever.
    asked_at: Option<Instant>,
    /// When the list last came back.
    fetched_at: Option<Instant>,
    /// Tags whose long notes are shown in full.
    full_notes: HashSet<String>,
    /// The version "Skip this version" was pressed for (`general.skip_version`).
    pub(super) skipped: String,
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
        self.updates.asked_at = None;
        self.updates.fetched_at = Some(Instant::now());
    }

    pub fn releases(&self) -> &Releases {
        &self.updates.releases
    }

    fn check_releases(&mut self) {
        self.updates.releases = Releases::Asking;
        self.updates.asked_at = Some(Instant::now());
        self.out.check_releases = true;
    }

    /// Gives up on an answer that is overdue, or wakes the page once when it will be.
    fn give_up_if_overdue(&mut self, ctx: &egui::Context) {
        let Some(asked) = self.updates.asked_at else { return };
        let waited = asked.elapsed();
        if waited >= GIVE_UP {
            self.updates.releases = Releases::Failed("GitHub did not answer. Try again.".to_owned());
            self.updates.asked_at = None;
        } else {
            ctx.request_repaint_after(GIVE_UP - waited);
        }
    }

    pub(super) fn updates(&mut self, ui: &mut Ui, env: &Env<'_>) {
        if matches!(self.updates.releases, Releases::NotAsked) {
            self.check_releases();
        }
        if matches!(self.updates.releases, Releases::Asking) {
            self.give_up_if_overdue(ui.ctx());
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
            (None, _) if !self.updates.failed.is_empty() => self.updates.failed.clone(),
            (None, Releases::Asking) => "Asking GitHub…".to_owned(),
            (None, Releases::Failed(e)) if e.starts_with("GitHub did not answer") => e.clone(),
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
        if let (Some(_), Some(step)) = (&self.updates.getting, &self.updates.step) {
            let tokens = Tokens::of(ui.ctx());
            ui.add(hint(&step.text).px(12.0));
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width().min(420.0), 5.0), Sense::hover());
            crate::system::graph::meter(
                ui.painter(),
                bar,
                f64::from(step.done.unwrap_or(0.0)),
                tokens.p.primary,
                &tokens,
            );
        }
        ui.horizontal(|ui| {
            if let Some(at) = self.updates.fetched_at {
                ui.add(hint(checked_ago(at.elapsed())).px(11.0));
            }
            if ui.add(Button::ghost("Full changelog")).clicked() {
                open_link(&changelog_url());
            }
        });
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
                    ui.add(mono("NEWEST").px(10.5).semibold().spacing(0.12).tone(Tone::Accent));
                }
                if installed {
                    ui.add(mono("INSTALLED").px(10.5).semibold().spacing(0.12).tone(Tone::Accent));
                }
                let skipped = version::same(&release.tag, &self.updates.skipped);
                if skipped {
                    ui.add(mono("SKIPPED").px(10.5).semibold().spacing(0.12).tone(Tone::Muted));
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(button).clicked() {
                        self.install_pressed(release, verb);
                    }
                    if newest && verb == "Update" {
                        let (text, tip) = if skipped {
                            ("Don't skip", "Tell me about this version again.")
                        } else {
                            (
                                "Skip this version",
                                "No reminder about this version; the next one is announced as usual.",
                            )
                        };
                        if ui.add(Button::ghost(text)).on_hover_text(tip).clicked() {
                            let tag = if skipped { String::new() } else { release.tag.clone() };
                            self.updates.skipped = tag.clone();
                            self.out.skip_version = Some(tag);
                        }
                    }
                    if ui.add(Button::ghost("What changed")).clicked()
                        && !self.updates.notes.remove(&release.tag)
                    {
                        self.updates.notes.insert(release.tag.clone());
                    }
                });
            });
            if self.updates.notes.contains(&release.tag) {
                self.release_notes(ui, release);
            }
        });
    }

    /// The release's notes as Markdown, long ones folded behind "Show all".
    fn release_notes(&mut self, ui: &mut Ui, release: &Release) {
        let notes = release.notes.trim();
        if notes.is_empty() {
            ui.add(label("No notes.").px(12.0).tone(Tone::Secondary));
            return;
        }
        let full = self.updates.full_notes.contains(&release.tag);
        let long = notes.chars().count() > NOTES_FOLD;
        let shown = if long && !full { fold_notes(notes) } else { notes.to_owned() };
        ui.scope(|ui| {
            if let Some(url) = markdown::show(ui, &shown, 12.0, false).link {
                open_link(&url);
            }
        });
        if long {
            let text = if full { "Show less" } else { "Show all" };
            if ui.add(Button::ghost(text)).clicked() && !self.updates.full_notes.remove(&release.tag) {
                self.updates.full_notes.insert(release.tag.clone());
            }
        }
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
        self.updates.step = None;
        self.updates.failed.clear();
        self.out.install = Some(InstallAsk { release });
    }

    /// How far the download is.
    pub fn install_step(&mut self, step: lum_update::Step) {
        self.updates.step = Some(step);
    }

    /// An install did not happen after all (it failed, or this copy can not update itself).
    pub fn install_ended(&mut self) {
        self.updates.getting = None;
    }

    /// The same with the reason, which stays on the page.
    pub fn install_failed(&mut self, why: &str) {
        self.updates.getting = None;
        self.updates.failed = format!("The update failed: {why}");
    }
}

/// The first part of long notes, cut at a line break so a Markdown list or table is not split mid-line.
fn fold_notes(notes: &str) -> String {
    let mut out = String::new();
    for line in notes.lines() {
        if out.chars().count() + line.chars().count() > NOTES_FOLD {
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    if out.is_empty() { notes.chars().take(NOTES_FOLD).collect() } else { out }
}

/// "Checked just now", "Checked 5 minutes ago".
fn checked_ago(waited: Duration) -> String {
    match waited.as_secs() / 60 {
        0 => "Checked just now".to_owned(),
        1 => "Checked a minute ago".to_owned(),
        n if n < 60 => format!("Checked {n} minutes ago"),
        n if n < 120 => "Checked an hour ago".to_owned(),
        n => format!("Checked {} hours ago", n / 60),
    }
}

/// Opens a web page from the notes or the changelog button (only web links, as the notes module allows).
fn open_link(url: &str) {
    if !markdown::safe_link(url) {
        return;
    }
    if let Err(e) = lum_platform::runner::open_path(url) {
        tracing::warn!("could not open {url}: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_notes_are_folded_at_a_line_break() {
        let notes = (0..200).map(|i| format!("- change number {i}")).collect::<Vec<_>>().join("\n");
        let folded = fold_notes(&notes);
        assert!(folded.chars().count() <= NOTES_FOLD);
        assert!(folded.ends_with('\n'));
        assert!(folded.lines().all(|l| l.starts_with("- change number")));
    }

    #[test]
    fn the_last_check_reads_plainly() {
        assert_eq!(checked_ago(Duration::from_secs(10)), "Checked just now");
        assert_eq!(checked_ago(Duration::from_secs(300)), "Checked 5 minutes ago");
        assert_eq!(checked_ago(Duration::from_secs(3 * 3600)), "Checked 3 hours ago");
    }
}
