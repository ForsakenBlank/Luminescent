//! What Game mode changes and how it puts it back. What it changed is kept in `performance.json`'s
//! `game_saved` (Python's shape: `{"power", "hypr", "win", "dnd"}`), so a Luminescent that stopped while Game mode
//! was on can put everything back when it starts again. Every call here is slow: use a worker thread.

use serde_json::{Map, Value, json};

use crate::tweaks::{self, HYPR_EFFECTS, Val};

/// The "What it does" switches and the list of apps to close.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Choices {
    pub power: bool,
    pub effects: bool,
    pub dnd: bool,
    pub free_memory: bool,
    pub close: Vec<String>,
}

impl Choices {
    /// From `performance.json`'s `game`.
    pub fn from_json(game: &Value) -> Choices {
        let on = |k: &str| game[k].as_bool().unwrap_or(false);
        Choices {
            power: on("power"),
            effects: on("effects"),
            dnd: on("dnd"),
            free_memory: on("free_memory"),
            close: crate::watch::names(&game["close"]),
        }
    }
}

/// Switches to the fastest settings. Gives back what it changed (for `game_saved`): keep that before going on with
/// [`finish`], which can wait for a password.
pub fn start(c: &Choices) -> Value {
    let mut power = Value::Null;
    let mut hypr = Map::new();
    let mut win = Map::new();
    let mut dnd = false;
    if c.power
        && let Some(best) = crate::power::best()
    {
        let now = crate::power::active();
        if now.as_deref() != Some(best.as_str()) {
            power = now.map_or(Value::Null, Value::String);
            if let Err(e) = crate::power::set_active(&best) {
                tracing::info!("game mode: power mode: {e}");
            }
        }
    }
    if c.effects {
        if cfg!(windows) {
            for key in ["win:transparency", "win:animations"] {
                if tweaks::read(key).is_some_and(|v| v.as_bool()) {
                    win.insert(key.to_owned(), json!(true));
                    let _ = tweaks::set(key, &Val::Bool(false));
                }
            }
            if tweaks::read("win:game_mode").is_some_and(|v| !v.as_bool()) {
                win.insert("win:game_mode".to_owned(), json!(false));
                let _ = tweaks::set("win:game_mode", &Val::Bool(true));
            }
        } else {
            for (path, _) in HYPR_EFFECTS {
                if let Some(v) = tweaks::hypr_read(path).filter(Val::as_bool) {
                    hypr.insert((*path).to_owned(), v.to_json());
                    let _ = tweaks::hypr_set(path, &Val::Bool(false));
                }
            }
        }
    }
    if c.dnd && cfg!(not(windows)) {
        dnd = set_dnd(true).is_ok();
    }
    json!({"power": power, "hypr": hypr, "win": win, "dnd": dnd})
}

/// The part that needs nothing put back: closes the apps on the list (their names come back) and frees memory.
pub fn finish(c: &Choices) -> Vec<String> {
    let closed = if c.close.is_empty() { Vec::new() } else { close(&c.close) };
    if c.free_memory
        && cfg!(not(windows))
        && let Err(e) = crate::clean::drop_caches()
    {
        tracing::info!("game mode: free memory: {e}");
    }
    closed
}

/// Asks the apps on the close list to quit, like clicking ✕. Their names, for the notification.
fn close(names: &[String]) -> Vec<String> {
    let me = std::process::id();
    let sample = crate::Sampler::new().sample(true, false);
    let mut closed = Vec::new();
    for p in sample.procs.unwrap_or_default() {
        if p.pid != me
            && crate::names::matches(&p.meta, names)
            && crate::actions::end_process(p.pid, false).is_ok()
        {
            closed.push(p.meta.proc.clone());
        }
    }
    closed.sort();
    closed.dedup();
    closed
}

/// Puts back what [`start`] changed (from `game_saved`).
pub fn restore(saved: &Value) {
    if let Some(power) = saved["power"].as_str()
        && let Err(e) = crate::power::set_active(power)
    {
        tracing::warn!("could not put the power mode back: {e}");
    }
    for (path, v) in saved["hypr"].as_object().into_iter().flatten() {
        if let Some(v) = Val::from_json(v) {
            let _ = tweaks::hypr_set(path, &v);
        }
    }
    for (key, v) in saved["win"].as_object().into_iter().flatten() {
        if let Some(v) = Val::from_json(v) {
            let _ = tweaks::set(key, &v);
        }
    }
    if saved["dnd"].as_bool() == Some(true) {
        let _ = set_dnd(false);
    }
}

/// Do not disturb in the notification daemon that is running (Linux): Caelestia, swaync, dunst or mako.
pub fn set_dnd(on: bool) -> Result<(), String> {
    if cfg!(windows) {
        return Err("not on Windows".into());
    }
    let tries: [&[&str]; 4] = [
        &["caelestia", "shell", "notifs", if on { "enableDnd" } else { "disableDnd" }],
        &["swaync-client", if on { "-dn" } else { "-df" }],
        &["dunstctl", "set-paused", if on { "true" } else { "false" }],
        &["makoctl", "mode", if on { "-a" } else { "-r" }, "do-not-disturb"],
    ];
    let mut err = "no notification daemon with do not disturb was found".to_owned();
    for cmd in tries {
        let Some(program) = crate::nvidia::find_program(cmd[0]) else { continue };
        match crate::nvidia::run(&program, &cmd[1..], std::time::Duration::from_secs(10)) {
            Some(_) => return Ok(()),
            None => err = format!("{} failed", cmd[0]),
        }
    }
    Err(err)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_choices_and_puts_nothing_back_from_nothing() {
        let game = json!({"power": true, "effects": false, "dnd": true, "hud": true, "close": ["steam", 4]});
        let c = Choices::from_json(&game);
        assert_eq!(
            c,
            Choices {
                power: true,
                effects: false,
                dnd: true,
                free_memory: false,
                close: vec!["steam".into()]
            }
        );
        restore(&json!({"power": null, "hypr": {}, "win": {}, "dnd": false}));
        restore(&Value::Null);
        let saved = start(&Choices::default());
        let closed = finish(&Choices::default());
        assert_eq!(saved, json!({"power": null, "hypr": {}, "win": {}, "dnd": false}));
        assert!(closed.is_empty());
    }
}
