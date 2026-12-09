//! What a theme says about the terminal, and the colour files made from it (`core/terminal.py`): the scheme,
//! the command-line colours for kitty, alacritty and foot, the escape codes for open terminals, kitty's
//! `luminescent-theme.conf` and the Windows Terminal fragment. Nothing here touches a file.

use lum_theme::colour::mix;
use lum_theme::{Palette, Role};
use serde_json::{Map, Value, json};

pub const APP_NAME: &str = "Luminescent";

pub const NAMES: [&str; 23] = [
    "background",
    "foreground",
    "cursorColor",
    "selectionBackground",
    "black",
    "brightBlack",
    "red",
    "brightRed",
    "green",
    "brightGreen",
    "yellow",
    "brightYellow",
    "blue",
    "brightBlue",
    "purple",
    "brightPurple",
    "cyan",
    "brightCyan",
    "white",
    "brightWhite",
    "colour16",
    "colour17",
    "colour18",
];

pub const LOGO_POSITIONS: [&str; 4] = ["auto", "left", "top", "right"];
pub const NARROW: [&str; 3] = ["hide", "top", "text"];

/// The info lines Luminescent's own info box can show: (fastfetch module, label).
pub const INFO_MODULES: [(&str, &str); 17] = [
    ("os", "distro"),
    ("kernel", "kernel"),
    ("uptime", "uptime"),
    ("shell", "shell"),
    ("packages", "pkgs"),
    ("memory", "memory"),
    ("cpu", "cpu"),
    ("gpu", "gpu"),
    ("wm", "wm"),
    ("terminal", "terminal"),
    ("disk", "disk"),
    ("battery", "battery"),
    ("host", "host"),
    ("title", "user"),
    ("localip", "ip"),
    ("datetime", "time"),
    ("colors", ""),
];
pub const DEFAULT_INFO: [&str; 6] = ["os", "kernel", "uptime", "shell", "packages", "memory"];

/// Colour slots a line or the start-up text can use: the 16 terminal colours and Caelestia's extra three.
pub const SLOTS: [(&str, &str); 20] = [
    ("colour16", "38;5;16"),
    ("colour17", "38;5;17"),
    ("colour18", "38;5;18"),
    ("foreground", "39"),
    ("black", "30"),
    ("red", "31"),
    ("green", "32"),
    ("yellow", "33"),
    ("blue", "34"),
    ("purple", "35"),
    ("cyan", "36"),
    ("white", "37"),
    ("brightBlack", "90"),
    ("brightRed", "91"),
    ("brightGreen", "92"),
    ("brightYellow", "93"),
    ("brightBlue", "94"),
    ("brightPurple", "95"),
    ("brightCyan", "96"),
    ("brightWhite", "97"),
];

pub fn slot(name: &str) -> &'static str {
    SLOTS.iter().find(|(n, _)| *n == name).map_or("38;5;16", |(_, code)| code)
}

fn is_slot(name: &str) -> bool {
    SLOTS.iter().any(|(n, _)| *n == name)
}

const ANSI: [&str; 8] = ["black", "red", "green", "yellow", "blue", "purple", "cyan", "white"];

fn bright(name: &str) -> String {
    let mut chars = name.chars();
    let first = chars.next().map(|c| c.to_uppercase().collect::<String>()).unwrap_or_default();
    format!("bright{first}{}", chars.as_str())
}

/// Python's `int(v)` for what a theme file can hold, or `default` when it is not a number.
fn num(v: Option<&Value>, lo: i64, hi: i64, default: i64) -> i64 {
    let n = match v {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f.trunc() as i64)),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok(),
        Some(Value::Bool(b)) => Some(i64::from(*b)),
        _ => None,
    };
    n.map_or(default, |n| n.clamp(lo, hi))
}

/// Python's `str(v or "")`.
fn text_of(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) | Some(Value::Bool(false)) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

fn clip(text: String, chars: usize) -> String {
    text.chars().take(chars).collect()
}

/// The cleaned `terminal` key of a theme (`terminal.set_theme`): only what the terminal pages know, with every
/// number kept in range.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerminalTheme(pub Map<String, Value>);

impl TerminalTheme {
    pub fn clean(d: Option<&Value>) -> TerminalTheme {
        let empty = Map::new();
        let d = d.and_then(Value::as_object).unwrap_or(&empty);
        let mut out = Map::new();
        let colours: Map<String, Value> = d
            .get("colours")
            .and_then(Value::as_object)
            .map(|c| {
                c.iter()
                    .filter(|(k, v)| {
                        NAMES.contains(&k.as_str()) && v.as_str().is_some_and(|s| s.starts_with('#'))
                    })
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .unwrap_or_default();
        if !colours.is_empty() {
            out.insert("colours".into(), Value::Object(colours));
        }
        if let Some(Value::Number(n)) = d.get("opacity") {
            out.insert("opacity".into(), json!(n.as_f64().unwrap_or(1.0).clamp(0.1, 1.0)));
        }
        if let Some(logo) = d.get("logo").and_then(Value::as_str).map(str::trim).filter(|l| !l.is_empty()) {
            out.insert("logo".into(), json!(logo));
            out.insert("logo_width".into(), json!(num(d.get("logo_width"), 4, 200, 30)));
            out.insert("logo_height".into(), json!(num(d.get("logo_height"), 0, 100, 0)));
            out.insert("logo_padding".into(), json!(num(d.get("logo_padding"), 0, 20, 2)));
            out.insert("logo_padding_top".into(), json!(num(d.get("logo_padding_top"), 0, 20, 0)));
            let position =
                d.get("logo_position").and_then(Value::as_str).filter(|p| LOGO_POSITIONS.contains(p));
            out.insert("logo_position".into(), json!(position.unwrap_or("left")));
        }
        if let Some(n) = d.get("narrow").and_then(Value::as_object) {
            let then = n.get("then").and_then(Value::as_str).filter(|t| NARROW.contains(t)).unwrap_or("hide");
            out.insert("narrow".into(), json!({"below": num(n.get("below"), 20, 300, 90), "then": then}));
        }
        if let Some(g) =
            d.get("greeting").and_then(Value::as_object).filter(|g| lum_theme::theme::truthy(g.get("on")))
        {
            out.insert("greeting".into(), clean_greeting(g));
        }
        TerminalTheme(out)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.0.get(key)
    }

    pub fn greeting(&self) -> Option<&Map<String, Value>> {
        self.0.get("greeting").and_then(Value::as_object)
    }

    pub fn opacity(&self) -> Option<f64> {
        self.0.get("opacity").and_then(Value::as_f64)
    }

    pub fn logo_width(&self) -> i64 {
        self.0.get("logo_width").and_then(Value::as_i64).unwrap_or(30)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

fn clean_greeting(g: &Map<String, Value>) -> Value {
    let info = g
        .get("info")
        .and_then(Value::as_str)
        .filter(|i| ["own", "luminescent", "none"].contains(i))
        .unwrap_or("own");
    let slot_of =
        |v: Option<&Value>| v.and_then(Value::as_str).filter(|s| is_slot(s)).unwrap_or("colour16").to_owned();
    let mut lines: Vec<Value> = Vec::new();
    for ln in g.get("lines").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() {
        let Some(ln) = ln.as_object() else { continue };
        let kind = ln.get("type").and_then(Value::as_str).unwrap_or_default();
        if INFO_MODULES.iter().any(|(m, _)| *m == kind) {
            lines.push(json!({
                "type": kind,
                "label": clip(text_of(ln.get("label")), 24),
                "colour": slot_of(ln.get("colour")),
            }));
        }
    }
    if lines.is_empty() {
        lines = DEFAULT_INFO
            .iter()
            .map(|t| {
                let label = INFO_MODULES.iter().find(|(m, _)| m == t).map_or("", |(_, l)| l);
                json!({"type": t, "label": label, "colour": "colour16"})
            })
            .collect();
    }
    json!({
        "text": clip(text_of(g.get("text")), 4000),
        "colour": slot_of(g.get("colour")),
        "info": info,
        "style": if g.get("style").and_then(Value::as_str) == Some("plain") { "plain" } else { "box" },
        "lines": lines,
        "args": clip(text_of(g.get("args")), 200),
    })
}

/// The terminal's colours: the theme's palette, with the colours the theme's terminal page changed on top.
#[derive(Debug, Clone, PartialEq)]
pub struct Scheme(pub Map<String, Value>);

impl Scheme {
    pub fn of(palette: &Palette, theme: &TerminalTheme) -> Scheme {
        let mut s = palette_scheme(palette);
        if let Some(own) = theme.get("colours").and_then(Value::as_object) {
            for (k, v) in own {
                s.insert(k.clone(), v.clone());
            }
        }
        Scheme(s)
    }

    pub fn get(&self, key: &str) -> &str {
        self.0.get(key).and_then(Value::as_str).unwrap_or("#000000")
    }

    fn has(&self, key: &str) -> bool {
        self.0.contains_key(key)
    }

    /// The 16 ANSI colours in terminal order.
    pub fn ansi(&self) -> Vec<String> {
        let names = ANSI.iter().map(|n| (*n).to_owned());
        let bright_names = ANSI.iter().map(|n| bright(n));
        names.chain(bright_names).map(|n| self.get(&n).to_owned()).collect()
    }
}

fn palette_scheme(p: &Palette) -> Map<String, Value> {
    let hex = |role: Role| p.get(role).hex();
    let light = p.is_light();
    // readable ANSI colours for the background, tinted slightly towards the accent
    let base: [&str; 6] = if light {
        ["#B42318", "#2E7D32", "#9A6700", "#1F5FBF", "#7A3EB1", "#0F7B8A"]
    } else {
        ["#F07178", "#A6E3A1", "#F9E2AF", "#89B4FA", "#CBA6F7", "#94E2D5"]
    };
    let names = ["red", "green", "yellow", "blue", "purple", "cyan"];
    let mut s = Map::new();
    let put = |s: &mut Map<String, Value>, k: &str, v: String| {
        s.insert(k.to_owned(), Value::String(v));
    };
    put(&mut s, "name", APP_NAME.to_owned());
    put(&mut s, "background", hex(Role::BgBase));
    put(&mut s, "foreground", hex(Role::TextPrimary));
    put(&mut s, "cursorColor", hex(Role::Primary));
    put(&mut s, "selectionBackground", hex(Role::PrimaryMuted));
    put(&mut s, "black", if light { "#1F1D18".to_owned() } else { hex(Role::BgCard) });
    put(&mut s, "white", if light { "#E8E6DF".to_owned() } else { hex(Role::TextSecondary) });
    put(&mut s, "brightBlack", hex(Role::TextMuted));
    put(&mut s, "brightWhite", if light { "#FFFFFF".to_owned() } else { hex(Role::TextPrimary) });
    let primary = hex(Role::Primary);
    for (n, c) in names.iter().zip(base) {
        put(&mut s, n, mix(c, &primary, 0.12));
        put(&mut s, &bright(n), mix(c, if light { "#000000" } else { "#FFFFFF" }, 0.18));
    }
    put(&mut s, "purple", primary.clone());
    // Caelestia's extra three (fish greetings and fastfetch boxes often use them)
    put(&mut s, "colour16", primary);
    put(&mut s, "colour17", hex(Role::PrimaryText));
    let cyan = s["cyan"].as_str().unwrap_or_default().to_owned();
    put(&mut s, "colour18", cyan);
    s
}

/// `-o` options that give a new terminal the theme's colours. kitty, alacritty and foot only.
pub fn colour_args(term: &str, s: &Scheme) -> Vec<String> {
    let cols = s.ansi();
    let pairs: Vec<(String, String)> = match term {
        "kitty" => {
            let mut o = vec![
                ("background".to_owned(), s.get("background").to_owned()),
                ("foreground".to_owned(), s.get("foreground").to_owned()),
                ("cursor".to_owned(), s.get("cursorColor").to_owned()),
                ("selection_background".to_owned(), s.get("selectionBackground").to_owned()),
            ];
            o.extend(cols.iter().enumerate().map(|(i, c)| (format!("color{i}"), c.clone())));
            o
        }
        "alacritty" => {
            let mut o = vec![
                ("colors.primary.background".to_owned(), s.get("background").to_owned()),
                ("colors.primary.foreground".to_owned(), s.get("foreground").to_owned()),
                ("colors.cursor.cursor".to_owned(), s.get("cursorColor").to_owned()),
                ("colors.selection.background".to_owned(), s.get("selectionBackground").to_owned()),
            ];
            let names = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
            for (i, n) in names.iter().enumerate() {
                o.push((format!("colors.normal.{n}"), cols[i].clone()));
                o.push((format!("colors.bright.{n}"), cols[i + 8].clone()));
            }
            o.into_iter().map(|(k, v)| (k, format!("\"{v}\""))).collect()
        }
        "foot" => {
            let mut o = vec![
                ("colors.background".to_owned(), s.get("background").to_owned()),
                ("colors.foreground".to_owned(), s.get("foreground").to_owned()),
            ];
            o.extend(cols[..8].iter().enumerate().map(|(i, c)| (format!("colors.regular{i}"), c.clone())));
            o.extend(cols[8..].iter().enumerate().map(|(i, c)| (format!("colors.bright{i}"), c.clone())));
            o.into_iter().map(|(k, v)| (k, v.trim_start_matches('#').to_owned())).collect()
        }
        _ => return Vec::new(),
    };
    pairs.into_iter().flat_map(|(k, v)| ["-o".to_owned(), format!("{k}={v}")]).collect()
}

fn osc(colour: &str, idx: &[u32]) -> String {
    let h = colour.trim_start_matches('#');
    let list: Vec<String> = idx.iter().map(u32::to_string).collect();
    format!("\x1b]{};rgb:{}/{}/{}\x1b\\", list.join(";"), &h[0..2], &h[2..4], &h[4..6])
}

/// The escape codes that give a running terminal these colours.
pub fn sequences(s: &Scheme) -> String {
    let mut out = osc(s.get("foreground"), &[10])
        + &osc(s.get("background"), &[11])
        + &osc(s.get("cursorColor"), &[12])
        + &osc(s.get("selectionBackground"), &[17]);
    for (i, c) in s.ansi().iter().enumerate() {
        out += &osc(c, &[4, i as u32]);
    }
    for (i, key) in [(16, "colour16"), (17, "colour17"), (18, "colour18")] {
        if s.has(key) {
            out += &osc(s.get(key), &[4, i]);
        }
    }
    out
}

/// kitty's `luminescent-theme.conf`.
pub fn kitty_theme(s: &Scheme, palette: &Palette, theme: &TerminalTheme) -> String {
    let mut lines = vec![
        format!("# {APP_NAME} theme colours, rewritten whenever the theme changes. Do not edit."),
        format!("background {}", s.get("background")),
        format!("foreground {}", s.get("foreground")),
        format!("cursor {}", s.get("cursorColor")),
        format!("selection_background {}", s.get("selectionBackground")),
        format!("selection_foreground {}", s.get("foreground")),
        format!("active_border_color {}", palette.get(Role::Primary).hex()),
        format!("inactive_border_color {}", palette.get(Role::Border).hex()),
        format!("url_color {}", palette.get(Role::PrimaryText).hex()),
    ];
    lines.extend(s.ansi().iter().enumerate().map(|(i, c)| format!("color{i} {c}")));
    if let Some(opacity) = theme.opacity() {
        // kitty can only change it on a reload when this was on when it started
        lines.push("dynamic_background_opacity yes".to_owned());
        lines.push(format!("background_opacity {opacity:.2}"));
    }
    lines.join("\n") + "\n"
}

/// The profiles Windows Terminal makes itself: Windows PowerShell, Command Prompt, PowerShell 7.
const DEFAULT_PROFILES: [&str; 3] = [
    "{61c54bbd-c2c6-5271-96e7-009a87ff44bf}",
    "{0caa0dad-35be-5f56-a8ff-afceeeaa6101}",
    "{574e775e-4f2a-5b96-ac1e-a2962a402336}",
];

/// The Windows Terminal fragment: a "Luminescent" PowerShell profile and the scheme, and with `own` the
/// built-in profiles use the scheme too. A fragment is merged in at start-up, so the user's `settings.json` is
/// never edited.
pub fn fragment(s: &Scheme, own: bool, icon: Option<&str>) -> Value {
    let mut profile = json!({
        "name": APP_NAME,
        "commandline": "powershell.exe -NoLogo",
        "colorScheme": APP_NAME,
        "startingDirectory": "%USERPROFILE%",
    });
    if let Some(icon) = icon {
        profile["icon"] = json!(icon);
    }
    let mut profiles = vec![profile];
    if own {
        profiles.extend(DEFAULT_PROFILES.iter().map(|g| json!({"updates": g, "colorScheme": APP_NAME})));
    }
    json!({"profiles": profiles, "schemes": [Value::Object(s.0.clone())]})
}
