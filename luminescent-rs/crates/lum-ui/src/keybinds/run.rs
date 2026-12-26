//! What one of your own keybinds does when it is pressed (Python's `run_custom` and `run_shortcut`). It runs on
//! a short thread of its own: starting a program or asking the sound server must not hold up the UI.

use std::path::Path;

use lum_platform::runner;
use serde_json::{Map, Value};

use super::{OLD_VOLUME, TITLE};
use crate::module::{Request, Services};

/// One of your keybinds was pressed: `entry` as `keybinds.custom` keeps it.
pub fn run_custom(entry: &Map<String, Value>, services: &Services, command_log: &Path) {
    let text = |k: &str| match entry.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };
    let (does, value, name, keys) = (text("does"), text("value"), text("name"), text("keys"));
    let tell = |message: String| {
        services.send(Request::Notify { title: TITLE.into(), text: message, ms: 4000 });
    };
    match does.as_str() {
        // the app runs actions on the UI thread, so these need no thread of their own
        "tool" => services.send(Request::RunAction(value)),
        "keys" => services.send(Request::SendKeys { combo: value, release_modifiers: false }),
        "shortcut" | "volume" => {
            let what = if does == "volume" {
                OLD_VOLUME.iter().find(|(old, _)| *old == value).map_or(value.as_str(), |(_, new)| new)
            } else {
                value.as_str()
            };
            if let Some(combo) = shortcut_keys(what) {
                services.send(Request::SendKeys { combo: combo.into(), release_modifiers: false });
                return;
            }
            let what = what.to_owned();
            let services = services.clone();
            spawn(move || {
                if let Err(e) = run_shortcut(&what) {
                    services.send(Request::Notify { title: TITLE.into(), text: e, ms: 4000 });
                }
            });
        }
        "app" | "command" => {
            let log = command_log.to_path_buf();
            let services = services.clone();
            spawn(move || {
                let started = if does == "app" { open_app(&value, &log) } else { runner::run_shell(&value) };
                if let Err(e) = started {
                    tracing::warn!("keybind {keys} failed: {e}");
                    let text = if does == "app" { e } else { format!("{name}: {e}") };
                    services.send(Request::Notify { title: TITLE.into(), text, ms: 4000 });
                }
            });
        }
        _ => tell(format!("{name}: nothing to do")),
    }
}

/// The keybind for the app in front out of `all` that have the same keys, else the one for no app in particular.
fn for_app<'a>(all: &'a [Map<String, Value>], app: &str) -> Option<&'a Map<String, Value>> {
    let app = app.to_lowercase();
    let only = |e: &Map<String, Value>| {
        e.get("only").and_then(Value::as_str).unwrap_or_default().trim().to_lowercase()
    };
    // by the start or the end of its name as well: "firefox" is meant for "org.mozilla.firefox"
    let fits = |want: &str| !want.is_empty() && (app == want || app.split('.').next_back() == Some(want));
    all.iter().find(|e| fits(&only(e))).or_else(|| all.iter().find(|e| only(e).is_empty()))
}

/// The keys of `all` were pressed. Which app is in front is a question to the desktop, asked only when it matters.
pub fn run_for_app(all: Vec<Map<String, Value>>, services: &Services, command_log: &Path) {
    let general =
        |e: &Map<String, Value>| e.get("only").and_then(Value::as_str).unwrap_or_default().trim().is_empty();
    if all.iter().all(general) {
        if let Some(entry) = all.first() {
            run_custom(entry, services, command_log);
        }
        return;
    }
    let (services, log) = (services.clone(), command_log.to_path_buf());
    spawn(move || {
        let (app, _) = lum_platform::control::focused_window();
        if let Some(entry) = for_app(&all, &app) {
            run_custom(entry, &services, &log);
        }
    });
}

fn spawn(work: impl FnOnce() + Send + 'static) {
    if let Err(e) = std::thread::Builder::new().name("keybind".into()).spawn(work) {
        tracing::warn!("could not run a keybind: {e}");
    }
}

fn open_app(target: &str, log: &Path) -> Result<(), String> {
    let child = runner::launch(target, "", "", &runner::Options::default(), log)?;
    if let Some(child) = child {
        runner::reap(child);
    }
    Ok(())
}

/// The video shortcuts are the keys the sites listen to (↓ / ↑ for the next / previous Short). On Windows the
/// player's own shortcuts are its media keys, and skipping is the arrow keys most players use for it.
fn shortcut_keys(what: &str) -> Option<&'static str> {
    let key = match what {
        "short_next" => "down",
        "short_prev" => "up",
        "fullscreen" => "f",
        _ if !cfg!(windows) => return None,
        "play_pause" => "xf86audioplay",
        "next" => "xf86audionext",
        "previous" => "xf86audioprev",
        "stop" => "xf86audiostop",
        "vol_up" => "xf86audioraisevolume",
        "vol_down" => "xf86audiolowervolume",
        "mute" => "xf86audiomute",
        "forward" => "right",
        "back" => "left",
        _ => return None,
    };
    Some(key)
}

/// The player through playerctl, the volume through the sound server, the microphone through wpctl.
fn run_shortcut(what: &str) -> Result<(), String> {
    let player: &[&str] = match what {
        "play_pause" => &["play-pause"],
        "next" => &["next"],
        "previous" => &["previous"],
        "stop" => &["stop"],
        "forward" => &["position", "10+"],
        "back" => &["position", "10-"],
        _ => &[],
    };
    if !player.is_empty() {
        if lum_platform::terminal::which("playerctl").is_none() {
            return Err("Media shortcuts need playerctl: sudo pacman -S playerctl".into());
        }
        let cmd: Vec<String> =
            std::iter::once("playerctl").chain(player.iter().copied()).map(str::to_owned).collect();
        return runner::start_detached(&cmd);
    }
    use lum_platform::control::set_volume;
    match what {
        "vol_up" => set_volume("up", 5.0),
        "vol_down" => set_volume("down", 5.0),
        "mute" => set_volume("toggle_mute", 0.0),
        "mic" => {
            let cmd = ["wpctl", "set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"];
            runner::start_detached(&cmd.map(str::to_owned))
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn video_shortcuts_are_keys() {
        assert_eq!(shortcut_keys("short_next"), Some("down"));
        assert_eq!(shortcut_keys("short_prev"), Some("up"));
        assert_eq!(shortcut_keys("fullscreen"), Some("f"));
        let windows = cfg!(windows).then_some("xf86audioplay");
        assert_eq!(shortcut_keys("play_pause"), windows);
    }

    #[test]
    fn the_keybind_for_the_app_in_front_goes_first() {
        let entry = |name: &str, only: &str| {
            serde_json::json!({"name": name, "only": only}).as_object().expect("an entry").clone()
        };
        let all = [entry("play", ""), entry("slot 1", "steam_app_730"), entry("tab", "Firefox")];
        let name = |app: &str| for_app(&all, app).map(|e| e["name"].clone());
        assert_eq!(name("steam_app_730"), Some("slot 1".into()));
        assert_eq!(name("org.mozilla.firefox"), Some("tab".into()));
        assert_eq!(name("kitty"), Some("play".into()));
        assert_eq!(for_app(&all[1..], "kitty"), None, "nothing for every other app");
    }
}
