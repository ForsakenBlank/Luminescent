//! Looks: how everything looks now is read and kept, and another look is put on. Hyprland and Caelestia's file are read and
//! changed on a thread; the theme and the settings follow once that is done, since a theme changes the same file.

use lum_core::looks::{HYPRLAND, Look, Part, of_shell, shell_changes};
use lum_core::module::Notifier;
use lum_perf::settings::{self as sys, Desk};
use lum_perf::tweaks::Val;
use lum_theme::Theme;
use lum_ui::themes::looks::LookAsk;
use serde_json::{Map, Value};

use super::{App, AppMsg};

const TITLE: &str = "Looks";

/// What the thread found on the desktop before it changed anything, and what did not work.
#[derive(Debug, Default)]
pub struct Found {
    hyprland: Map<String, Value>,
    caelestia: Option<Map<String, Value>>,
    errors: Vec<String>,
}

fn read_hyprland(desk: &Desk) -> Map<String, Value> {
    let read = |(path, _): &(&str, f64)| {
        Some(((*path).to_owned(), sys::read(desk, &format!("hypr:{path}"))?.to_json()))
    };
    HYPRLAND.iter().filter_map(read).collect()
}

/// Whether these are the same number, or the same switch written another way (1 and true).
fn same(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| v.as_f64().or(v.as_bool().map(f64::from));
    match (number(a), number(b)) {
        (Some(a), Some(b)) => (a - b).abs() < 1e-4,
        _ => a == b,
    }
}

#[cfg(unix)]
fn shell(places: &lum_desktop::Places) -> Option<lum_desktop::caelestia::look::Look> {
    let tools = lum_desktop::Tools::system();
    // without Caelestia there is nothing to read, and no file is to be made for it
    tools.which("caelestia")?;
    Some(lum_desktop::caelestia::look::Look::new(places.clone(), tools))
}

/// Reads the desktop, and gives it `look`'s parts when there is one.
fn on_the_desktop(desk: &Desk, places: &lum_desktop::Places, look: Option<(&Look, &[Part])>) -> Found {
    let mut found = Found { hyprland: read_hyprland(desk), ..Found::default() };
    if let Some((look, _)) = look.filter(|(_, parts)| parts.contains(&Part::Hyprland)) {
        for (path, value) in &look.hyprland {
            let is = found.hyprland.get(path);
            if let (Some(is), Some(v)) = (is, Val::from_json(value))
                && !same(is, value)
                && let Err(e) = sys::set(desk, &format!("hypr:{path}"), &v)
            {
                found.errors.push(format!("Hyprland: {e}"));
            }
        }
    }
    #[cfg(unix)]
    if let Some(shell) = shell(places) {
        let now = shell.read_shell();
        found.caelestia = Some(of_shell(&now));
        let want = look.filter(|(_, parts)| parts.contains(&Part::Caelestia));
        if let Some(want) = want.and_then(|(look, _)| look.caelestia.as_ref()) {
            let changes = shell_changes(&now, want);
            if !changes.is_empty()
                && let Err(e) = shell.change_shell(&changes, true)
            {
                found.errors.push(format!("Caelestia: {e}"));
            }
        }
    }
    #[cfg(not(unix))]
    let _ = (places, of_shell, shell_changes);
    found
}

impl App {
    pub(super) fn look_asked(&mut self, ask: LookAsk) {
        let (mailbox, data) = (self.mailbox.clone(), self.paths.data.clone());
        // a test copy and --smoke leave the desktop alone
        let real = self.notifier.running && self.theme_desktop.is_some();
        let work = move || {
            let found = if real {
                let places = lum_desktop::Places::from_env(data);
                let look = match &ask {
                    LookAsk::Apply(look, parts) => Some((&**look, parts.as_slice())),
                    LookAsk::Save { .. } => None,
                };
                on_the_desktop(&Desk::detect(), &places, look)
            } else {
                Found::default()
            };
            mailbox.send(AppMsg::Look(ask, found));
        };
        if let Err(e) = std::thread::Builder::new().name("looks".into()).spawn(work) {
            tracing::warn!("could not read how the desktop looks: {e}");
        }
    }

    /// The desktop was read (and changed): the rest of a look.
    pub(crate) fn look_found(&mut self, ask: LookAsk, found: Found) {
        let mut now = Look { hyprland: found.hyprland, caelestia: found.caelestia, ..Look::default() };
        now.take_settings(&self.settings);
        now.theme = self.themes.active().0.clone();
        match ask {
            LookAsk::Save { name, id } => {
                let new = id.is_empty();
                now.id = if new { lum_core::dashboard::new_id() } else { id };
                now.name.clone_from(&name);
                self.themes_ui.strip().looks().put(now);
                let what = if new { "is on the Themes page" } else { "is how it looks now" };
                self.notifier.notify(TITLE, &format!("\u{201c}{name}\u{201d} {what}."), 3000);
            }
            LookAsk::Apply(look, parts) => {
                now.name = "Before".to_owned();
                self.themes_ui.strip().looks().set_before(now);
                self.put_on(&look, &parts);
                for text in &found.errors {
                    self.notifier.notify(TITLE, text, 6000);
                }
            }
        }
        self.waker.wake();
    }

    fn put_on(&mut self, look: &Look, parts: &[Part]) {
        // first: a theme can switch the settings profile, and the settings below go into that one
        if parts.contains(&Part::Theme) && !look.theme.is_empty() {
            let id = self.theme_of(look);
            self.apply_theme(&id);
        }
        let settings = look.settings_of(parts);
        let mut sections: Vec<String> = Vec::new();
        for (key, value) in settings {
            if self.settings.get(&key) != Some(&value) {
                let section = key.split('.').next().unwrap_or_default().to_owned();
                if !sections.contains(&section) {
                    sections.push(section);
                }
                self.settings.set(&key, value);
            }
        }
        if !sections.is_empty() {
            if let Err(e) = self.settings.save_quiet() {
                tracing::warn!("could not save the settings of a look: {e}");
            }
            self.settings_saved(&sections);
        }
        if parts.contains(&Part::Hyprland) {
            // Hyprland forgets them with its next reload
            for (path, value) in &look.hyprland {
                let key = format!("hypr:{path}");
                self.host.each_running("keeping an option", |m| m.keep_option(&key, value));
            }
        }
    }

    /// The theme of a look: the one it was made with when that is still the same, else its own copy.
    fn theme_of(&mut self, look: &Look) -> String {
        let mut theme = Theme(look.theme.clone());
        if self.themes.get(theme.id()).is_some_and(|t| t.0 == theme.0) {
            return theme.id().to_owned();
        }
        let ours = |t: &&Theme| !look.id.is_empty() && t.str("from_look") == look.id;
        if let Some(old) = self.themes.themes().iter().find(ours) {
            for key in ["id", "folder", "hotkey", "profile", "builtin", "from_look"] {
                match old.get(key) {
                    Some(value) => theme.set(key, value.clone()),
                    None => {
                        theme.0.shift_remove(key);
                    }
                }
            }
            let id = theme.id().to_owned();
            self.themes.update_theme(theme);
            return id;
        }
        let taken = self.themes.themes().iter().any(|t| t.name() == theme.name());
        let name = if taken && !look.name.is_empty() { look.name.clone() } else { theme.name().to_owned() };
        let mut new = self.themes.new_theme(&name, Some(&theme), "");
        new.set("from_look", serde_json::json!(look.id));
        let id = new.id().to_owned();
        self.themes.update_theme(new);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn switches_are_the_same_as_numbers_or_words() {
        assert!(same(&json!(1), &json!(true)));
        assert!(same(&json!(0.9), &json!(0.900_000_01)));
        assert!(!same(&json!(4), &json!(5)));
        assert!(same(&json!("a"), &json!("a")));
    }
}
