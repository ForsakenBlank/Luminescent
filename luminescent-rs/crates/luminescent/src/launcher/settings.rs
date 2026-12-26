//! The Settings page's side of the app: what happens after Save & Apply, the module buttons, backups and the
//! notification test (`SettingsPage` and `Launcher.apply_settings` in the Python app).

use std::path::PathBuf;

use lum_core::module::Notifier;
use lum_core::{APP_NAME, backup};
use lum_ui::overlay::nav::NavAct;
use lum_ui::settings::{FileAsk, FileJob, Out};
use serde_json::Value;

use super::{App, AppMsg};

/// How a backup job ended, back on the main thread.
#[derive(Debug)]
pub enum BackupDone {
    Written(Result<usize, String>, PathBuf),
    Checked(Result<usize, String>, PathBuf),
    Restored(Result<(), String>),
}

impl App {
    /// Opens the overlay on Settings, on a section when one is named (a section's key, or its title).
    pub fn open_settings(&mut self, section: &str) {
        let section = self.settings.schema().sections.iter().find(|s| s.key == section || s.title == section);
        if let Some(section) = section {
            let key = section.key.clone();
            self.settings_ui.open_section(&key);
        }
        self.open_overlay("settings");
    }

    /// What was done with the navigation bar itself: its menu, a page dragged along it, the bar dragged to
    /// another edge.
    pub(crate) fn bar_asked(&mut self, act: NavAct) {
        match act {
            NavAct::Order(pages) => self.settings.set("ui.nav_order", serde_json::json!(pages)),
            NavAct::PageSize(page, size) => {
                let mut sizes = self
                    .settings
                    .get("ui.page_sizes")
                    .and_then(|v| v.as_object())
                    .cloned()
                    .unwrap_or_default();
                match size {
                    Some(size) => sizes.insert(page, serde_json::json!(size)),
                    None => sizes.remove(&page),
                };
                self.settings.set("ui.page_sizes", serde_json::Value::Object(sizes));
            }
            NavAct::StartOn(page) => self.settings.set("ui.start_page", serde_json::json!(page)),
            NavAct::Style(options) => {
                for (key, value) in options {
                    self.settings.set(&format!("nav.{key}"), value);
                }
                if self.settings.get_bool("nav.themes", true) && self.themes_own_bar().is_some() {
                    self.settings.set("nav.themes", serde_json::json!(false));
                    let text = "This theme brings its own bar. Yours is shown instead now: Settings → Navigation bar → Themes can bring their own bar.";
                    self.notifier.notify("Navigation bar", text, 6000);
                }
            }
            NavAct::Settings => {
                self.open_settings("nav");
                return;
            }
            NavAct::Panel(page) => {
                let module = lum_ui::overlay::pages::page_module(&page).to_owned();
                if self.host.keys().contains(&module.as_str()) {
                    let action = if module == "snippets" { "open" } else { "toggle" };
                    let answer = self.run_action(&format!("{module}:{action}"));
                    if let Some(problem) = answer.strip_prefix("error: ") {
                        self.notifier.notify("Navigation bar", problem, 4000);
                    }
                }
                return;
            }
            // these are the overlay's own
            NavAct::Go(_) | NavAct::Edit | NavAct::Close | NavAct::Search => return,
        }
        if let Err(e) = self.settings.save_quiet() {
            tracing::warn!("could not save the navigation bar: {e}");
        }
        self.settings_changed();
    }

    /// What the page decided on the last frame.
    pub(crate) fn settings_out(&mut self, out: Out) {
        for ask in out.files {
            self.settings_file_dialog(ask);
        }
        for (title, text) in out.notify {
            self.notifier.notify(&title, &text, 4000);
        }
        if let Some(suspended) = out.suspend_keys {
            self.hotkeys.set_suspended(suspended);
        }
        if let Some(saved) = out.saved {
            self.settings_saved(&saved.changed);
        }
        for id in out.run {
            let answer = self.run_action(&id);
            if let Some(error) = answer.strip_prefix("error: ") {
                self.notifier.notify(APP_NAME, error, 4000);
            }
        }
        for key in out.turn_on {
            self.turn_module_on(&key);
        }
        if let Some(rem) = out.preview_reminder {
            self.host.each_running("testing a reminder", |m| {
                m.preview_reminder(&rem);
            });
        }
        if let Some((title, text, values)) = out.toast_test {
            self.try_notification(&title, &text, &values);
        }
        if let Some(path) = out.export_to {
            self.backup_job(move |paths, _| BackupDone::Written(export(paths, &path), path));
        }
        if let Some(path) = out.check_import {
            self.backup_job(move |_, _| BackupDone::Checked(check(&path), path));
        }
        if let Some(path) = out.restore {
            self.backup_job(move |paths, now| {
                BackupDone::Restored(
                    backup::restore(paths, &path, now).map(|_| ()).map_err(|e| e.to_string()),
                )
            });
        }
        if out.check_setup {
            self.check_setup();
        }
        if out.restyle {
            self.overlay_config = super::OverlayConfig::from_settings(&self.settings, self.safe_mode);
            self.restyle();
        }
        if out.check_releases {
            self.list_releases();
        }
        if let Some(ask) = out.install {
            self.install_release(ask.release);
        }
        if let Some(tag) = out.skip_version {
            self.settings.set("general.skip_version", Value::from(tag));
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not store the skipped version: {e}");
            }
        }
        if out.quit {
            self.confirm_quit();
        }
        if out.restart {
            self.restart_app(false);
        }
    }

    fn settings_file_dialog(&mut self, ask: FileAsk) {
        let mailbox = self.mailbox.clone();
        let job = ask.job;
        let done = move |path| mailbox.send(AppMsg::SettingsFile(job, path));
        if ask.folder {
            lum_platform::dialogs::pick_folder(ask.request, done);
        } else if ask.save {
            lum_platform::dialogs::save_file(ask.request, done);
        } else {
            lum_platform::dialogs::open_file(ask.request, done);
        }
    }

    pub(super) fn settings_file_chosen(&mut self, job: &FileJob, path: Option<PathBuf>) {
        let out = self.settings_ui.file_chosen(job, path);
        self.settings_out(out);
        self.waker.wake();
    }

    /// Settings were saved from the page (or a profile was switched): what is made from them is made again,
    /// and only the modules whose section changed restart.
    pub(crate) fn settings_saved(&mut self, changed: &[String]) {
        self.settings_changed();
        // every hotkey is registered again below; what is still refused is noted again
        self.refused_keys.borrow_mut().clear();
        let had_reminders = self.host.is_running("reminders");
        self.with_modules(|host, cx, actions| host.apply_changed(cx, actions, changed));
        self.remind_of_due_todos(had_reminders);
        self.register_all_hotkeys();
        self.automation_settings();
        self.refresh_tray();
        self.sync_autostart();
        if changed.iter().any(|c| c == "general") {
            self.sync_launcher_entry();
        }
        if changed.iter().any(|c| c == "metadata") {
            self.sync_shell_menu();
        }
        self.desktop_settings_applied();
        self.restyle();
        tracing::info!(
            "settings applied ({})",
            if changed.is_empty() { "nothing changed".to_owned() } else { changed.join(", ") }
        );
        self.waker.wake();
    }

    /// What Luminescent puts on the desktop follows its settings at start, as Python's `_sync_desktop_entry`:
    /// the launcher entry and icons, Run at login and the file manager's menu, so all of them point at the
    /// program that runs now, after an update too. Up to 2.0 only a change in Settings wrote them, while the
    /// Python app was still the one in use (D30). A test copy never touches the real entries.
    pub(super) fn sync_desktop_entries(&self) {
        self.sync_launcher_entry();
        self.sync_autostart();
        self.sync_shell_menu();
    }

    /// The launcher entry is written on a service thread: the icons are scaled from the mark the first time,
    /// and the launcher and icon caches are refreshed by their own programs.
    fn sync_launcher_entry(&self) {
        if self.paths.custom_home {
            return;
        }
        let Some(entry) = lum_platform::launcher_entry::Entry::for_user(&self.paths.data) else {
            return;
        };
        let want = self.settings.get_bool("general.desktop_entry", true);
        let job = move || {
            if !want {
                entry.remove();
            } else if let Err(e) = entry.install() {
                tracing::warn!("could not install the launcher entry: {e}");
            }
        };
        match &self.runtime {
            Some(runtime) => drop(runtime.spawn_blocking(job)),
            None => job(),
        }
    }

    /// Run at login follows the setting. A test copy with its own data folder never touches the real entry.
    fn sync_autostart(&self) {
        if self.paths.custom_home {
            return;
        }
        let want = self.settings.get_bool("general.run_at_startup", false);
        if let Err(e) = lum_platform::autostart::sync(want) {
            tracing::warn!("could not update the startup entry: {e}");
        }
    }

    /// The file manager's "Strip metadata" follows its setting, at start and when the Metadata Stripper's
    /// settings are saved.
    fn sync_shell_menu(&self) {
        if self.paths.custom_home {
            return;
        }
        let want = self.settings.get_bool("metadata.dolphin_menu", false)
            && self.settings.get_bool("metadata.enabled", true);
        if !want {
            lum_platform::shell_menu::remove();
        } else if let Err(e) = lum_platform::shell_menu::install() {
            let what = if cfg!(windows) { "Explorer" } else { "Dolphin" };
            tracing::warn!("could not add the {what} menu: {e}");
            self.notifier.notify(APP_NAME, &format!("Could not add the {what} menu: {e}"), 4000);
        }
    }

    /// "Turn it on" on a module's page: it starts now and stays on.
    fn turn_module_on(&mut self, key: &str) {
        self.set_module_on(key, true);
    }

    /// A module switched on or off (its page, or Tray → Modules → Enabled), for good.
    pub(super) fn set_module_on(&mut self, key: &str, on: bool) {
        self.settings.set(&format!("{key}.enabled"), Value::Bool(on));
        if let Err(e) = self.settings.save_quiet() {
            tracing::warn!("could not store that {key} is {}: {e}", if on { "on" } else { "off" });
        }
        let had_reminders = self.host.is_running("reminders");
        self.with_modules(|host, cx, actions| host.apply_changed(cx, actions, &[]));
        self.remind_of_due_todos(had_reminders);
        self.register_module_hotkeys();
        self.refresh_tray();
        self.waker.wake();
    }

    /// Reminders was off when these due dates were set, so nobody took them.
    fn remind_of_due_todos(&mut self, had_reminders: bool) {
        if had_reminders || !self.host.is_running("reminders") {
            return;
        }
        let due: Vec<_> = self.host.running_refs().flat_map(|m| m.due_todos()).collect();
        for sync in due {
            self.todo_reminder(&sync);
        }
    }

    /// Shows a card with the values on the page, saved or not. The look goes back to the saved one once the
    /// card has gone.
    fn try_notification(&mut self, title: &str, text: &str, values: &serde_json::Map<String, Value>) {
        self.toast_look = lum_ui::toast::Look::from_values(values);
        self.toast_preview = true;
        self.toasts.push(title, text, 6000, &self.toast_look);
        self.waker.wake();
    }

    pub(super) fn restore_toast_look(&mut self) {
        if self.toast_preview && self.toasts.is_empty() {
            self.toast_preview = false;
            self.toast_look = self.toast_style();
        }
    }

    /// Zips and unzips take a while, so they run off the UI thread and report back through the mailbox.
    fn backup_job(
        &mut self,
        job: impl FnOnce(&lum_core::Paths, jiff::civil::DateTime) -> BackupDone + Send + 'static,
    ) {
        // what was changed a moment ago is in it
        self.flush_stores();
        let paths = self.paths.clone();
        let now = self.clock.now();
        let mailbox = self.mailbox.clone();
        let run = move || mailbox.send(AppMsg::Backup(job(&paths, now)));
        match &self.runtime {
            Some(runtime) => {
                runtime.spawn_blocking(run);
            }
            None => run(),
        }
    }

    pub(super) fn backup_done(&mut self, done: BackupDone) {
        match done {
            BackupDone::Written(result, path) => self.settings_ui.backup_written(result, &path),
            BackupDone::Checked(result, path) => self.settings_ui.backup_checked(result, path),
            BackupDone::Restored(Ok(())) => {
                tracing::info!("backup imported");
                self.restart_app(false);
            }
            BackupDone::Restored(Err(e)) => self.settings_ui.backup_failed(&e),
        }
        self.waker.wake();
    }
}

fn export(paths: &lum_core::Paths, path: &std::path::Path) -> Result<usize, String> {
    backup::export(paths, path).map_err(|e| e.to_string())
}

fn check(path: &std::path::Path) -> Result<usize, String> {
    backup::check(path).map(|names| names.len()).map_err(|e| e.to_string())
}
