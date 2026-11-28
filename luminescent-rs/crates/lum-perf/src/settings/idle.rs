//! Power & sleep: the power mode, and after how long the login screen shows, the screen goes off and the
//! computer sleeps. Whatever watches for idle decides those, so each has its own place: Caelestia's
//! shell.json, hypridle.conf, GNOME's settings or Windows' power plan.

// Caelestia and hypridle only matter on Linux, but their text handling builds (and is tested) everywhere.
#![cfg_attr(windows, allow(dead_code))]

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::Desk;
use crate::tweaks::{Kind, Tweak, Val};

pub const TIMEOUTS: &[(i64, &str)] = &[
    (0, "Never"),
    (1, "1 minute"),
    (2, "2 minutes"),
    (3, "3 minutes"),
    (5, "5 minutes"),
    (10, "10 minutes"),
    (15, "15 minutes"),
    (20, "20 minutes"),
    (30, "30 minutes"),
    (45, "45 minutes"),
    (60, "1 hour"),
    (120, "2 hours"),
    (180, "3 hours"),
    (300, "5 hours"),
];

const LABELS: [(&str, &str); 3] = [
    ("lock", "Show the login screen after"),
    ("screen", "Turn the screen off after"),
    ("sleep", "Go to sleep after"),
];

fn timeouts() -> Kind {
    Kind::Choice(TIMEOUTS.iter().map(|(m, t)| (Val::Int(*m), (*t).to_owned())).collect())
}

/// Which of the three an idle command is: "lock", "screen", "sleep", or "" for something else.
pub fn idle_kind(action: &Value) -> &'static str {
    let text = match action {
        Value::Array(parts) => {
            parts.iter().map(|p| p.as_str().unwrap_or_default()).collect::<Vec<_>>().join(" ")
        }
        Value::String(s) => s.clone(),
        _ => String::new(),
    };
    kind_of_text(&text)
}

fn kind_of_text(text: &str) -> &'static str {
    let words: Vec<&str> = text.split_whitespace().collect();
    if text.contains("dpms") {
        let waking =
            words.windows(2).any(|w| w[0].ends_with("dpms") && w[1] == "on") || text.contains("enable");
        return if waking { "" } else { "screen" };
    }
    if text.contains("lock") {
        return if text.contains("unlock") { "" } else { "lock" };
    }
    if ["suspend", "hibernate", "sleep"].iter().any(|w| text.contains(w)) { "sleep" } else { "" }
}

// ── Caelestia ────────────────────────────────────────────────────────────────

/// `~/.config/caelestia/shell.json`.
pub fn caelestia_shell() -> PathBuf {
    super::config_dir().join("caelestia").join("shell.json")
}

/// What Caelestia does until shell.json says otherwise.
fn caelestia_defaults() -> Vec<Value> {
    vec![
        json!({"timeout": 180, "idleAction": "lock"}),
        json!({"timeout": 300, "idleAction": "dpms off", "returnAction": "dpms on"}),
        json!({"timeout": 600, "idleAction": ["systemctl", "suspend-then-hibernate"]}),
    ]
}

fn caelestia_new(kind: &str) -> Value {
    match kind {
        "lock" => json!({"idleAction": "lock"}),
        "screen" => json!({"idleAction": "dpms off", "returnAction": "dpms on"}),
        _ => json!({"idleAction": ["systemctl", "suspend"]}),
    }
}

fn read_json(path: &Path) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .filter(Value::is_object)
        .unwrap_or(Value::Null)
}

/// Caelestia's `general.idle`.
pub fn caelestia_idle(path: &Path) -> Value {
    let idle = &read_json(path)["general"]["idle"];
    if idle.is_object() { idle.clone() } else { json!({}) }
}

/// Writes these keys into shell.json's `general.idle` in one go; Caelestia sees the file change by itself.
pub fn caelestia_write_idle(path: &Path, changes: Value) -> Result<(), String> {
    let mut d = read_json(path);
    if d.is_null() {
        if !path.is_file() {
            return Err("Caelestia's shell.json was not found.".into());
        }
        d = json!({});
    }
    if !d["general"].is_object() {
        d["general"] = json!({});
    }
    if !d["general"]["idle"].is_object() {
        d["general"]["idle"] = json!({});
    }
    if let (Some(idle), Some(changes)) = (d["general"]["idle"].as_object_mut(), changes.as_object()) {
        for (k, v) in changes {
            idle.insert(k.clone(), v.clone());
        }
    }
    let text = lum_core::pyjson::to_string(&d, lum_core::pyjson::Style::indented(4)) + "\n";
    super::write_atomic(path, &text).map_err(|e| format!("Could not write shell.json: {e}"))
}

fn caelestia_timeouts(path: &Path) -> Vec<Value> {
    match caelestia_idle(path).get("timeouts") {
        Some(Value::Array(list)) => list.iter().filter(|t| t.is_object()).cloned().collect(),
        _ => caelestia_defaults(),
    }
}

pub fn caelestia_minutes(path: &Path, kind: &str) -> i64 {
    caelestia_timeouts(path)
        .iter()
        .find(|t| idle_kind(&t["idleAction"]) == kind && t["enabled"].as_bool().unwrap_or(true))
        .map_or(0, |t| (t["timeout"].as_f64().unwrap_or(0.0) / 60.0).round() as i64)
}

/// 0 takes that step out. Steps of your own in the list stay as they are.
pub fn caelestia_set_minutes(path: &Path, kind: &str, minutes: i64) -> Result<(), String> {
    let mut out = Vec::new();
    let mut found = false;
    for t in caelestia_timeouts(path) {
        if idle_kind(&t["idleAction"]) != kind {
            out.push(t);
        } else if minutes > 0 && !found {
            let mut t = t;
            t["timeout"] = json!(minutes * 60);
            out.push(t);
            found = true;
        }
    }
    if minutes > 0 && !found {
        let mut t = caelestia_new(kind);
        t["timeout"] = json!(minutes * 60);
        out.push(t);
    }
    out.sort_by_key(|t| t["timeout"].as_i64().unwrap_or(0));
    caelestia_write_idle(path, json!({"timeouts": out}))
}

const CAELESTIA_SWITCHES: [(&str, &str, bool, &str); 3] = [
    ("lockBeforeSleep", "Show the login screen when the computer sleeps", true, ""),
    (
        "inhibitWhenAudio",
        "Stay awake while something is playing",
        true,
        "Music or a video playing holds off the login screen, screen off and sleep.",
    ),
    ("inhibitWhenCharging", "Stay awake while plugged in", false, ""),
];

fn caelestia_options() -> Vec<Tweak> {
    let path = caelestia_shell();
    let mut out: Vec<Tweak> = LABELS
        .iter()
        .map(|(k, label)| {
            Tweak::new("power", format!("idle:{k}"), *label, timeouts())
                .value(Some(Val::Int(caelestia_minutes(&path, k))))
        })
        .collect();
    out[0].help = "These three come from Caelestia and take effect straight away.".into();
    let idle = caelestia_idle(&path);
    for (key, label, default, help) in CAELESTIA_SWITCHES {
        out.push(
            Tweak::new("power", format!("idle:{key}"), label, Kind::Bool)
                .help(help)
                .value(Some(Val::Bool(idle[key].as_bool().unwrap_or(default)))),
        );
    }
    out
}

/// Caelestia's shell draws the wallpaper itself (its background layer is on screen).
#[cfg(unix)]
fn caelestia_draws(desk: &Desk) -> bool {
    let Some(layers) = desk.hypr.as_ref().and_then(|h| h.query("layers")) else { return false };
    layers.as_object().into_iter().flat_map(|m| m.values()).any(|mon| {
        mon["levels"].as_object().into_iter().flat_map(|l| l.values()).any(|layer| {
            layer.as_array().into_iter().flatten().any(|item| item["namespace"] == "caelestia-background")
        })
    })
}

// ── hypridle ─────────────────────────────────────────────────────────────────

pub fn hypridle_conf() -> PathBuf {
    super::config_dir().join("hypr").join("hypridle.conf")
}

fn hypridle_new(kind: &str) -> &'static str {
    match kind {
        "lock" => "loginctl lock-session",
        "screen" => "hyprctl dispatch dpms off",
        _ => "systemctl suspend",
    }
}

/// The `listener { ... }` blocks: where each starts and ends (with the newline after it).
fn listener_blocks(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    let lines: Vec<(usize, &str)> = text
        .split_inclusive('\n')
        .map(|l| {
            let start = at;
            at += l.len();
            (start, l)
        })
        .collect();
    let mut i = 0;
    while i < lines.len() {
        let (start, line) = lines[i];
        let t = line.trim_start();
        let opens = t.strip_prefix("listener").is_some_and(|rest| rest.trim_start().starts_with('{'));
        if opens && let Some(j) = (i + 1..lines.len()).find(|&j| lines[j].1.trim() == "}") {
            let (end_start, end_line) = lines[j];
            out.push((start, end_start + end_line.len()));
            i = j + 1;
            continue;
        }
        i += 1;
    }
    out
}

fn block_value<'a>(block: &'a str, key: &str) -> Option<&'a str> {
    block.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim())
    })
}

fn block_kind(block: &str) -> &'static str {
    block_value(block, "on-timeout").map_or("", kind_of_text)
}

pub fn hypridle_minutes(text: &str, kind: &str) -> i64 {
    listener_blocks(text)
        .into_iter()
        .map(|(a, b)| &text[a..b])
        .find_map(|block| {
            let secs: i64 = block_value(block, "timeout")?.parse().ok()?;
            (block_kind(block) == kind).then(|| (secs as f64 / 60.0).round() as i64)
        })
        .unwrap_or(0)
}

/// hypridle.conf with that step changed, added, or (0) taken out. Everything else stays as you wrote it.
pub fn hypridle_with(text: &str, kind: &str, minutes: i64) -> String {
    let mut out = String::new();
    let mut last = 0;
    let mut found = false;
    for (a, b) in listener_blocks(text) {
        out.push_str(&text[last..a]);
        last = b;
        let block = &text[a..b];
        if block_kind(block) != kind {
            out.push_str(block);
            continue;
        }
        if minutes == 0 || found {
            continue;
        }
        found = true;
        let mut done = false;
        for line in block.split_inclusive('\n') {
            match line.split_once('=') {
                Some((k, _)) if !done && k.trim() == "timeout" => {
                    let indent = &k[..k.len() - k.trim_start().len()];
                    let newline = if line.ends_with('\n') { "\n" } else { "" };
                    out.push_str(&format!("{indent}timeout = {}{newline}", minutes * 60));
                    done = true;
                }
                _ => out.push_str(line),
            }
        }
    }
    out.push_str(&text[last..]);
    if minutes > 0 && !found {
        let resume = if kind == "screen" { "\n    on-resume = hyprctl dispatch dpms on" } else { "" };
        out = format!(
            "{}\n\nlistener {{\n    timeout = {}\n    on-timeout = {}{resume}\n}}\n",
            out.trim_end_matches('\n'),
            minutes * 60,
            hypridle_new(kind)
        );
    }
    out
}

#[cfg(unix)]
fn hypridle_set(kind: &str, minutes: i64) -> Result<(), String> {
    use std::time::Duration;
    let path = hypridle_conf();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    super::write_atomic(&path, &hypridle_with(&text, kind, minutes))
        .map_err(|e| format!("Could not write hypridle.conf: {e}"))?;
    // hypridle only reads its config when it starts
    if super::output("systemctl", &["--user", "is-active", "hypridle"], Duration::from_secs(5)).is_some() {
        return super::run_err("systemctl", &["--user", "restart", "hypridle"], Duration::from_secs(10));
    }
    let _ = super::output("pkill", &["-x", "hypridle"], Duration::from_secs(5));
    let exe = super::program("hypridle").ok_or("hypridle is not installed")?;
    let mut cmd = std::process::Command::new(exe);
    cmd.stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    {
        use std::os::unix::process::CommandExt;
        // its own session, so it outlives us
        cmd.process_group(0);
    }
    cmd.spawn().map(|_| ()).map_err(|e| e.to_string())
}

fn hypridle_options() -> Vec<Tweak> {
    let text = std::fs::read_to_string(hypridle_conf()).unwrap_or_default();
    let mut out: Vec<Tweak> = LABELS
        .iter()
        .map(|(k, label)| {
            Tweak::new("power", format!("idle:{k}"), *label, timeouts())
                .value(Some(Val::Int(hypridle_minutes(&text, k))))
        })
        .collect();
    out[0].help =
        "These three are written to ~/.config/hypr/hypridle.conf and hypridle restarts to read them.".into();
    out
}

// ── GNOME ────────────────────────────────────────────────────────────────────

#[cfg(unix)]
mod gnome {
    use super::*;
    use crate::settings::options::{gs_get, gs_has, gs_set};

    pub const SESSION: &str = "org.gnome.desktop.session";
    pub const SAVER: &str = "org.gnome.desktop.screensaver";
    pub const POWER: &str = "org.gnome.settings-daemon.plugins.power";

    fn minutes(schema: &str, key: &str) -> i64 {
        (gs_get(schema, key).map_or(0, |v| v.as_int()) as f64 / 60.0).round() as i64
    }

    pub fn options() -> Vec<Tweak> {
        let mut out = Vec::new();
        if gs_has(SESSION) {
            out.push(
                Tweak::new("power", "idle:screen", LABELS[1].1, timeouts())
                    .value(Some(Val::Int(minutes(SESSION, "idle-delay")))),
            );
        }
        if gs_has(POWER) {
            let off = gs_get(POWER, "sleep-inactive-ac-type").is_some_and(|v| v.text() == "nothing");
            let now = if off { 0 } else { minutes(POWER, "sleep-inactive-ac-timeout") };
            out.push(Tweak::new("power", "idle:sleep", LABELS[2].1, timeouts()).value(Some(Val::Int(now))));
        }
        if gs_has(SAVER) {
            out.push(
                Tweak::new(
                    "power",
                    "idle:lock_on",
                    "Show the login screen when the screen goes off",
                    Kind::Bool,
                )
                .value(gs_get(SAVER, "lock-enabled")),
            );
            let mut wait: Vec<(Val, String)> = vec![(Val::Int(0), "No wait".into())];
            wait.extend(TIMEOUTS[1..].iter().map(|(m, t)| (Val::Int(*m), (*t).to_owned())));
            out.push(
                Tweak::new(
                    "power",
                    "idle:lock",
                    "Wait this long before asking for the password",
                    Kind::Choice(wait),
                )
                .value(Some(Val::Int(minutes(SAVER, "lock-delay")))),
            );
        }
        out
    }

    pub fn set(key: &str, value: &Val) -> Result<(), String> {
        let secs = Val::Int(value.as_int() * 60);
        match key {
            "idle:screen" => gs_set(SESSION, "idle-delay", &secs),
            "idle:sleep" => {
                let kind = if value.as_int() > 0 { "suspend" } else { "nothing" };
                gs_set(POWER, "sleep-inactive-ac-type", &Val::Text(kind.into()))?;
                gs_set(POWER, "sleep-inactive-ac-timeout", &secs)
            }
            "idle:lock_on" => gs_set(SAVER, "lock-enabled", &Val::Bool(value.as_bool())),
            "idle:lock" => gs_set(SAVER, "lock-delay", &secs),
            _ => Err(format!("{key} is not a setting here")),
        }
    }
}

/// Where idle is decided here.
#[cfg(unix)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    Caelestia,
    Hypridle,
    Gnome,
    None,
}

#[cfg(unix)]
fn source(desk: &Desk) -> Source {
    if desk.is_hyprland() && caelestia_draws(desk) {
        Source::Caelestia
    } else if super::program("hypridle").is_some() {
        Source::Hypridle
    } else if desk.backend == super::Backend::Gnome {
        Source::Gnome
    } else {
        Source::None
    }
}

/// The power mode and the idle steps.
pub fn options(desk: &Desk) -> Vec<Tweak> {
    let mut out = Vec::new();
    let profiles = crate::power::profiles();
    if !profiles.is_empty() {
        let label = if cfg!(windows) { "Power plan" } else { "Power mode" };
        let list = profiles.into_iter().map(|(id, name)| (Val::Text(id), name)).collect();
        out.push(
            Tweak::new("power", "power:profile", label, Kind::Choice(list))
                .help("Performance runs the processor faster and warmer, power saver the other way.")
                .value(crate::power::active().map(Val::Text)),
        );
    }
    #[cfg(windows)]
    {
        let _ = desk;
        out.extend(super::win::power_options());
    }
    #[cfg(unix)]
    match source(desk) {
        Source::Caelestia => out.extend(caelestia_options()),
        Source::Hypridle => out.extend(hypridle_options()),
        Source::Gnome => out.extend(gnome::options()),
        Source::None => {}
    }
    out
}

pub fn set(desk: &Desk, key: &str, value: &Val) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = desk;
        super::win::set_power(key, value)
    }
    #[cfg(unix)]
    {
        let kind = key.strip_prefix("idle:").unwrap_or("");
        match source(desk) {
            Source::Caelestia => {
                let path = caelestia_shell();
                if CAELESTIA_SWITCHES.iter().any(|s| s.0 == kind) {
                    caelestia_write_idle(&path, json!({ kind: value.as_bool() }))
                } else {
                    caelestia_set_minutes(&path, kind, value.as_int())
                }
            }
            Source::Hypridle => hypridle_set(kind, value.as_int()),
            Source::Gnome => gnome::set(key, value),
            Source::None => Err("nothing here decides when the computer is idle".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONF: &str = "general {
    lock_cmd = hyprlock
}

listener {
    timeout = 300
    on-timeout = loginctl lock-session
}

listener {
    timeout = 330
    on-timeout = hyprctl dispatch dpms off
    on-resume = hyprctl dispatch dpms on
}

listener {
    timeout = 60
    on-timeout = notify-send hello
}
";

    // tests/test_system_1_8_3.py
    #[test]
    fn hypridle() {
        assert_eq!(hypridle_minutes(CONF, "lock"), 5);
        assert_eq!(hypridle_minutes(CONF, "sleep"), 0);
        let changed = hypridle_with(CONF, "lock", 10);
        assert_eq!(hypridle_minutes(&changed, "lock"), 10);
        assert!(changed.contains("timeout = 330") && changed.contains("notify-send"));
        let gone = hypridle_with(CONF, "screen", 0);
        assert_eq!(hypridle_minutes(&gone, "screen"), 0);
        assert!(gone.contains("lock_cmd") && gone.contains("notify-send"));
        let added = hypridle_with(CONF, "sleep", 30);
        assert_eq!(hypridle_minutes(&added, "sleep"), 30);
        assert!(added.contains("systemctl suspend"));
    }

    #[test]
    fn caelestia_keeps_your_own_steps() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let path = dir.path().join("shell.json");
        let start = json!({"bar": {"x": 1}, "general": {"idle": {"timeouts": [
            {"timeout": 60, "idleAction": ["notify-send", "hi"]},
            {"timeout": 300, "idleAction": "dpms off", "returnAction": "dpms on"}]}}});
        std::fs::write(&path, start.to_string()).expect("write shell.json");
        assert_eq!(caelestia_minutes(&path, "screen"), 5);
        assert_eq!(caelestia_minutes(&path, "lock"), 0);
        caelestia_set_minutes(&path, "lock", 3).expect("lock");
        caelestia_set_minutes(&path, "screen", 10).expect("screen");
        let d: Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("json");
        let ts = d["general"]["idle"]["timeouts"].as_array().expect("timeouts");
        assert_eq!(d["bar"], json!({"x": 1}));
        assert_eq!(ts.iter().map(|t| t["timeout"].as_i64().unwrap_or(0)).collect::<Vec<_>>(), [60, 180, 600]);
        assert_eq!(ts[2]["returnAction"], "dpms on");
        caelestia_set_minutes(&path, "screen", 0).expect("screen off");
        assert_eq!(caelestia_minutes(&path, "screen"), 0);
        assert_eq!(caelestia_minutes(&path, "lock"), 3);
    }

    #[test]
    fn caelestia_without_shell_json_says_so() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let path = dir.path().join("shell.json");
        assert_eq!(caelestia_minutes(&path, "lock"), 3);
        assert!(caelestia_set_minutes(&path, "lock", 5).is_err());
    }

    #[test]
    fn kinds_of_idle_commands() {
        assert_eq!(idle_kind(&json!("lock")), "lock");
        assert_eq!(idle_kind(&json!("loginctl unlock-session")), "");
        assert_eq!(idle_kind(&json!(["systemctl", "suspend-then-hibernate"])), "sleep");
        assert_eq!(idle_kind(&json!("dpms off")), "screen");
        assert_eq!(idle_kind(&json!("dpms on")), "");
        assert_eq!(idle_kind(&json!("hyprctl dispatch dpms off")), "screen");
    }
}
