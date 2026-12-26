//! Hyprland's options, the cursor and gsettings (GNOME, and GTK apps everywhere), with `core/syscontrol.py`'s
//! labels, ranges and help.

use std::time::Duration;

use super::{Desk, output, program, run_err};
use crate::tweaks::{Kind, Tweak, Val};

enum K {
    Bool,
    Int(i64, i64, i64),
    Float(f64, f64, f64),
    Choice(&'static [(&'static str, &'static str)]),
    Number(&'static [(i64, &'static str)]),
    Text,
}

const FOLLOW: &[(i64, &str)] = &[
    (0, "Click to focus"),
    (1, "Focus follows the mouse"),
    (2, "Follows the mouse, keyboard stays"),
    (3, "Keyboard follows, the mouse doesn't"),
];
const VRR: &[(i64, &str)] =
    &[(0, "Off"), (1, "Always on"), (2, "Fullscreen only"), (3, "Fullscreen games only")];

/// (group, option path, label, kind, help, suffix), in Python's order.
const HYPR_OPTIONS: &[(&str, &str, &str, K, &str, &str)] = &[
    (
        "mouse",
        "input:sensitivity",
        "Pointer speed",
        K::Float(-1.0, 1.0, 0.05),
        "-1 slowest, 0 as the mouse reports it, 1 fastest.",
        "",
    ),
    (
        "mouse",
        "input:accel_profile",
        "Acceleration",
        K::Choice(&[
            ("", "Default (libinput's)"),
            ("flat", "Off: the same speed however fast you move"),
            ("adaptive", "On: faster when you move quickly"),
        ]),
        "Gamers usually want it off.",
        "",
    ),
    ("mouse", "input:natural_scroll", "Natural scrolling (content follows your finger)", K::Bool, "", ""),
    ("mouse", "input:left_handed", "Left-handed (swap the buttons)", K::Bool, "", ""),
    ("mouse", "input:scroll_factor", "Scroll speed", K::Float(0.1, 5.0, 0.1), "", "×"),
    ("mouse", "input:follow_mouse", "Focus", K::Number(FOLLOW), "", ""),
    (
        "mouse",
        "cursor:inactive_timeout",
        "Hide the cursor after (0 never)",
        K::Float(0.0, 60.0, 1.0),
        "",
        " s",
    ),
    ("mouse", "cursor:hide_on_key_press", "Hide the cursor while typing", K::Bool, "", ""),
    (
        "mouse",
        "cursor:no_warps",
        "Never move the cursor by itself",
        K::Bool,
        "Hyprland moves the cursor to a window when you switch to it with the keyboard.",
        "",
    ),
    ("touchpad", "input:touchpad:natural_scroll", "Natural scrolling", K::Bool, "", ""),
    ("touchpad", "input:touchpad:tap_to_click", "Tap to click", K::Bool, "", ""),
    ("touchpad", "input:touchpad:disable_while_typing", "Off while typing", K::Bool, "", ""),
    (
        "touchpad",
        "input:touchpad:clickfinger_behavior",
        "Two fingers = right click, three = middle",
        K::Bool,
        "Instead of clicking in the corners of the pad.",
        "",
    ),
    ("touchpad", "input:touchpad:drag_lock", "Drag lock (lift your finger mid-drag)", K::Bool, "", ""),
    ("touchpad", "input:touchpad:scroll_factor", "Scroll speed", K::Float(0.1, 5.0, 0.1), "", "×"),
    (
        "keyboard",
        "input:repeat_rate",
        "Key repeat speed",
        K::Int(1, 100, 1),
        "How many times a second a held key repeats.",
        " /s",
    ),
    ("keyboard", "input:repeat_delay", "Delay before a key repeats", K::Int(100, 2000, 25), "", " ms"),
    ("keyboard", "input:numlock_by_default", "Num Lock on when you log in", K::Bool, "", ""),
    (
        "keyboard",
        "input:kb_layout",
        "Layout (us, gb, de, fr…; several: us,de)",
        K::Text,
        "XKB layout names. A comma between them lets you switch.",
        "",
    ),
    ("keyboard", "input:kb_variant", "Variant (dvorak, colemak, intl…)", K::Text, "", ""),
    (
        "keyboard",
        "input:kb_options",
        "Options (caps:escape, grp:alt_shift_toggle…)",
        K::Text,
        "XKB options, comma separated.",
        "",
    ),
    ("desktop", "general:gaps_in", "Gap between windows", K::Int(0, 60, 1), "", " px"),
    ("desktop", "general:gaps_out", "Gap around the edge of the screen", K::Int(0, 100, 1), "", " px"),
    ("desktop", "general:border_size", "Border thickness", K::Int(0, 20, 1), "", " px"),
    ("desktop", "decoration:rounding", "Rounded corners", K::Int(0, 40, 1), "", " px"),
    (
        "desktop",
        "decoration:active_opacity",
        "Window you're using: opacity",
        K::Float(0.3, 1.0, 0.01),
        "",
        "",
    ),
    ("desktop", "decoration:inactive_opacity", "Other windows: opacity", K::Float(0.3, 1.0, 0.01), "", ""),
    ("desktop", "decoration:dim_inactive", "Dim the windows you're not using", K::Bool, "", ""),
    ("desktop", "decoration:dim_strength", "How much to dim them", K::Float(0.0, 1.0, 0.05), "", ""),
    ("desktop", "decoration:blur:enabled", "Blur behind see-through windows", K::Bool, "", ""),
    ("desktop", "decoration:blur:size", "Blur size", K::Int(1, 20, 1), "", ""),
    ("desktop", "decoration:blur:passes", "Blur passes (smoother, slower)", K::Int(1, 6, 1), "", ""),
    ("desktop", "decoration:shadow:enabled", "Shadows under windows", K::Bool, "", ""),
    ("desktop", "animations:enabled", "Animations", K::Bool, "", ""),
    (
        "desktop",
        "general:layout",
        "Tiling layout",
        K::Choice(&[
            ("dwindle", "Dwindle (split in halves)"),
            ("master", "Master (one big window and a stack)"),
        ]),
        "",
        "",
    ),
    ("desktop", "misc:vrr", "Variable refresh rate (FreeSync / G-Sync)", K::Number(VRR), "", ""),
    ("desktop", "misc:focus_on_activate", "Windows that ask for attention get focus", K::Bool, "", ""),
    ("desktop", "misc:animate_manual_resizes", "Animate resizing with the mouse", K::Bool, "", ""),
    ("desktop", "general:resize_on_border", "Resize windows by dragging their border", K::Bool, "", ""),
    ("desktop", "dwindle:preserve_split", "Keep a window's split when others close", K::Bool, "", ""),
    (
        "desktop",
        "binds:workspace_back_and_forth",
        "Pressing the current workspace's key goes back",
        K::Bool,
        "",
        "",
    ),
    ("desktop", "misc:disable_hyprland_logo", "Hide the Hyprland logo behind wallpapers", K::Bool, "", ""),
    ("desktop", "misc:disable_splash_rendering", "Hide the Hyprland splash text", K::Bool, "", ""),
    ("mouse", "misc:middle_click_paste", "Middle click pastes the selected text", K::Bool, "", ""),
    ("power", "misc:mouse_move_enables_dpms", "Moving the mouse wakes the screen", K::Bool, "", ""),
    ("power", "misc:key_press_enables_dpms", "Pressing a key wakes the screen", K::Bool, "", ""),
    ("power", "misc:vfr", "Lower the refresh rate when nothing moves (saves power)", K::Bool, "", ""),
];

fn kind_of(k: &K, suffix: &'static str) -> Kind {
    match k {
        K::Bool => Kind::Bool,
        K::Int(min, max, step) => Kind::Int { min: *min, max: *max, step: *step, suffix },
        K::Float(min, max, step) => Kind::Float { min: *min, max: *max, step: *step, suffix },
        K::Choice(list) => {
            Kind::Choice(list.iter().map(|(v, t)| (Val::Text((*v).to_owned()), (*t).to_owned())).collect())
        }
        K::Number(list) => Kind::Choice(list.iter().map(|(v, t)| (Val::Int(*v), (*t).to_owned())).collect()),
        K::Text => Kind::Text,
    }
}

/// A value read from Hyprland as the option's kind shows it.
fn as_kind(k: &K, v: Val) -> Val {
    match k {
        K::Bool => Val::Bool(v.as_bool()),
        K::Int(..) | K::Number(_) => Val::Int(v.as_int()),
        K::Float(..) => Val::Float((v.as_float() * 1000.0).round() / 1000.0),
        K::Choice(_) | K::Text => Val::Text(v.text()),
    }
}

pub fn hypr_read(desk: &Desk, path: &str) -> Option<Val> {
    let raw = desk.hypr.as_ref()?.option(path)?;
    let v = Val::from_json(&raw)?;
    match HYPR_OPTIONS.iter().find(|o| o.1 == path) {
        Some(o) => Some(as_kind(&o.3, v)),
        None => Some(v),
    }
}

/// `hl.config({ a = { b = { c = value } } })` with the value as the option wants it.
pub fn hypr_set(desk: &Desk, path: &str, value: &Val) -> Result<(), String> {
    let hypr = desk.hypr.as_ref().ok_or("Hyprland is not running")?;
    let kind = HYPR_OPTIONS.iter().find(|o| o.1 == path).map(|o| &o.3);
    let json = match (kind, value) {
        // a few switches are 0 / 1 numbers in Hyprland
        (Some(K::Bool), v) if hypr.option(path).is_some_and(|now| now.is_number()) => {
            serde_json::json!(i64::from(v.as_bool()))
        }
        (Some(K::Bool), v) => serde_json::json!(v.as_bool()),
        (Some(K::Int(..) | K::Number(_)), v) => serde_json::json!(v.as_int()),
        (Some(K::Float(..)), v) => serde_json::json!(v.as_float()),
        (Some(_), v) => serde_json::json!(v.text()),
        (None, v) => v.to_json(),
    };
    hypr.set_option(path, &json)
}

/// Whether one of the mice Hyprland lists is a touchpad. The options are there on every computer.
fn has_touchpad(devices: &serde_json::Value) -> bool {
    let mice = devices["mice"].as_array().into_iter().flatten();
    mice.filter_map(|m| m["name"].as_str()).any(|name| {
        let name = name.to_lowercase();
        ["touchpad", "trackpad"].iter().any(|word| name.contains(word))
    })
}

/// Every option of [`HYPR_OPTIONS`] this Hyprland has, without the touchpad's where there is none.
pub fn hyprland(desk: &Desk) -> Vec<Tweak> {
    let devices = desk.hypr.as_ref().filter(|_| !desk.unused).and_then(|h| h.query("devices"));
    let no_touchpad = devices.is_some_and(|d| d["mice"].is_array() && !has_touchpad(&d));
    HYPR_OPTIONS
        .iter()
        .filter(|o| !(no_touchpad && o.0 == "touchpad"))
        .filter_map(|(group, path, label, kind, help, suffix)| {
            // not in this Hyprland: left out
            let now = hypr_read(desk, path)?;
            Some(
                Tweak::new(group, format!("hypr:{path}"), *label, kind_of(kind, suffix))
                    .help(help)
                    .value(Some(now))
                    .keep(),
            )
        })
        .collect()
}

/// The cursor themes installed: folders with `cursors` (XCursor) or `manifest.hl` (hyprcursor).
pub fn cursor_themes() -> Vec<String> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let roots = [home.join(".local/share/icons"), home.join(".icons"), "/usr/share/icons".into()];
    let mut seen: Vec<String> = Vec::new();
    for root in roots {
        for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
            let path = entry.path();
            if (path.join("cursors").exists() || path.join("manifest.hl").exists())
                && let Some(name) = path.file_name().and_then(|n| n.to_str())
                && !seen.iter().any(|s| s == name)
            {
                seen.push(name.to_owned());
            }
        }
    }
    seen.sort_by_key(|s| s.to_lowercase());
    seen
}

const INTERFACE: &str = "org.gnome.desktop.interface";

/// What was last set, so a theme change keeps the size and the other way round.
static CURSOR: std::sync::Mutex<Option<(String, i64)>> = std::sync::Mutex::new(None);

fn cursor_now() -> (String, i64) {
    if let Some(now) = CURSOR.lock().ok().and_then(|c| c.clone()) {
        return now;
    }
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let gs = gs_has(INTERFACE);
    let theme = env("HYPRCURSOR_THEME")
        .or_else(|| env("XCURSOR_THEME"))
        .or_else(|| gs.then(|| gs_get(INTERFACE, "cursor-theme").map(|v| v.text())).flatten())
        .unwrap_or_else(|| "default".into());
    let size = env("HYPRCURSOR_SIZE")
        .or_else(|| env("XCURSOR_SIZE"))
        .and_then(|s| s.parse().ok())
        .or_else(|| gs.then(|| gs_get(INTERFACE, "cursor-size").map(|v| v.as_int())).flatten())
        .unwrap_or(24);
    (theme, size)
}

pub fn set_cursor(desk: &Desk, what: &str, value: &Val) -> Result<(), String> {
    let (mut theme, mut size) = cursor_now();
    match what {
        "theme" => theme = value.text(),
        _ => size = value.as_int().clamp(12, 128),
    }
    if let Ok(mut c) = CURSOR.lock() {
        *c = Some((theme.clone(), size));
    }
    let mut result = Ok(());
    if let Some(hypr) = &desk.hypr {
        let reply = hypr.request(&format!("setcursor {theme} {size}")).map_err(|e| e.to_string())?;
        let reply = reply.trim();
        if !reply.is_empty() && reply != "ok" {
            result = Err(reply.to_owned());
        }
    }
    if gs_has(INTERFACE) {
        let _ = gs_set(INTERFACE, "cursor-theme", &Val::Text(theme));
        let _ = gs_set(INTERFACE, "cursor-size", &Val::Int(size));
    }
    result
}

pub fn cursor(desk: &Desk) -> Vec<Tweak> {
    let themes = cursor_themes();
    if themes.is_empty() || !(desk.hypr.is_some() || gs_has(INTERFACE)) {
        return Vec::new();
    }
    let (theme, size) = cursor_now();
    let keep = desk.hypr.is_some();
    let list = themes.into_iter().map(|t| (Val::Text(t.clone()), t)).collect();
    let mut style =
        Tweak::new("mouse", "cursor:theme", "Cursor style", Kind::Choice(list)).value(Some(Val::Text(theme)));
    let mut big = Tweak::new(
        "mouse",
        "cursor:size",
        "Cursor size",
        Kind::Int { min: 12, max: 128, step: 4, suffix: " px" },
    )
    .value(Some(Val::Int(size)));
    if keep {
        style = style.keep();
        big = big.keep();
    }
    vec![style, big]
}

static SCHEMAS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();

pub fn gs_has(schema: &str) -> bool {
    if cfg!(windows) || program("gsettings").is_none() {
        return false;
    }
    SCHEMAS
        .get_or_init(|| {
            output("gsettings", &["list-schemas"], Duration::from_secs(5))
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect()
        })
        .iter()
        .any(|s| s == schema)
}

/// What `gsettings get` printed, as a value: 'text', true / false, numbers (with or without a type).
pub fn gs_parse(text: &str) -> Val {
    let t = text.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        return Val::Text(t[1..t.len() - 1].to_owned());
    }
    if t == "true" || t == "false" {
        return Val::Bool(t == "true");
    }
    let mut t = t;
    for prefix in ["uint32 ", "int32 ", "uint64 ", "int64 "] {
        t = t.strip_prefix(prefix).unwrap_or(t);
    }
    if let Ok(n) = t.parse::<i64>() {
        return Val::Int(n);
    }
    match t.parse::<f64>() {
        Ok(f) => Val::Float((f * 1000.0).round() / 1000.0),
        Err(_) => Val::Text(t.to_owned()),
    }
}

/// How a value is written on gsettings' command line.
pub fn gs_literal(value: &Val) -> String {
    match value {
        Val::Bool(b) => b.to_string(),
        Val::Int(n) => n.to_string(),
        Val::Float(f) => {
            if f.fract() == 0.0 {
                format!("{f:.1}")
            } else {
                f.to_string()
            }
        }
        Val::Text(t) => format!("'{}'", t.replace('\'', "\\'")),
    }
}

pub fn gs_get(schema: &str, key: &str) -> Option<Val> {
    output("gsettings", &["get", schema, key], Duration::from_secs(5)).map(|t| gs_parse(&t))
}

pub fn gs_set(schema: &str, key: &str, value: &Val) -> Result<(), String> {
    run_err("gsettings", &["set", schema, key, &gs_literal(value)], Duration::from_secs(10))
}

struct Gs {
    group: &'static str,
    schema: &'static str,
    key: &'static str,
    label: &'static str,
    kind: K,
    help: &'static str,
    suffix: &'static str,
}

const MOUSE: &str = "org.gnome.desktop.peripherals.mouse";
const TOUCHPAD: &str = "org.gnome.desktop.peripherals.touchpad";
const KEYBOARD: &str = "org.gnome.desktop.peripherals.keyboard";

const fn gs(
    group: &'static str,
    schema: &'static str,
    key: &'static str,
    label: &'static str,
    kind: K,
) -> Gs {
    Gs { group, schema, key, label, kind, help: "", suffix: "" }
}

const GNOME_INPUT: &[Gs] = &[
    gs("mouse", MOUSE, "speed", "Pointer speed", K::Float(-1.0, 1.0, 0.05)),
    gs(
        "mouse",
        MOUSE,
        "accel-profile",
        "Acceleration",
        K::Choice(&[("default", "Default"), ("flat", "Off"), ("adaptive", "On")]),
    ),
    gs("mouse", MOUSE, "natural-scroll", "Natural scrolling", K::Bool),
    gs("mouse", MOUSE, "left-handed", "Left-handed (swap the buttons)", K::Bool),
    gs("touchpad", TOUCHPAD, "speed", "Pointer speed", K::Float(-1.0, 1.0, 0.05)),
    gs("touchpad", TOUCHPAD, "tap-to-click", "Tap to click", K::Bool),
    gs("touchpad", TOUCHPAD, "natural-scroll", "Natural scrolling", K::Bool),
    gs("touchpad", TOUCHPAD, "disable-while-typing", "Off while typing", K::Bool),
    gs("keyboard", KEYBOARD, "repeat", "Keys repeat when held", K::Bool),
    Gs {
        suffix: " ms",
        ..gs("keyboard", KEYBOARD, "delay", "Delay before a key repeats", K::Int(100, 2000, 25))
    },
    Gs {
        suffix: " ms",
        ..gs("keyboard", KEYBOARD, "repeat-interval", "Time between repeats", K::Int(5, 200, 1))
    },
];

const GTK_APPEARANCE: &[Gs] = &[
    Gs {
        help: "GTK, libadwaita and most Qt and Electron apps follow this, and websites read it.",
        ..gs(
            "appearance",
            INTERFACE,
            "color-scheme",
            "Apps: light or dark",
            K::Choice(&[
                ("prefer-dark", "Dark"),
                ("prefer-light", "Light"),
                ("default", "Let each app choose"),
            ]),
        )
    },
    Gs {
        suffix: "×",
        ..gs("appearance", INTERFACE, "text-scaling-factor", "Text size in apps", K::Float(0.5, 3.0, 0.05))
    },
    gs("appearance", INTERFACE, "enable-animations", "Animations in apps", K::Bool),
    gs(
        "appearance",
        INTERFACE,
        "clock-format",
        "Clock",
        K::Choice(&[("24h", "24-hour"), ("12h", "12-hour")]),
    ),
    gs(
        "appearance",
        INTERFACE,
        "font-antialiasing",
        "Font smoothing",
        K::Choice(&[("grayscale", "Greyscale"), ("rgba", "Subpixel (LCD)"), ("none", "None")]),
    ),
    gs(
        "appearance",
        INTERFACE,
        "font-hinting",
        "Font hinting",
        K::Choice(&[("none", "None"), ("slight", "Slight"), ("medium", "Medium"), ("full", "Full")]),
    ),
    gs(
        "appearance",
        "org.gnome.desktop.wm.preferences",
        "button-layout",
        "Title bar buttons",
        K::Choice(&[
            ("appmenu:minimize,maximize,close", "Right: minimise, maximise, close"),
            ("appmenu:close", "Right: close only"),
            ("close,minimize,maximize:appmenu", "Left (like macOS)"),
        ]),
    ),
];

fn gs_options(list: &[Gs]) -> Vec<Tweak> {
    list.iter()
        .filter(|o| gs_has(o.schema))
        .filter_map(|o| {
            let now = gs_get(o.schema, o.key)?;
            Some(
                Tweak::new(
                    o.group,
                    format!("gs:{}:{}", o.schema, o.key),
                    o.label,
                    kind_of(&o.kind, o.suffix),
                )
                .help(o.help)
                .value(Some(as_kind(&o.kind, now))),
            )
        })
        .collect()
}

pub fn gnome_input() -> Vec<Tweak> {
    gs_options(GNOME_INPUT)
}

pub fn gtk_appearance() -> Vec<Tweak> {
    gs_options(GTK_APPEARANCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_option_has_a_heading_and_every_preset_is_made_of_options() {
        for (group, path, ..) in HYPR_OPTIONS {
            let heading = crate::settings::desktop::subheading(&format!("hypr:{path}"));
            assert_eq!(
                crate::settings::desktop::SUBHEADINGS.contains(&heading),
                *group == "desktop",
                "{path}"
            );
        }
        for (name, _, values) in crate::settings::desktop::PRESETS {
            for (path, value) in values {
                let kind = HYPR_OPTIONS.iter().find(|o| o.1 == *path).map(|o| &o.3);
                assert!(kind.is_some(), "{name}: {path}");
                let value: serde_json::Value = serde_json::from_str(value).expect("JSON");
                assert_eq!(matches!(kind, Some(K::Bool)), value.is_boolean(), "{name}: {path}");
            }
        }
    }

    #[test]
    fn a_touchpad_is_known_by_its_name() {
        let with = |name: &str| serde_json::json!({"mice": [{"name": "logitech-g502-1"}, {"name": name}]});
        assert!(has_touchpad(&with("dell0a78:00-27c6:0f60-touchpad")));
        assert!(has_touchpad(&with("Apple Magic Trackpad")));
        assert!(!has_touchpad(&with("power-button")));
    }

    #[test]
    fn gsettings_values() {
        assert_eq!(gs_parse("'prefer-dark'\n"), Val::Text("prefer-dark".into()));
        assert_eq!(gs_parse("true"), Val::Bool(true));
        assert_eq!(gs_parse("uint32 300"), Val::Int(300));
        assert_eq!(gs_parse("1.25"), Val::Float(1.25));
        assert_eq!(gs_literal(&Val::Text("it's".into())), "'it\\'s'");
        assert_eq!(gs_literal(&Val::Float(1.0)), "1.0");
    }

    #[test]
    fn every_hyprland_option_has_a_kind_that_fits() {
        for (_, path, label, kind, _, _) in HYPR_OPTIONS {
            assert!(path.contains(':') && !label.is_empty());
            if let K::Float(min, max, step) = kind {
                assert!(min < max && *step > 0.0, "{path}");
            }
        }
    }
}
