//! The first start of 2.0 and the first start after an update: the safety backup's message, "What is new",
//! the cards about files that could not be read, and the offer to bring a source folder's setup over (Python's
//! `_whats_new` and `_first_frozen_run`).

use std::path::PathBuf;

use lum_core::migrate::{self, FirstRun};
use lum_core::module::Notifier;
use lum_core::{APP_NAME, VERSION};
use lum_ui::dialog::{AskDialog, DialogWindow, Icon, Outcome};
use serde_json::Value;

use super::{App, AppMsg};

/// What waits for the first frame with windows, and the question on screen.
#[derive(Debug, Default)]
pub struct Welcome {
    pub first_run: FirstRun,
    message: Option<(Kind, String, String)>,
    cards: Vec<(String, String)>,
    dialog: Option<(Kind, DialogWindow)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Message,
    /// The changelog since the last version, as Markdown.
    News,
    /// "Bring your setup over?" on a fresh data folder.
    Source,
}

impl Welcome {
    pub fn new(first_run: FirstRun) -> Welcome {
        Welcome { first_run, ..Welcome::default() }
    }

    /// The last run (often the whole computer) stopped inside these hardware readings.
    pub fn froze_in(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        let text = format!(
            "The last run ended while reading: {}. That is left out from now on. Performance → Options & HUD \
             can try it again.",
            names.join(", ")
        );
        self.cards.push(("A hardware reading was switched off".to_owned(), text));
    }
}

/// Set by hand long ago or by default: one card, once, about the key that also clears a line in a terminal.
fn quit_key_card(settings: &mut lum_core::settings::Settings, fresh: bool) -> Option<(String, String)> {
    let old = settings.get_str("general.force_quit_hotkey") == Some("ctrl+u");
    if fresh || !old || settings.get_bool("general.quit_key_told", false) {
        return None;
    }
    settings.set("general.quit_key_told", Value::Bool(true));
    let text = "Ctrl+U asks to quit Luminescent, in every app: in a terminal it clears the line as well. Another key, \
                or none, is in Settings → General → Quit everything hotkey.";
    Some(("Your quit key is Ctrl+U".to_owned(), text.to_owned()))
}

/// What the watchdog left when it had to end the last run.
fn hung_card(path: &std::path::Path) -> Option<(String, String)> {
    let left = lum_core::store::load_json(path)?;
    if let Err(e) = std::fs::remove_file(path) {
        tracing::warn!("could not remove {}: {e}", path.display());
    }
    let page = left.get("page").and_then(Value::as_str).unwrap_or_default();
    let page = lum_ui::overlay::pages::title(page).unwrap_or(page);
    let at = if page.is_empty() { String::new() } else { format!(" (page: {page})") };
    let text = "What it was doing is in crash.log (tray → Open log file shows the folder). If it happens again on the \
                same page, safe mode or Settings can switch that part off.";
    Some((format!("{APP_NAME} stopped answering and started again{at}"), text.to_owned()))
}

/// What the first-run checks found, for the log (before anything else is written there).
pub fn log_first_run(run: &FirstRun) {
    match &run.backup {
        Some(Ok((zip, count))) => tracing::info!(
            "first start of {VERSION} after {}: {count} files saved to {}",
            run.before.as_deref().filter(|v| !v.is_empty()).unwrap_or("an older version"),
            zip.display()
        ),
        Some(Err(e)) => tracing::error!("the safety backup before {VERSION} could not be made: {e}"),
        None if run.fresh => tracing::info!("a fresh data folder"),
        None => {}
    }
    for name in &run.unreadable {
        tracing::warn!("could not be read: {name}");
    }
}

/// The text after the first start of 2.0: where the safety backup is and how to go back.
pub fn first_2_0_text(run: &FirstRun) -> String {
    let mut text = String::from(
        "Luminescent is a native app now: it starts in a blink, needs a fraction of the memory and does nothing \
         while you are not using it. Your notes, themes, dashboards and settings are all still here.",
    );
    match &run.backup {
        Some(Ok((zip, _))) => text.push_str(&format!(
            "\n\nBefore changing anything, everything was saved to\n{}\n\nTo go back, download 1.9.21 from the \
             releases page and put it in place of this one; your notes and settings still work there (settings \
             that are new in 2.0 are ignored). Settings → General → Backup can also bring that zip back.",
            zip.display()
        )),
        Some(Err(e)) => text.push_str(&format!(
            "\n\nThe safety copy of your setup could not be made ({e}). Your files are untouched; Settings → \
             General → Backup can save a copy now."
        )),
        None => {}
    }
    if !run.unreadable.is_empty() {
        text.push_str(&format!("\n\n{}", unreadable_text(&run.unreadable)));
    }
    let changes = lum_update::changes_since(lum_update::CHANGELOG, "1.9.21");
    if !changes.is_empty() {
        text.push_str(&format!("\n\nWhat is new\n\n{changes}"));
    }
    text
}

fn unreadable_text(names: &[String]) -> String {
    format!(
        "{} could not be read, so Luminescent started with the defaults for {}. The files are kept as they were.",
        names.join(", "),
        if names.len() == 1 { "it" } else { "them" }
    )
}

impl App {
    /// Right after the start: remembers this version, and picks what to say once windows are up.
    pub(super) fn greet(&mut self, smoke: bool) {
        let seen = self.settings.get_str("general.seen_version").unwrap_or_default().to_owned();
        if seen != VERSION {
            self.settings.set("general.seen_version", Value::from(VERSION));
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not store the version: {e}");
            }
        }
        let run = self.welcome.first_run.clone();
        if !smoke {
            if run.fresh {
                self.settings.set("general.welcome_tour", Value::Bool(true));
                if let Err(e) = self.settings.save_quiet() {
                    tracing::warn!("could not ask for the welcome tour: {e}");
                }
            }
            self.welcome.cards.extend(hung_card(&self.paths.data_file("hung.json")));
            self.welcome.cards.extend(quit_key_card(&mut self.settings, run.fresh));
        }
        let message = if run.from_older() {
            Some((Kind::Message, format!("Welcome to {APP_NAME} 2.0"), first_2_0_text(&run)))
        } else if !seen.is_empty() && seen != VERSION && self.settings.get_bool("general.whats_new", true) {
            let changes = lum_update::changes_markdown(lum_update::CHANGELOG, &seen);
            (!changes.is_empty())
                .then(|| (Kind::News, format!("What is new in {APP_NAME} {VERSION}"), changes))
        } else if run.fresh && !smoke {
            Some((
                Kind::Source,
                "Bring your setup over?".to_owned(),
                "If you ran Luminescent from its source folder before, pick that folder (the one with \
                 settings.json in it) to copy your settings, notes and themes over. Luminescent restarts with them."
                    .to_owned(),
            ))
        } else {
            None
        };
        if !run.from_older() && !run.unreadable.is_empty() {
            self.welcome
                .cards
                .push(("Some things could not be read".to_owned(), unreadable_text(&run.unreadable)));
        }
        self.welcome.message = message;
    }

    /// The cards on the overlay that say how it works. They come by themselves only once.
    pub(super) fn start_tour(&mut self) {
        self.overlay.tour = Some(lum_ui::overlay::Tour::from_settings(&self.settings));
        if self.settings.get_bool("general.welcome_tour", false) {
            self.settings.set("general.welcome_tour", Value::Bool(false));
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not note that the tour was shown: {e}");
            }
        }
    }

    /// Draws what [`App::greet`] picked, on the first frame with windows.
    pub(super) fn show_welcome(&mut self, ctx: &egui::Context) {
        for (title, text) in std::mem::take(&mut self.welcome.cards) {
            self.notifier.notify(&title, &text, 12_000);
        }
        if let Some((kind, title, text)) = self.welcome.message.take() {
            let id = egui::Id::unique("lum-welcome");
            let dialog = match kind {
                Kind::Message => AskDialog::message(id, &title, &text, Icon::Information),
                Kind::News => AskDialog::message(id, &title, &text, Icon::None).markdown(),
                Kind::Source => {
                    AskDialog::confirm(id, &title, &text, "Pick the folder…", "Start fresh", false)
                }
            };
            let screens = lum_ui::window::screens();
            let screen = lum_ui::window::cursor_screen(&screens)
                .or((!screens.is_empty()).then_some(0))
                .map(|i| screens[i].clone());
            self.welcome.dialog = Some((kind, DialogWindow::new(dialog, screen)));
        }
        let Some((kind, dialog)) = &mut self.welcome.dialog else { return };
        match (dialog.show(ctx), *kind) {
            (Outcome::Open, _) => {}
            (Outcome::Accepted(_), Kind::Source) => {
                self.welcome.dialog = None;
                let mailbox = self.mailbox.clone();
                let request = lum_platform::dialogs::Request::new("The folder Luminescent ran from");
                lum_platform::dialogs::pick_folder(request, move |path| {
                    mailbox.send(AppMsg::SourceFolder(path))
                });
            }
            _ => self.welcome.dialog = None,
        }
    }

    /// A source folder was picked: its setup is copied in off the UI thread, then the app restarts with it.
    pub(super) fn source_folder(&mut self, picked: Option<PathBuf>) {
        let Some(picked) = picked else { return };
        if migrate::source_home(&picked).is_none() {
            self.notifier.notify(
                APP_NAME,
                &format!("There is no settings.json in {}, so nothing was copied.", picked.display()),
                6000,
            );
            return;
        }
        // what is waiting to be saved goes first, so it can not land on top of the copied files
        self.flush_stores();
        let paths = self.paths.clone();
        let now = self.clock.now();
        let mailbox = self.mailbox.clone();
        let job = move || {
            let result = migrate::copy_from_source(&picked, &paths, now).map_err(|e| e.to_string());
            mailbox.send(AppMsg::SourceCopied(result));
        };
        match &self.runtime {
            Some(runtime) => drop(runtime.spawn_blocking(job)),
            None => job(),
        }
    }

    pub(super) fn source_copied(&mut self, result: Result<usize, String>) {
        match result {
            Ok(count) => {
                tracing::info!("{count} files copied from the source folder, restarting");
                self.restart_app(false);
            }
            Err(e) => {
                tracing::warn!("could not copy the source folder: {e}");
                self.notifier.notify(APP_NAME, &format!("Could not copy your setup: {e}"), 8000);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hang_is_told_once() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("hung.json");
        assert_eq!(hung_card(&path), None);
        std::fs::write(&path, r#"{"page": "performance", "safe": false}"#).expect("written");
        let (title, _) = hung_card(&path).expect("a card");
        assert_eq!(title, "Luminescent stopped answering and started again (page: Performance)");
        assert_eq!(hung_card(&path), None, "only once");
    }
}
