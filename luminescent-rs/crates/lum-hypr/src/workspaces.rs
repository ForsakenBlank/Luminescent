//! Workspace sets for Hyprland (System Settings → Workspaces), from `core/workspaces.py`.
//!
//! Workspaces are split into sets of the same size: with 4 per set, set 1 is 1-4, set 2 is 5-8 and so on. With
//! more than one monitor every monitor has its own sets ("split"): with 2 sets of 4 the first monitor has 1-8 and
//! the second 9-16, so the keys never throw you onto the other screen. The first monitor is the one your own
//! config gives workspace 1 to, else the leftmost. Switched off, all monitors share 1-8 as before.
//!
//! * Ctrl+Super+Left / Right go through the workspaces of the current set, then the monitor's named workspaces
//!   ("gaming"), then round to the other end (or stop, or carry on into the next set).
//! * Ctrl+Super+Up / Down go to the same spot in the set above / below (2 → 6 → 10).
//! * Every switch slides the way you pressed. Hyprland alone slides by workspace number, so going round from 1
//!   to 4 with Left came in from the wrong side; see the note above [`LUA`].
//! * Optionally the same keys with Shift move the active window along, Super + the scroll wheel cycles too, and
//!   Ctrl+Super+1…9 go straight to that workspace of the set you are in.
//! * Every workspace of every set can be kept (persistent) so it is there before anything opens on it, and
//!   Caelestia's bar is told how many make a set, so it shows the set you are in.
//!
//! All of it is Lua inside Hyprland (0.55+ with a Lua config): the keys answer instantly and keep working
//! whatever Luminescent is doing. Hyprland forgets it when its config reloads; System Settings puts it back.
//! Switching it off reloads Hyprland's config, which brings your own binds for those keys back.

use std::collections::HashSet;

use serde_json::Value;

use crate::lua::{WORKSPACES_DESC, lstr};

pub const WRAPS: &[(&str, &str)] = &[
    ("round", "Goes round to the other end of the set"),
    ("next_set", "Carries on into the next set (Right on 4 goes to 5)"),
    ("stop", "Stops"),
];

pub const ANIMS: &[(&str, &str)] = &[
    ("slide", "Slide the way you pressed"),
    ("fade", "Fade"),
    ("none", "No animation"),
    ("hypr", "Leave it to Hyprland (can slide the wrong way)"),
];

const MODS: &[&str] = &["SUPER + CONTROL", "CONTROL + SUPER", "SUPER + CTRL", "CTRL + SUPER"];
const MODS_SHIFT: &[&str] = &[
    "SUPER + CONTROL + SHIFT",
    "SUPER + SHIFT + CONTROL",
    "CONTROL + SHIFT + SUPER",
    "SHIFT + SUPER + CONTROL",
    "CONTROL + SUPER + SHIFT",
    "SHIFT + CONTROL + SUPER",
    "SUPER + CTRL + SHIFT",
    "CTRL + SUPER + SHIFT",
];

/// The `workspaces` settings, with Python's defaults and limits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub on: bool,
    pub per: usize,
    pub sets: usize,
    pub wrap: String,
    pub anim: String,
    pub named: bool,
    pub move_keys: bool,
    pub scroll: bool,
    pub scroll_invert: bool,
    pub persistent: bool,
    pub bar: bool,
    pub split: bool,
    pub first: String,
    pub digits: bool,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            on: false,
            per: 4,
            sets: 2,
            wrap: "round".into(),
            anim: "slide".into(),
            named: true,
            move_keys: true,
            scroll: false,
            scroll_invert: false,
            persistent: true,
            bar: true,
            split: true,
            first: String::new(),
            digits: false,
        }
    }
}

/// The settings as saved, over the defaults. 1.9.0's wrap names (fade, vertical, instant, slide) all went
/// round, so they become "round".
pub fn config(saved: &Value) -> Config {
    let d = Config::default();
    let flag = |k: &str, default: bool| saved[k].as_bool().unwrap_or(default);
    let count = |k: &str, default: usize| {
        let n = saved[k].as_i64().or_else(|| saved[k].as_f64().map(|f| f as i64)).unwrap_or(default as i64);
        n.clamp(1, 10) as usize
    };
    let pick = |k: &str, list: &[(&str, &str)], default: &str| {
        let v = saved[k].as_str().unwrap_or(default);
        if list.iter().any(|(key, _)| *key == v) { v.to_owned() } else { default.to_owned() }
    };
    Config {
        on: flag("on", d.on),
        per: count("per", d.per),
        sets: count("sets", d.sets),
        wrap: pick("wrap", WRAPS, "round"),
        anim: pick("anim", ANIMS, "slide"),
        named: flag("named", d.named),
        move_keys: flag("move_keys", d.move_keys),
        scroll: flag("scroll", d.scroll),
        scroll_invert: flag("scroll_invert", d.scroll_invert),
        persistent: flag("persistent", d.persistent),
        bar: flag("bar", d.bar),
        split: flag("split", d.split),
        first: match &saved["first"] {
            Value::String(s) => s.clone(),
            Value::Null | Value::Bool(false) => String::new(),
            other => other.to_string(),
        },
        digits: flag("digits", d.digits),
    }
}

/// How Hyprland animates workspaces now, so it can be put back after a key press.
#[derive(Debug, Clone, PartialEq)]
pub struct Anim {
    pub enabled: bool,
    pub speed: f64,
    pub bezier: String,
    pub style: String,
}

impl Default for Anim {
    fn default() -> Anim {
        Anim { enabled: true, speed: 5.0, bezier: "default".into(), style: "slide".into() }
    }
}

/// The workspaces animation in an `animations` query reply.
pub fn anim_of(reply: &Value) -> Anim {
    for a in reply.as_array().into_iter().flatten() {
        let items = match a {
            Value::Array(list) => list.iter().collect::<Vec<_>>(),
            other => vec![other],
        };
        for x in items {
            if x["name"] == "workspaces" {
                let text = |k: &str, d: &str| x[k].as_str().filter(|s| !s.is_empty()).unwrap_or(d).to_owned();
                return Anim {
                    enabled: x["enabled"].as_bool().unwrap_or(true),
                    speed: x["speed"].as_f64().filter(|s| *s != 0.0).unwrap_or(5.0),
                    bezier: text("bezier", "default"),
                    style: text("style", "slide"),
                };
            }
        }
    }
    Anim::default()
}

/// Your own workspace animation as (kind, how far): "slidefade 20%" stays a slidefade of 20 %, anything else is
/// a plain slide. The direction goes in between: "slide left", "slidefade top 20%".
pub fn slide_parts(style: &str) -> (&'static str, String) {
    let words: Vec<&str> = style.split_whitespace().collect();
    let kind = if words.first().is_some_and(|w| w.starts_with("slidefade")) { "slidefade" } else { "slide" };
    let perc = match words.last() {
        Some(w) if w.ends_with('%') => format!(" {w}"),
        _ => String::new(),
    };
    (kind, perc)
}

/// The monitors in the order their blocks of workspaces go. A monitor your own config already gives workspaces
/// to (workspace rule "1" on HDMI-A-2) keeps them, so it comes first; the rest go left to right. `first`
/// (Workspaces → First monitor) puts that one in front whatever the config says.
pub fn monitor_order(monitors: &Value, rules: &Value, first: &str) -> Vec<String> {
    let mut lowest: std::collections::HashMap<&str, u64> = std::collections::HashMap::new();
    for r in rules.as_array().into_iter().flatten() {
        let ws = r["workspaceString"].as_str().unwrap_or("");
        if let (Ok(n), Some(mon)) = (ws.parse::<u64>(), r["monitor"].as_str())
            && ws.bytes().all(|b| b.is_ascii_digit())
            && !mon.is_empty()
        {
            let e = lowest.entry(mon).or_insert(u64::MAX);
            *e = (*e).min(n);
        }
    }
    let mut real: Vec<&Value> = monitors
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["name"].as_str().is_some_and(|n| !n.is_empty()))
        .collect();
    real.sort_by(|a, b| {
        let key = |m: &Value| {
            let name = m["name"].as_str().unwrap_or("");
            (
                lowest.get(name).copied().unwrap_or(u64::MAX),
                m["x"].as_i64().unwrap_or(0),
                m["y"].as_i64().unwrap_or(0),
                name.to_owned(),
            )
        };
        key(a).cmp(&key(b))
    });
    let mut names: Vec<String> = real.iter().filter_map(|m| m["name"].as_str()).map(str::to_owned).collect();
    if let Some(at) = names.iter().position(|n| n == first) {
        let name = names.remove(at);
        names.insert(0, name);
    }
    names
}

/// (monitor name or "", the workspaces of each set): what the settings page draws.
pub fn layout(cfg: &Config, order: &[String]) -> Vec<(String, Vec<Vec<usize>>)> {
    let (per, sets) = (cfg.per, cfg.sets);
    let names: Vec<String> = if cfg.split && order.len() > 1 { order.to_vec() } else { vec![String::new()] };
    names
        .into_iter()
        .enumerate()
        .map(|(k, name)| {
            let blocks =
                (0..sets).map(|s| (0..per).map(|i| k * per * sets + s * per + i + 1).collect()).collect();
            (name, blocks)
        })
        .collect()
}

/// Python's `repr` of a float: always with a dot.
fn float_text(f: f64) -> String {
    if f.fract() == 0.0 && f.abs() < 1e16 { format!("{f:.1}") } else { f.to_string() }
}

fn others(mods: &[&str], key: &str) -> String {
    let list: Vec<String> = mods.iter().map(|m| lstr(&format!("{m} + {key}"))).collect();
    format!("{{ {} }}", list.join(", "))
}

/// The Lua that installs the sets: the code above, the stray workspaces' fixes, the keys and the rules.
pub fn lua_code(
    cfg: &Config,
    anim: &Anim,
    order: &[String],
    own_rules: &HashSet<String>,
    stray: &[String],
) -> String {
    let q = lstr;
    let split = cfg.split && order.len() > 1;
    let (kind, perc) = slide_parts(&anim.style);
    let bool_text = |b: bool| if b { "true" } else { "false" };
    let order_list: Vec<String> = order.iter().map(|n| q(n)).collect();
    let code = LUA
        .replace("__PER__", &cfg.per.to_string())
        .replace("__SETS__", &cfg.sets.to_string())
        .replace("__WRAP__", &q(&cfg.wrap))
        .replace("__MODE__", &q(&cfg.anim))
        .replace("__NAMED__", bool_text(cfg.named))
        .replace("__KIND__", &q(kind))
        .replace("__PERC__", &q(&perc))
        .replace("__SPLIT__", bool_text(split))
        .replace("__ORDER__", &order_list.join(", "))
        .replace("__AEN__", bool_text(anim.enabled))
        .replace("__ASPEED__", &float_text(anim.speed))
        .replace("__ABEZ__", &q(&anim.bezier))
        .replace("__ASTYLE__", &q(&anim.style))
        .replace("__DESC__", &q(WORKSPACES_DESC));
    // the stray workspaces go before the rules: a rule would pull the workspace over
    let mut lines = vec![code];
    lines.extend(stray.iter().cloned());
    let mut keys = vec![("Right", "W.step(1)"), ("Left", "W.step(-1)")];
    if cfg.sets > 1 {
        keys.extend([("Down", "W.set(1)"), ("Up", "W.set(-1)")]);
    }
    for (key, call) in keys {
        lines.push(format!(
            "W.key({}, {}, function() {call} end)",
            q(&format!("SUPER + CONTROL + {key}")),
            others(MODS, key)
        ));
        if cfg.move_keys {
            let moving = &call[..call.len() - 1];
            lines.push(format!(
                "W.key({}, {}, function() {moving}, true) end)",
                q(&format!("SUPER + CONTROL + SHIFT + {key}")),
                others(MODS_SHIFT, key)
            ));
        }
    }
    if cfg.digits {
        // by key code (10 = the 1 key), so it works on every keyboard layout
        for i in 1..=cfg.per.min(10) {
            let code = format!("code:{}", 9 + i);
            let sym = (i % 10).to_string();
            let both = |mods: &[&str]| {
                let a = others(mods, &code);
                let b = others(mods, &sym);
                format!("{}, {}", &a[..a.len() - 2], &b[2..])
            };
            lines.push(format!(
                "W.key({}, {}, function() W.pick({i}) end)",
                q(&format!("SUPER + CONTROL + {code}")),
                both(MODS)
            ));
            if cfg.move_keys {
                lines.push(format!(
                    "W.key({}, {}, function() W.pick({i}, true) end)",
                    q(&format!("SUPER + CONTROL + SHIFT + {code}")),
                    both(MODS_SHIFT)
                ));
            }
        }
    }
    if cfg.scroll {
        let (up, down) =
            if cfg.scroll_invert { ("W.step(-1)", "W.step(1)") } else { ("W.step(1)", "W.step(-1)") };
        for (key, call) in [("mouse_up", up), ("mouse_down", down)] {
            lines.push(format!(
                "W.key({}, {}, function() {call} end)",
                q(&format!("SUPER + {key}")),
                others(&["SUPER"], key)
            ));
        }
    }
    let block = cfg.per * cfg.sets;
    let names: Vec<String> = if split { order.to_vec() } else { order.iter().take(1).cloned().collect() };
    let names = if names.is_empty() { vec![String::new()] } else { names };
    if cfg.persistent {
        for (k, name) in names.iter().enumerate() {
            for i in k * block + 1..=(k + 1) * block {
                if own_rules.contains(&i.to_string()) {
                    continue; // your own config already has a rule for it
                }
                let mon = if name.is_empty() { String::new() } else { format!(", monitor = {}", q(name)) };
                lines.push(format!(
                    "W.rules[#W.rules + 1] = hl.workspace_rule({{ workspace = {}{mon}, persistent = true }})",
                    q(&i.to_string())
                ));
            }
        }
    }
    lines.join("\n")
}

/// Lua for open workspaces whose number belongs to another monitor's block (workspace 4 open on the second
/// monitor, which now has 9-16). They stay on the screen they are on and get the number of the same spot in that
/// monitor's block (4 becomes 12), so no window jumps to another monitor when sets are switched on. If that
/// number is taken, the windows move over to it instead.
pub fn stray(cfg: &Config, order: &[String], workspaces: &Value, clients: &Value) -> Vec<String> {
    if !cfg.split || order.len() < 2 {
        return Vec::new();
    }
    let block = (cfg.per * cfg.sets) as i64;
    let spaces: Vec<&Value> = workspaces.as_array().into_iter().flatten().collect();
    let mut taken: HashSet<i64> = spaces.iter().filter_map(|w| w["id"].as_i64()).collect();
    let mut out = Vec::new();
    for w in spaces {
        let (Some(wid), Some(mon)) = (w["id"].as_i64(), w["monitor"].as_str()) else { continue };
        let Some(at) = order.iter().position(|o| o == mon) else { continue };
        if wid < 1 || wid > block * order.len() as i64 || order[((wid - 1) / block) as usize] == mon {
            continue;
        }
        let new = at as i64 * block + (wid - 1) % block + 1;
        if !taken.contains(&new) {
            taken.remove(&wid);
            taken.insert(new);
            out.push(format!(
                "pcall(function() hl.dispatch(hl.dsp.workspace.change_id({{ workspace = {wid}, id = {new} }})) end)"
            ));
            continue;
        }
        for c in clients.as_array().into_iter().flatten() {
            if c["workspace"]["id"].as_i64() == Some(wid)
                && let Some(addr) = c["address"].as_str().filter(|a| !a.is_empty())
            {
                out.push(format!(
                    "pcall(function() hl.dispatch(hl.dsp.window.move({{ workspace = {new}, window = {}, follow = false }})) end)",
                    lstr(&format!("address:{addr}"))
                ));
            }
        }
    }
    out
}

/// Caelestia's bar shows workspaces in groups of `bar.workspaces.shown`: one group is one set. Changes
/// `shell.json` (its other settings kept) and says whether it had to.
pub fn caelestia_shown(shell: &Value, n: usize) -> Option<Value> {
    let mut d = if shell.is_object() { shell.clone() } else { Value::Object(Default::default()) };
    if !d["bar"].is_object() {
        d["bar"] = Value::Object(Default::default());
    }
    if !d["bar"]["workspaces"].is_object() {
        d["bar"]["workspaces"] = Value::Object(Default::default());
    }
    if d["bar"]["workspaces"]["shown"].as_u64() == Some(n as u64) {
        return None;
    }
    d["bar"]["workspaces"]["shown"] = n.into();
    Some(d)
}

/// Hyprland with the Lua API (0.55+).
#[cfg(unix)]
pub fn available(hypr: &crate::Hypr) -> bool {
    hypr.available() && hypr.value("type(hl.timer)").as_deref() == Some("function")
}

/// Your own binds for the sets' keys are taken out of Hyprland while the sets have them, and only a config reload
/// brings them back. True when `new` gives up keys that `old` had.
pub fn frees_keys(old: &Value, new: &Value) -> bool {
    let (old, new) = (config(old), config(new));
    let digits = |c: &Config| if c.digits { c.per.min(10) } else { 0 };
    old.on
        && ((old.sets > 1 && new.sets < 2)
            || (old.move_keys && !new.move_keys)
            || (old.scroll && !new.scroll)
            || digits(&old) > digits(&new))
}

/// Where the number Caelestia's bar had before the sets changed it is kept in the settings (`null`: it had none).
pub const BAR_BEFORE: &str = "bar_before";

/// Installs the binds (or does nothing when switched off). Gives back what Caelestia's bar had before, when it was
/// changed for the first time.
#[cfg(unix)]
pub fn apply(hypr: &crate::Hypr, saved: &Value) -> Result<Option<Value>, String> {
    let cfg = config(saved);
    if !cfg.on {
        return Ok(None);
    }
    if !available(hypr) {
        return Err("needs Hyprland 0.55 or newer with a Lua config".into());
    }
    // a one-off fade may be set this very moment: put your own animation back before reading it
    let _ = hypr.lua("if LUMI and LUMI.ws and LUMI.ws.temp then pcall(hl.animation, LUMI.ws.anim) LUMI.ws.temp = false end");
    let rules = hypr.query("workspacerules").unwrap_or(Value::Null);
    let order = monitor_order(&hypr.query("monitors").unwrap_or(Value::Null), &rules, &cfg.first);
    let own: HashSet<String> = rules
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["workspaceString"].as_str())
        .map(str::to_owned)
        .collect();
    let strays = stray(
        &cfg,
        &order,
        &hypr.query("workspaces").unwrap_or(Value::Null),
        &hypr.query("clients").unwrap_or(Value::Null),
    );
    let anim = anim_of(&hypr.query("animations").unwrap_or(Value::Null));
    hypr.lua(&lua_code(&cfg, &anim, &order, &own, &strays))?;
    if !cfg.bar {
        return Ok(None);
    }
    let before = set_shown_in(&caelestia_shell(), Some(cfg.per))?;
    Ok(before.filter(|_| saved.get(BAR_BEFORE).is_none()))
}

/// Removes ours and reloads Hyprland's config, so your own binds for those keys come back.
#[cfg(unix)]
pub fn turn_off(hypr: &crate::Hypr) {
    if !hypr.available() {
        return;
    }
    let _ = hypr.lua(
        "if LUMI and LUMI.ws then local W = LUMI.ws \
         if W.temp then pcall(hl.animation, W.anim) W.temp = false end \
         for _, b in pairs(W.binds or {}) do pcall(function() b:remove() end) end \
         for _, s in pairs(W.slots or {}) do pcall(function() s:set_enabled(false) end) end \
         for _, r in pairs(W.rules or {}) do pcall(function() r:set_enabled(false) end) end \
         W.binds, W.rules = {}, {} end",
    );
    let _ = hypr.request("reload");
}

/// `~/.config/caelestia/shell.json`.
pub fn caelestia_shell() -> std::path::PathBuf {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")))
        .unwrap_or_default();
    config.join("caelestia").join("shell.json")
}

/// What is said when Caelestia's own settings file can not be understood, so nothing is written into it.
pub const NOT_JSON: &str = "Caelestia's shell.json is not valid JSON, so it was left alone";

/// Gives Caelestia's bar the number it had before the sets. One you set yourself in the meantime stays.
pub fn restore_caelestia_shown(saved: &Value) -> Result<(), String> {
    restore_shown_in(&caelestia_shell(), saved)
}

fn restore_shown_in(path: &std::path::Path, saved: &Value) -> Result<(), String> {
    let Some(before) = saved.get(BAR_BEFORE) else { return Ok(()) };
    let now = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let ours = config(saved).per as u64;
    if now.is_some_and(|n| n["bar"]["workspaces"]["shown"].as_u64() == Some(ours)) {
        set_shown_in(path, before.as_u64().map(|n| n as usize))?;
    }
    Ok(())
}

/// Tells Caelestia's bar how many workspaces make a set (`None`: Caelestia's own number). Without Caelestia there is
/// nothing to tell. Gives back what the file had when it was changed.
fn set_shown_in(path: &std::path::Path, n: Option<usize>) -> Result<Option<Value>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("Could not read Caelestia's shell.json: {e}"))?;
    let shell: Value = serde_json::from_str(&text).map_err(|e| format!("{NOT_JSON} (line {})", e.line()))?;
    let was = shell["bar"]["workspaces"]["shown"].clone();
    let next = match n {
        Some(n) => caelestia_shown(&shell, n),
        None => without_shown(&shell),
    };
    let Some(next) = next else { return Ok(None) };
    let mut text = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut ser = serde_json::Serializer::with_formatter(&mut text, formatter);
    serde::Serialize::serialize(&next, &mut ser).map_err(|e| e.to_string())?;
    text.push(b'\n');
    let tmp = path.with_extension("json.lum-tmp");
    let fail = |e: std::io::Error| format!("Could not write Caelestia's shell.json: {e}");
    let before = path.with_extension("json.before-luminescent");
    if !before.exists() {
        std::fs::copy(path, &before).map_err(fail)?;
    }
    std::fs::write(&tmp, &text).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(fail)?;
    Ok(Some(was))
}

/// shell.json without the number, and without the groups that leaves empty.
fn without_shown(shell: &Value) -> Option<Value> {
    let mut d = shell.clone();
    let bar = d.get_mut("bar")?.as_object_mut()?;
    let workspaces = bar.get_mut("workspaces")?.as_object_mut()?;
    workspaces.shift_remove("shown")?;
    if workspaces.is_empty() {
        bar.shift_remove("workspaces");
    }
    if bar.is_empty() {
        d.as_object_mut()?.shift_remove("bar");
    }
    Some(d)
}

// Hyprland picks the direction of a workspace slide from the workspace numbers alone (a higher number comes in
// from the right), so going round from 1 to 4 with Left slid the wrong way, and so did anything to or from a
// named workspace. Its animation style takes the direction as a second word though ("slide left", "slide top"):
// every key press sets the style for the way that was pressed, switches, and puts your own style back.
pub const LUA: &str = r#"
LUMI = LUMI or {}
LUMI.ws = LUMI.ws or {}
local W = LUMI.ws
for _, b in pairs(W.binds or {}) do pcall(function() b:remove() end) end
for _, r in pairs(W.rules or {}) do pcall(function() r:set_enabled(false) end) end
W.binds, W.rules = {}, {}
-- a key gets one bind that stays until Hyprland's config reloads; changing a setting only switches binds on and
-- off and swaps what they call (removing binds over and over can crash Hyprland 0.56, see core/hypr.py)
W.slots = W.slots or {}
W.fns = {}
for _, s in pairs(W.slots) do pcall(function() s:set_enabled(false) end) end
W.per, W.sets, W.wrap, W.mode, W.split, W.extras = __PER__, __SETS__, __WRAP__, __MODE__, __SPLIT__, __NAMED__
W.kind, W.perc = __KIND__, __PERC__
W.order = { __ORDER__ }
if type(W.last) ~= "table" then W.last = {} end
W.anim = { leaf = "workspaces", enabled = __AEN__, speed = __ASPEED__, bezier = __ABEZ__, style = __ASTYLE__ }
W.ms = math.floor(__ASPEED__ * 100 + 200)
W.temp = false
-- the focused monitor's name and the number its workspaces start after: with a block of 8, the first monitor has
-- 1-8 (base 0) and the second 9-16 (base 8). One shared pool (W.split off) always starts at 0.
function W.base()
  local m = hl.get_active_monitor()
  local name = m and m.name or ""
  if not W.split then return 0, "", m end
  for i, n in ipairs(W.order) do
    if n == name then return (i - 1) * W.per * W.sets, name, m end
  end
  W.order[#W.order + 1] = name                 -- a monitor plugged in later gets the next block
  return (#W.order - 1) * W.per * W.sets, name, m
end
-- where you are in this monitor's block (1 .. per * sets), the block's base, whether the workspace on screen
-- really is one of the block's, and its name when it is a named one ("gaming")
function W.cur()
  local base, name, m = W.base()
  local total = W.per * W.sets
  local w = m and m.active_workspace or hl.get_active_workspace()
  local id = w and not w.special and w.id
  if id and id > base and id <= base + total then W.last[name] = id return id - base, base, true end
  local named = w and not w.special and not w.id and w.name or nil
  local l = W.last[name]
  if l and l > base and l <= base + total then return l - base, base, false, named end
  return 1, base, false, named
end
-- the named workspaces on the focused monitor, in name order: they sit after the last workspace of a set, so
-- the arrow keys reach them too
function W.named()
  local out = {}
  if not W.extras then return out end
  local m = hl.get_active_monitor()
  for _, w in ipairs(hl.get_workspaces()) do
    if not w.special and not w.id and w.name and w.monitor and m and w.monitor.name == m.name then
      out[#out + 1] = w.name
    end
  end
  table.sort(out)
  return out
end
-- dir: "left" / "right" / "top" / "bottom", the way the new workspace should come in from
function W.style(dir)
  if W.mode == "hypr" or not dir then return nil end
  if W.mode == "fade" then return "fade" end
  if W.mode == "none" then return "none" end
  return W.kind .. " " .. dir .. W.perc
end
function W.go(target, dir, move)
  local m = hl.get_active_monitor()
  local cur = m and m.active_workspace
  local num = type(target) == "number"
  if not move and cur then
    if num and cur.id == target then return end
    if not num and not cur.id and "name:" .. tostring(cur.name) == target then return end
  end
  if num and W.split and m then                -- one of this monitor's workspaces sits on another screen: bring it back
    local ok, t = pcall(hl.get_workspace, target)
    if ok and t and t.monitor and t.monitor.name ~= m.name then
      pcall(function() hl.dispatch(hl.dsp.workspace.move({ workspace = target, monitor = m.name })) end)
    end
  end
  local d
  if move then d = hl.dsp.window.move({ workspace = target }) else d = hl.dsp.focus({ workspace = target }) end
  local want = W.style(dir) or W.anim.style
  if W.timer then pcall(function() W.timer:set_enabled(false) end) W.timer = nil end
  if want ~= W.anim.style then
    local a = {}
    for k, v in pairs(W.anim) do a[k] = v end
    if want == "none" then a.enabled = false else a.style = want a.enabled = true end
    pcall(hl.animation, a)
    W.temp = true
  elseif W.temp then
    pcall(hl.animation, W.anim)
    W.temp = false
  end
  hl.dispatch(d)
  if num then W.last[W.split and m and m.name or ""] = target end
  if W.temp then                               -- your own animation again once this one has played
    W.timer = hl.timer(function() pcall(hl.animation, W.anim) W.temp = false W.timer = nil end,
                       { timeout = W.ms, type = "oneshot" })
  end
end
-- Left / Right: along the set (or all sets with "next_set"), then the monitor's named workspaces, then round
function W.step(dx, move)
  local n, base, here, named = W.cur()
  local dir = dx > 0 and "right" or "left"
  local names = W.named()
  if not here and not named then return W.go(base + n, dir, move) end   -- a workspace of another block: back home
  local per, total = W.per, W.per * W.sets
  local lo, hi = 1, total
  if W.wrap ~= "next_set" then
    lo = math.floor((n - 1) / per) * per + 1
    hi = lo + per - 1
  end
  local ring, at = {}, nil
  for i = lo, hi do
    ring[#ring + 1] = base + i
    if here and i == n then at = #ring end
  end
  for _, nm in ipairs(names) do
    ring[#ring + 1] = "name:" .. nm
    if named == nm then at = #ring end
  end
  if not at then return W.go(base + n, dir, move) end
  local to = at + dx
  if to < 1 or to > #ring then
    if W.wrap == "stop" then return end
    to = (to - 1) % #ring + 1
  end
  W.go(ring[to], dir, move)
end
-- Up / Down: the same spot in the set above / below, always sliding the way you pressed
function W.set(dy, move)
  if W.sets < 2 then return end
  local n, base = W.cur()
  local set, pos = math.floor((n - 1) / W.per), (n - 1) % W.per
  local ns = set + dy
  if ns < 0 or ns >= W.sets then
    if W.wrap == "stop" then return end
    ns = ns % W.sets
  end
  W.go(base + ns * W.per + pos + 1, dy > 0 and "bottom" or "top", move)
end
function W.pick(i, move)                       -- the i-th workspace of the set you are in
  if i > W.per then return end
  local n, base, here = W.cur()
  local pos = (n - 1) % W.per + 1
  W.go(base + math.floor((n - 1) / W.per) * W.per + i, (i < pos and here) and "left" or "right", move)
end
function W.key(keys, others, fn)
  W.fns[keys] = fn
  local s = W.slots[keys]
  if s then pcall(function() s:set_enabled(true) end) return end
  for _, k in ipairs(others) do pcall(hl.unbind, k) end      -- your own binds for the key, however they are spelt
  W.slots[keys] = hl.bind(keys, function() local f = W.fns[keys] if f then f() end end, { description = __DESC__ })
end
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shell_json_with_a_mistake_in_it_is_left_alone() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("shell.json");
        let broken = "{\n  \"bar\": {\"persistent\": true},\n}";
        std::fs::write(&path, broken).expect("written");
        assert!(set_shown_in(&path, Some(4)).is_err_and(|e| e.contains("left alone")));
        assert_eq!(std::fs::read_to_string(&path).expect("read"), broken);
        std::fs::write(&path, "{\"bar\": {\"persistent\": true}}").expect("written");
        assert_eq!(set_shown_in(&path, Some(4)), Ok(Some(Value::Null)));
        let now: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("still JSON");
        assert_eq!(now["bar"]["persistent"], true);
        assert_eq!(now["bar"]["workspaces"]["shown"], 4);
        let before = std::fs::read_to_string(dir.path().join("shell.json.before-luminescent"));
        assert!(before.expect("a copy").contains("persistent"));
    }

    #[test]
    fn the_bar_gets_its_own_number_back() {
        let dir = tempfile::tempdir().expect("a folder");
        let path = dir.path().join("shell.json");
        let shown = || -> Value {
            serde_json::from_str(&std::fs::read_to_string(&path).expect("read")).expect("still JSON")
        };
        std::fs::write(&path, r#"{"bar": {"workspaces": {"shown": 5}}}"#).expect("written");
        let before = set_shown_in(&path, Some(4)).expect("changed").expect("it was changed");
        assert_eq!(before, 5);
        let mut saved = serde_json::json!({"on": true, "per": 4});
        saved[BAR_BEFORE] = before;
        restore_shown_in(&path, &saved).expect("put back");
        assert_eq!(shown()["bar"]["workspaces"]["shown"], 5);

        std::fs::write(&path, r#"{"border": {}, "bar": {"workspaces": {"shown": 7}}}"#).expect("written");
        restore_shown_in(&path, &saved).expect("nothing to do");
        assert_eq!(shown()["bar"]["workspaces"]["shown"], 7, "you set that one yourself");

        std::fs::write(&path, r#"{"border": {}}"#).expect("written");
        saved[BAR_BEFORE] = set_shown_in(&path, Some(4)).expect("changed").expect("it was changed");
        restore_shown_in(&path, &saved).expect("put back");
        assert_eq!(shown(), serde_json::json!({"border": {}}), "it had none");
    }

    #[test]
    fn turning_something_off_gives_its_keys_back() {
        let saved = |more: Value| {
            let mut d = serde_json::json!({"on": true, "scroll": true, "digits": true, "per": 6});
            for (k, v) in more.as_object().into_iter().flatten() {
                d[k] = v.clone();
            }
            d
        };
        let all = saved(serde_json::json!({}));
        for less in [
            serde_json::json!({"scroll": false}),
            serde_json::json!({"digits": false}),
            serde_json::json!({"move_keys": false}),
            serde_json::json!({"sets": 1}),
            serde_json::json!({"per": 4}),
        ] {
            assert!(frees_keys(&all, &saved(less.clone())), "{less}");
            assert!(!frees_keys(&saved(less), &all), "more keys need no reload");
        }
        assert!(!frees_keys(&all, &saved(serde_json::json!({"wrap": "stop"}))));
    }
}
