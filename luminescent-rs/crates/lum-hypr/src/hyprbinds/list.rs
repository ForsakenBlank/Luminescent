//! Hyprland's binds and the config's `hl.bind` lines put together into readable rows.

use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::eval::{Lua, evaluate, join};
use super::lex::{Kind, Tok};
use super::parse::{Call, parse_config};
use super::{is_lua, lua_dispatcher};
use crate::lua::{BIND_DESC, WORKSPACES_DESC};

pub const MOD_BITS: [(i64, &str); 8] = [
    (64, "SUPER"),
    (4, "CTRL"),
    (8, "ALT"),
    (1, "SHIFT"),
    (2, "CAPS"),
    (16, "MOD2"),
    (32, "MOD3"),
    (128, "MOD5"),
];

/// A modifier as written in a config, in Hyprland's own spelling.
pub fn mod_name(word: &str) -> Option<&'static str> {
    Some(match word {
        "SUPER" | "WIN" | "LOGO" | "MOD4" => "SUPER",
        "CTRL" | "CONTROL" => "CTRL",
        "ALT" | "MOD1" => "ALT",
        "SHIFT" => "SHIFT",
        "CAPS" => "CAPS",
        "MOD2" => "MOD2",
        "MOD3" => "MOD3",
        "MOD5" => "MOD5",
        _ => return None,
    })
}

/// xkb keycodes (evdev + 8) that configs bind as `code:N`, shown as the key on the cap.
const KEYCODES: [(u32, &str); 17] = [
    (10, "1"),
    (11, "2"),
    (12, "3"),
    (13, "4"),
    (14, "5"),
    (15, "6"),
    (16, "7"),
    (17, "8"),
    (18, "9"),
    (19, "0"),
    (20, "-"),
    (21, "="),
    (82, "Num −"),
    (86, "Num +"),
    (63, "Num *"),
    (106, "Num /"),
    (104, "Num Enter"),
];

const MOUSE: [(&str, &str); 13] = [
    ("mouse:272", "Left mouse"),
    ("mouse:273", "Right mouse"),
    ("mouse:274", "Middle mouse"),
    ("mouse:275", "Mouse back"),
    ("mouse:276", "Mouse forward"),
    ("mouse:277", "Mouse extra 1"),
    ("mouse:278", "Mouse extra 2"),
    ("mouse:279", "Mouse extra 3"),
    ("mouse:280", "Mouse extra 4"),
    ("mouse_up", "Wheel up"),
    ("mouse_down", "Wheel down"),
    ("mouse_left", "Wheel left"),
    ("mouse_right", "Wheel right"),
];

/// Dispatcher paths (`hl.dsp.<path>`) and what they do.
const ACTIONS: [(&str, &str); 40] = [
    ("exec_cmd", "Run"),
    ("exec_raw", "Run"),
    ("exit", "Exit Hyprland"),
    ("pass", "Pass key to window"),
    ("focus", "Focus"),
    ("layout", "Layout"),
    ("submap", "Submap"),
    ("dpms", "Screens on/off"),
    ("global", "Global shortcut"),
    ("send_shortcut", "Send shortcut"),
    ("send_key_state", "Send key"),
    ("force_idle", "Force idle"),
    ("window.close", "Close window"),
    ("window.kill", "Kill window"),
    ("window.float", "Floating"),
    ("window.fullscreen", "Fullscreen"),
    ("window.fullscreen_state", "Fullscreen state"),
    ("window.move", "Move window"),
    ("window.resize", "Resize window"),
    ("window.drag", "Drag window (mouse)"),
    ("window.cycle_next", "Cycle windows"),
    ("window.pin", "Pin window"),
    ("window.pseudo", "Pseudo-tile"),
    ("window.center", "Center window"),
    ("window.swap", "Swap windows"),
    ("window.bring_to_top", "Bring to top"),
    ("window.alter_zorder", "Z-order"),
    ("window.signal", "Signal window"),
    ("window.tag", "Tag window"),
    ("window.toggle_swallow", "Toggle swallow"),
    ("workspace.toggle_special", "Toggle special workspace"),
    ("workspace.move", "Move workspace"),
    ("workspace.rename", "Rename workspace"),
    ("workspace.swap_monitors", "Swap monitor workspaces"),
    ("group.toggle", "Toggle group"),
    ("group.next", "Next in group"),
    ("group.prev", "Previous in group"),
    ("group.lock", "Lock group"),
    ("cursor.move", "Move cursor"),
    ("cursor.move_to_corner", "Cursor to corner"),
];

const DIRECTIONS: [&str; 4] = ["left", "right", "up", "down"];
/// The same as Hyprland counts them since 0.57.
const DIRECTIONS_CLOCKWISE: [&str; 4] = ["up", "right", "down", "left"];

/// One row of the list: one of Hyprland's binds, or one of Luminescent's own hotkeys.
#[derive(Debug, Clone)]
pub struct Bind {
    /// "SUPER + SHIFT + 1"
    pub keys: String,
    pub mods: Vec<String>,
    /// Hyprland's key name ("code:10", "Q").
    pub key: String,
    /// "Open BROWSER", "Close window"
    pub action: String,
    /// "zen-browser", "left"
    pub detail: String,
    /// "hyprland" or "luminescent".
    pub origin: &'static str,
    /// Luminescent's: the module that owns it.
    pub owner: String,
    pub file: PathBuf,
    pub line: usize,
    pub call: Option<Call>,
    pub flags: Vec<&'static str>,
    pub release: bool,
    pub conflict: bool,
    /// Luminescent's: its combo as Luminescent writes it ("ctrl+alt+k").
    pub combo: String,
}

impl Bind {
    pub fn editable(&self) -> bool {
        self.call.as_ref().is_some_and(|c| !c.in_loop)
    }

    /// What makes two binds clash: the same modifiers, key and press or release.
    pub fn combo_id(&self) -> (Vec<String>, String, bool) {
        let mut mods = self.mods.clone();
        mods.sort();
        // "code:10" and "1" are one key
        let code = self.key.strip_prefix("code:").and_then(|n| n.parse().ok());
        let key = code.and_then(keysym_of_code).unwrap_or(&self.key);
        (mods, key.to_lowercase(), self.release)
    }
}

/// One of Luminescent's hotkeys, with the Hyprland key strings it becomes (`hotkeys::to_hyprland`).
#[derive(Debug, Clone)]
pub struct OwnBind {
    pub combo: String,
    pub owner: String,
    pub label: String,
    pub keys: Vec<String>,
}

pub fn key_label(key: &str) -> String {
    if let Some((_, label)) = MOUSE.iter().find(|(k, _)| *k == key) {
        return (*label).to_owned();
    }
    if let Some(code) = key.strip_prefix("code:").and_then(|n| n.parse::<u32>().ok())
        && key[5..].bytes().all(|b| b.is_ascii_digit())
        && let Some((_, label)) = KEYCODES.iter().find(|(c, _)| *c == code)
    {
        return (*label).to_owned();
    }
    key.to_owned()
}

/// The key's name for the key codes that mean the same key on every layout people bind them on.
pub fn keysym_of_code(code: i64) -> Option<&'static str> {
    Some(match code {
        10 => "1",
        11 => "2",
        12 => "3",
        13 => "4",
        14 => "5",
        15 => "6",
        16 => "7",
        17 => "8",
        18 => "9",
        19 => "0",
        20 => "minus",
        21 => "equal",
        63 => "KP_Multiply",
        82 => "KP_Subtract",
        86 => "KP_Add",
        104 => "KP_Enter",
        106 => "KP_Divide",
        _ => return None,
    })
}

pub fn mods_of(mask: i64) -> Vec<String> {
    MOD_BITS.iter().filter(|(bit, _)| mask & bit != 0).map(|(_, name)| (*name).to_owned()).collect()
}

/// (modifiers, key or `None` for "worked out at run time") of a call's first argument.
pub fn static_keys(call: &Call, iteration: usize) -> Option<(BTreeSet<String>, Option<String>)> {
    let first = call.args.first()?;
    let text = call.keys_text(iteration).unwrap_or_else(|| {
        let (parts, _) = evaluate(first, &call.local_vars);
        parts.iter().map(|p| p.as_deref().unwrap_or("\0")).collect()
    });
    let mut mods = BTreeSet::new();
    let mut key = None;
    for word in text.split('+').map(str::trim).filter(|w| !w.is_empty()) {
        if let Some(name) = mod_name(&word.to_uppercase()) {
            mods.insert(name.to_owned());
        } else if word.contains('\0') {
            key = None;
        } else {
            key = Some(word.to_owned());
        }
    }
    Some((mods, key))
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => if *b { "True" } else { "False" }.to_owned(),
        _ => String::new(),
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
        _ => false,
    }
}

fn modmask(b: &Value) -> i64 {
    b.get("modmask").and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))).unwrap_or(0)
}

fn matches(call: &Call, b: &Value) -> bool {
    let Some((mods, key)) = static_keys(call, call.count) else { return false };
    let have: BTreeSet<String> = mods_of(modmask(b)).into_iter().collect();
    if have != mods {
        return false;
    }
    let runtime_key = text_of(b.get("key"));
    // Hyprland's JSON has no key for code:N binds; the config does
    key.is_none_or(|k| runtime_key.is_empty() || k.to_lowercase() == runtime_key.to_lowercase())
}

/// `("window.close", tokens of its arguments)` for `hl.dsp.window.close(...)`, `("function", ...)` for a
/// function, `("name:f", ...)` for a function passed by name.
pub fn dispatcher(call: &Call) -> (String, Vec<Tok>) {
    let a = call.args.get(1).cloned().unwrap_or_default();
    if a.first().is_some_and(|t| t.is_name("function")) {
        return ("function".into(), a);
    }
    if a.len() >= 4 && a[0].text == "hl" && a[2].text == "dsp" {
        let mut path = Vec::new();
        let mut j = 4;
        while j < a.len() && a[j].kind == Kind::Name {
            path.push(a[j].text.clone());
            if a.get(j + 1).is_some_and(|t| t.text == ".") {
                j += 2;
                continue;
            }
            j += 1;
            break;
        }
        let inner = if j < a.len() && a[j].text == "(" && a.len() > j + 1 {
            a[j + 1..a.len() - 1].to_vec()
        } else {
            Vec::new()
        };
        return (path.join("."), inner);
    }
    if a.len() == 1 && a[0].kind == Kind::Name {
        return (format!("name:{}", a[0].text), a);
    }
    (String::new(), a)
}

/// `{ direction = "left" }` as "left"; values a loop works out come from what Hyprland stored.
fn table_text(
    toks: &[Tok],
    variables: &std::collections::BTreeMap<String, String>,
    runtime: &[Lua],
) -> String {
    let toks = if toks.first().is_some_and(|t| t.text == "{") {
        &toks[1..toks.len().saturating_sub(1).max(1)]
    } else {
        toks
    };
    let mut items: Vec<Vec<Tok>> = Vec::new();
    let mut cur = Vec::new();
    let mut depth = 0i32;
    let comma = Tok::op(",");
    for t in toks.iter().chain([&comma]) {
        if t.opens() {
            depth += 1;
        } else if t.closes() {
            depth -= 1;
        }
        if depth == 0 && t.is_op(",") {
            if !cur.is_empty() {
                items.push(std::mem::take(&mut cur));
            }
        } else {
            cur.push(t.clone());
        }
    }
    let mut strings = runtime.iter().filter_map(|v| match v {
        Lua::Str(s) => Some(s.clone()),
        _ => None,
    });
    let mut shown = Vec::new();
    for item in items {
        let name = if item.len() > 2 && item[1].text == "=" { item[0].text.clone() } else { String::new() };
        let expr = if name.is_empty() { &item[..] } else { &item[2..] };
        let mut value = join(&evaluate(expr, variables).0)
            .unwrap_or_else(|| strings.next().unwrap_or_else(|| "…".into()));
        if name == "action" && value == "toggle" {
            continue;
        }
        if value.is_empty() {
            value = "(not set)".into();
        }
        shown.push(if matches!(name.as_str(), "direction" | "mode" | "") {
            value
        } else {
            format!("{name} {value}")
        });
    }
    shown.join(", ")
}

/// Python's `str.capitalize()`.
fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect(),
        None => String::new(),
    }
}

/// Python's `str.isupper()`: it has letters and none of them is lower case.
fn is_upper(s: &str) -> bool {
    s.chars().any(char::is_alphabetic) && !s.chars().any(char::is_lowercase)
}

static LAUNCHER_PREFIX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(uwsm app --|uwsm-app --|app2unit --)\s*").expect("a valid pattern"));
static FUNCTION_HEAD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^function\s*\([^)]*\)\s*").expect("a valid pattern"));
static FUNCTION_END: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*end$").expect("a valid pattern"));

/// The values Hyprland's Lua registry holds for a bind (what the dumped upvalues were).
fn lua_values(b: &Value) -> Vec<Lua> {
    let values = b.get("lua").and_then(|l| l.get("values")).and_then(Value::as_array);
    values
        .map(|vs| {
            vs.iter()
                .map(|v| match v {
                    Value::String(s) => Lua::Str(s.clone()),
                    Value::Number(n) => Lua::Num(n.as_f64().unwrap_or(0.0)),
                    Value::Bool(b) => Lua::Bool(*b),
                    _ => Lua::Nil,
                })
                .collect()
        })
        .unwrap_or_default()
}

/// (action, detail) for one bind.
pub fn describe(call: Option<&Call>, b: &Value) -> (String, String) {
    let lua = b.get("lua").filter(|l| l.is_object());
    let values = lua_values(b);
    let dispatcher_name = b.get("dispatcher").and_then(Value::as_str);
    if let Some(d) = dispatcher_name.filter(|_| !is_lua(b)) {
        // a hyprlang config: already readable
        let action = if d == "exec" { "Run".to_owned() } else { capitalize(&d.replace('_', " ")) };
        return (action, text_of(b.get("arg")));
    }
    let Some(call) = call else {
        if lua.and_then(|l| l.get("kind")).and_then(Value::as_str) == Some("L") {
            let source = lua.and_then(|l| l.get("source")).and_then(Value::as_str).unwrap_or("");
            let base =
                Path::new(source).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let line = lua.and_then(|l| l.get("line")).and_then(Value::as_i64).unwrap_or(0);
            return ("Lua function".into(), format!("{base}:{line}"));
        }
        return from_registry(b, &values);
    };
    let (kind, inner) = dispatcher(call);
    if kind.is_empty() && lua_dispatcher(b).is_some() {
        // the config hands the dispatcher through a function of its own: `ui(hl.dsp.exec_cmd(...), "menu")`
        return from_registry(b, &values);
    }
    if kind == "function" {
        let body = FUNCTION_HEAD.replace(call.arg_text(1), "").into_owned();
        let body = FUNCTION_END.replace(&body, "").into_owned();
        let flat = body.split_whitespace().collect::<Vec<_>>().join(" ");
        return ("Lua".into(), flat.chars().take(120).collect());
    }
    if let Some(name) = kind.strip_prefix("name:") {
        return ("Lua".into(), format!("{name}()"));
    }
    if kind == "exec_cmd" || kind == "exec_raw" {
        let (parts, names) = evaluate(&inner, &call.local_vars);
        let command = values.iter().find_map(|v| if let Lua::Str(s) = v { Some(s.clone()) } else { None });
        let command = command.unwrap_or_else(|| match (inner.first(), inner.last()) {
            (Some(first), Some(last)) => {
                join(&parts).unwrap_or_else(|| call.src[first.start..last.end].to_owned())
            }
            _ => String::new(),
        });
        let shown = LAUNCHER_PREFIX.replace(&command, "").into_owned();
        let caps: Vec<&String> = names
            .iter()
            .filter(|n| is_upper(n) && n.chars().count() > 1 && call.local_vars.contains_key(*n))
            .collect();
        if let Some(last) = caps.last() {
            return (format!("Open {last}"), shown);
        }
        let prefix = names.iter().find(|n| !is_upper(n));
        if let Some(prefix) = prefix
            && prefix.to_lowercase().contains("noct")
            && let Some(rest) = shown.strip_prefix("noctalia msg ")
        {
            return ("Noctalia".into(), rest.to_owned());
        }
        return ("Run".into(), shown);
    }
    let label = match ACTIONS.iter().find(|(path, _)| *path == kind) {
        Some((_, label)) => (*label).to_owned(),
        None if kind.is_empty() => "Lua bind".to_owned(),
        None => capitalize(&kind.replace(['.', '_'], " ")),
    };
    let mut detail = table_text(&inner, &call.local_vars, &values);
    detail = match detail.as_str() {
        "u" => "up".into(),
        "d" => "down".into(),
        "l" => "left".into(),
        "r" => "right".into(),
        _ => detail,
    };
    detail = detail.replace("follow false", "don't follow");
    if kind == "window.fullscreen" {
        detail = match detail.as_str() {
            "1" => "maximise".into(),
            "0" | "" => "fullscreen".into(),
            _ => detail,
        };
    }
    if kind == "focus"
        && detail.is_empty()
        && let Some(Lua::Num(n)) = values.first()
    {
        #[allow(clippy::cast_possible_truncation)]
        let n = n.trunc() as i64;
        detail = usize::try_from(n).ok().and_then(|i| DIRECTIONS.get(i)).map_or("", |d| d).to_owned();
    }
    (label, detail)
}

/// (action, detail) from what Hyprland itself knows, for a bind whose line in the config says too little.
fn from_registry(b: &Value, values: &[Lua]) -> (String, String) {
    let strings: Vec<&str> =
        values.iter().filter_map(|v| if let Lua::Str(s) = v { Some(s.as_str()) } else { None }).collect();
    let Some(name) = lua_dispatcher(b) else { return ("Lua bind".into(), strings.join(" ")) };
    if name == "exec_cmd" || name == "exec_raw" {
        let command = strings.first().copied().unwrap_or("");
        return ("Run".into(), LAUNCHER_PREFIX.replace(command, "").into_owned());
    }
    let known = ACTIONS.iter().find(|(path, _)| path.rsplit('.').next() == Some(name));
    let label = known.map_or_else(|| capitalize(&name.replace('_', " ")), |(_, label)| (*label).to_owned());
    let mut detail = strings.join(" ");
    if detail.is_empty()
        && matches!(name, "focus" | "move" | "swap")
        && let Some(Lua::Num(n)) = values.first()
    {
        detail = DIRECTIONS_CLOCKWISE.get(*n as usize).map_or("", |d| d).to_owned();
    }
    (label, detail)
}

fn flags(b: &Value) -> Vec<&'static str> {
    let names = [
        ("repeat", "repeats"),
        ("locked", "locked"),
        ("release", "on release"),
        ("non_consuming", "passes keys"),
        ("longPress", "long press"),
        ("mouse", "mouse"),
    ];
    names.iter().filter(|(k, _)| truthy(b.get(*k))).map(|(_, label)| *label).collect()
}

/// The owner of the workspace sets' binds in the list.
pub const WORKSPACES_OWNER: &str = "workspaces";

/// Every bind: Hyprland's (`runtime`, from `hyprctl -j binds` with the Lua registry's values) matched to the
/// config in `dir`, then Luminescent's own.
pub fn load(dir: &Path, runtime: &[Value], own: &[OwnBind]) -> Vec<Bind> {
    let files = parse_config(dir);
    let mut calls: Vec<Call> = files.into_iter().flat_map(|f| f.calls).collect();
    let mut rows: Vec<Bind> = Vec::new();
    let mut next = 0;
    for b in runtime {
        if b.get("description").and_then(Value::as_str) == Some(BIND_DESC) {
            continue; // listed from Luminescent's own list below
        }
        let mods = mods_of(modmask(b));
        let keycode = b.get("keycode").and_then(Value::as_i64).unwrap_or(0);
        let mut key = text_of(b.get("key"));
        if key.is_empty() && keycode != 0 {
            key = format!("code:{keycode}");
        }
        let mut found: Option<usize> = None;
        if is_lua(b) {
            let lua = b.get("lua");
            let kind = lua.and_then(|l| l.get("kind")).and_then(Value::as_str);
            let source = lua.and_then(|l| l.get("source")).and_then(Value::as_str).unwrap_or("");
            if kind == Some("L") && !source.is_empty() {
                // a Lua function knows its own file and line
                let line = lua.and_then(|l| l.get("line")).and_then(Value::as_u64).unwrap_or(0) as usize;
                found = calls
                    .iter()
                    .position(|c| c.file == Path::new(source) && c.line <= line && line <= c.end_line);
            }
            if found.is_none() {
                // binds are made in config order: try the current call, then the next few
                let end = calls.len().min(next + 6);
                if let Some(j) = (next..end).find(|&j| matches(&calls[j], b)) {
                    found = Some(j);
                    next = if calls[j].in_loop { j } else { j + 1 };
                }
            }
            if let Some(j) = found {
                let call = &mut calls[j];
                if key.is_empty()
                    && let Some((_, Some(k))) = static_keys(call, call.count)
                {
                    key = k;
                }
                call.count += 1;
            }
        }
        let call = found.map(|j| calls[j].clone());
        let of_sets = b.get("description").and_then(Value::as_str) == Some(WORKSPACES_DESC);
        let (action, detail) = if of_sets {
            ("Workspace sets".to_owned(), "System Settings, Workspaces".to_owned())
        } else {
            describe(call.as_ref(), b)
        };
        let mut keys = mods.clone();
        keys.push(key_label(&key));
        let (mut file, mut line) = call.as_ref().map_or((PathBuf::new(), 0), |c| (c.file.clone(), c.line));
        if file.as_os_str().is_empty() && !is_lua(b) {
            (file, line) = find_conf_line(dir, &key, &mods, &text_of(b.get("arg")));
        }
        rows.push(Bind {
            keys: keys.join(" + "),
            mods,
            key,
            action,
            detail,
            origin: if of_sets { "luminescent" } else { "hyprland" },
            owner: if of_sets { WORKSPACES_OWNER.to_owned() } else { String::new() },
            file,
            line,
            call,
            flags: flags(b),
            release: truthy(b.get("release")),
            conflict: false,
            combo: String::new(),
        });
    }
    for own in own {
        for keys in &own.keys {
            let parts: Vec<&str> = keys.split('+').map(str::trim).collect();
            let Some((last, mod_parts)) = parts.split_last() else { continue };
            let mods: Vec<String> = mod_parts
                .iter()
                .map(|p| {
                    let upper = p.to_uppercase();
                    mod_name(&upper).map_or(upper.clone(), str::to_owned)
                })
                .collect();
            let mut shown = mods.clone();
            shown.push(key_label(last));
            rows.push(Bind {
                keys: shown.join(" + "),
                mods,
                key: (*last).to_owned(),
                action: own.label.clone(),
                detail: String::new(),
                origin: "luminescent",
                owner: own.owner.clone(),
                file: PathBuf::new(),
                line: 0,
                call: None,
                flags: Vec::new(),
                release: matches!(own.combo.as_str(), "alt" | "ctrl" | "shift" | "windows"),
                conflict: false,
                combo: own.combo.clone(),
            });
        }
    }
    let mut groups: HashMap<(Vec<String>, String, bool), Vec<usize>> = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        groups.entry(row.combo_id()).or_default().push(i);
    }
    for group in groups.values().filter(|g| g.len() > 1) {
        for &i in group {
            rows[i].conflict = true;
        }
    }
    rows
}

/// Whether `key` stands on its own in `line` (no letter, digit or `_` right before or after), any case.
fn has_word(line: &str, key: &str) -> bool {
    if key.is_empty() {
        return true;
    }
    let lower = line.to_lowercase();
    let key = key.to_lowercase();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut from = 0;
    while let Some(at) = lower[from..].find(&key) {
        let start = from + at;
        let end = start + key.len();
        if !word(lower[..start].chars().next_back()) && !word(lower[end..].chars().next()) {
            return true;
        }
        from = start + lower[start..].chars().next().map_or(1, char::len_utf8);
    }
    false
}

/// For hyprlang configs: the `bind... =` line that fits best, as (file, line).
pub fn find_conf_line(dir: &Path, key: &str, mods: &[String], arg: &str) -> (PathBuf, usize) {
    let mut best = (PathBuf::new(), 0);
    let mut best_score = 0;
    let mut files = Vec::new();
    walk_conf(dir, &mut files);
    for path in files {
        let Ok(bytes) = fs::read(&path) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        for (i, line) in lum_core::history::splitlines(&text).into_iter().enumerate() {
            let s = line.trim();
            if !s.starts_with("bind") || !has_word(s, key) {
                continue;
            }
            let lower = s.to_lowercase();
            let mut score = 1 + mods.iter().filter(|m| lower.contains(&m.to_lowercase())).count();
            if !arg.is_empty() && s.contains(arg) {
                score += 3;
            }
            if score > best_score {
                best = (path.clone(), i + 1);
                best_score = score;
            }
        }
    }
    best
}

fn walk_conf(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    let (folders, files): (Vec<PathBuf>, Vec<PathBuf>) = entries.into_iter().partition(|p| p.is_dir());
    out.extend(files.into_iter().filter(|p| p.extension().is_some_and(|e| e == "conf")));
    for folder in folders {
        walk_conf(&folder, out);
    }
}

/// The command an exec bind runs (`kitty`), `Some("")` for any other kind of bind, `None` if it can't be read.
pub fn runs_command(bind: &Bind) -> Option<String> {
    let call = bind.call.as_ref().filter(|c| c.args.len() >= 2)?;
    let (kind, inner) = dispatcher(call);
    if kind != "exec_cmd" && kind != "exec_raw" {
        return Some(String::new());
    }
    join(&evaluate(&inner, &call.local_vars).0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Hyprland 0.57 names the dispatcher instead of saying "__lua"; the list then showed its registry number.
    #[test]
    fn binds_that_name_their_dispatcher_are_readable() {
        let bind = |name: &str, values: Value| {
            json!({"dispatcher": format!("HL.Dispatcher({name})"), "arg": "7",
                "lua": {"kind": "C", "values": values}})
        };
        let shown = |name: &str, values: Value| describe(None, &bind(name, values));
        assert_eq!(shown("exec_cmd", json!(["uwsm app -- kitty", null])), ("Run".into(), "kitty".into()));
        assert_eq!(shown("close", json!([null])), ("Close window".into(), String::new()));
        assert_eq!(shown("focus", json!([3.0])), ("Focus".into(), "left".into()));
        assert_eq!(
            shown("global", json!(["caelestia:launcher"])),
            ("Global shortcut".into(), "caelestia:launcher".into())
        );
        let function = json!({"dispatcher": "function: 0x562506460fd0", "arg": "119",
            "lua": {"kind": "L", "source": "/x/binds.lua", "line": 87}});
        assert_eq!(describe(None, &function), ("Lua function".into(), "binds.lua:87".into()));
    }
}
