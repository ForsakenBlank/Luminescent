//! Displays: where each screen is, its resolution, refresh rate, scale and rotation, through Hyprland's
//! `hl.monitor`, xrandr on X11 or `ChangeDisplaySettingsEx` on Windows; and the pure geometry the Displays
//! page needs (snapping a dragged screen against the others, lining them up, moving neighbours along when a
//! screen changes size).

use serde_json::{Value, json};

use super::{Backend, Desk};

pub const ROTATIONS: [(u8, &str); 4] =
    [(0, "Normal"), (1, "90° (portrait)"), (2, "180° (upside down)"), (3, "270° (portrait, flipped)")];
pub const SCALES: [f64; 7] = [1.0, 1.25, 1.5, 1.6667, 2.0, 2.5, 3.0];

#[derive(Debug, Clone, PartialEq)]
pub struct Monitor {
    /// The connector (`HDMI-A-2`, `\\.\DISPLAY1`): what identifies it.
    pub name: String,
    /// Make and model, for people.
    pub label: String,
    /// The top-left corner in the desktop (logical pixels on Hyprland).
    pub x: i32,
    pub y: i32,
    /// The mode, before rotation.
    pub width: i32,
    pub height: i32,
    pub refresh: f64,
    pub scale: f64,
    /// 0 normal, 1 90°, 2 180°, 3 270°.
    pub transform: u8,
    /// `false`: switched off but still plugged in.
    pub enabled: bool,
    /// Windows / X11: the main screen (the taskbar, new windows).
    pub primary: bool,
    /// `None`: leave Hyprland's own setting alone; 0 off, 1 on, 2 fullscreen only.
    pub vrr: Option<u8>,
    pub focused: bool,
    /// The connector this one shows the same picture as, or "".
    pub mirror: String,
    /// (width, height, refresh) it can do.
    pub modes: Vec<(i32, i32, f64)>,
}

impl Default for Monitor {
    fn default() -> Monitor {
        Monitor {
            name: String::new(),
            label: String::new(),
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            refresh: 60.0,
            scale: 1.0,
            transform: 0,
            enabled: true,
            primary: false,
            vrr: None,
            focused: false,
            mirror: String::new(),
            modes: Vec::new(),
        }
    }
}

impl Monitor {
    /// The connector without Windows' `\\.\` in front.
    pub fn short(&self) -> String {
        short(&self.name)
    }

    /// What Keep my changes saves (Python's dict without modes, label, focused and vrr_now).
    pub fn saved(&self) -> Value {
        json!({
            "name": self.name, "x": self.x, "y": self.y, "width": self.width, "height": self.height,
            "refresh": self.refresh, "scale": self.scale, "transform": self.transform,
            "enabled": self.enabled, "primary": self.primary, "vrr": self.vrr, "mirror": self.mirror,
        })
    }

    /// This monitor with what was saved for it laid over it.
    pub fn with_saved(&self, saved: &Value) -> Monitor {
        let mut m = self.clone();
        let int = |k: &str, now: i32| saved[k].as_f64().map_or(now, |v| v.round() as i32);
        m.x = int("x", m.x);
        m.y = int("y", m.y);
        m.width = int("width", m.width);
        m.height = int("height", m.height);
        m.refresh = saved["refresh"].as_f64().unwrap_or(m.refresh);
        m.scale = saved["scale"].as_f64().unwrap_or(m.scale);
        m.transform = saved["transform"].as_u64().map_or(m.transform, |t| (t % 4) as u8);
        m.enabled = saved["enabled"].as_bool().unwrap_or(m.enabled);
        m.primary = saved["primary"].as_bool().unwrap_or(m.primary);
        if let Some(vrr) = saved.get("vrr") {
            m.vrr = vrr.as_u64().map(|v| v.min(3) as u8);
        }
        if let Some(mirror) = saved["mirror"].as_str() {
            m.mirror = mirror.to_owned();
        }
        m
    }
}

pub fn short(name: &str) -> String {
    name.replace(r"\\.\", "").replace(r"\.\", "")
}

/// Python's `f"{x:g}"` for the numbers shown here (scales, refresh rates).
pub fn g(f: f64) -> String {
    if f == f.trunc() && f.abs() < 1e15 {
        return format!("{}", f as i64);
    }
    let digits = (f.abs().log10().floor() as i32 + 1).max(1);
    let decimals = (6 - digits).max(0) as usize;
    let text = format!("{f:.decimals$}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// How much room the monitor takes in the desktop: rotated, and divided by the scale on Hyprland.
pub fn layout_size(m: &Monitor, can_scale: bool) -> (i32, i32) {
    let (mut w, mut h) = (m.width, m.height);
    if m.transform % 2 == 1 {
        std::mem::swap(&mut w, &mut h);
    }
    if can_scale {
        let s = if m.scale > 0.0 { m.scale } else { 1.0 };
        w = (f64::from(w) / s).round() as i32;
        h = (f64::from(h) / s).round() as i32;
    }
    (w, h)
}

fn overlap(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.0 + b.2 && b.0 < a.0 + a.2 && a.1 < b.1 + b.3 && b.1 < a.1 + a.3
}

/// Puts monitor `i` against the nearest side of another one, lined up with its edges when it is close, never
/// overlapping. Then moves everything so the top-left is 0, 0.
pub fn place(mons: &mut [Monitor], i: usize, can_scale: bool) {
    let (w, h) = layout_size(&mons[i], can_scale);
    let (x0, y0) = (mons[i].x, mons[i].y);
    let others: Vec<(i32, i32, i32, i32)> = mons
        .iter()
        .enumerate()
        .filter(|(j, m)| *j != i && m.enabled)
        .map(|(_, m)| {
            let (ow, oh) = layout_size(m, can_scale);
            (m.x, m.y, ow, oh)
        })
        .collect();
    if !others.is_empty() && mons[i].enabled {
        let thr = f64::from(w.max(h)) * 0.08;
        let mut best: Option<(i64, i32, i32)> = None;
        for &(ox, oy, ow, oh) in &others {
            for side in ['l', 'r', 't', 'b'] {
                let (mut x, mut y);
                if side == 'l' || side == 'r' {
                    x = if side == 'l' { ox - w } else { ox + ow };
                    y = y0.min(oy + oh - 1).max(oy - h + 1);
                    for edge in [oy, oy + oh - h, oy + (oh - h).div_euclid(2)] {
                        if f64::from((y - edge).abs()) < thr {
                            y = edge;
                            break;
                        }
                    }
                } else {
                    y = if side == 't' { oy - h } else { oy + oh };
                    x = x0.min(ox + ow - 1).max(ox - w + 1);
                    for edge in [ox, ox + ow - w, ox + (ow - w).div_euclid(2)] {
                        if f64::from((x - edge).abs()) < thr {
                            x = edge;
                            break;
                        }
                    }
                }
                if others.iter().any(|&o| overlap((x, y, w, h), o)) {
                    continue;
                }
                let d = i64::from(x - x0).pow(2) + i64::from(y - y0).pow(2);
                if best.is_none_or(|b| d < b.0) {
                    best = Some((d, x, y));
                }
            }
        }
        if let Some((_, x, y)) = best {
            mons[i].x = x;
            mons[i].y = y;
        }
    }
    normalise(mons);
}

/// Moves the switched-on monitors so the top-left one is at 0, 0.
pub fn normalise(mons: &mut [Monitor]) {
    let on = mons.iter().filter(|m| m.enabled);
    let (Some(dx), Some(dy)) = (on.clone().map(|m| m.x).min(), on.map(|m| m.y).min()) else { return };
    for m in mons.iter_mut().filter(|m| m.enabled) {
        m.x -= dx;
        m.y -= dy;
    }
}

/// Every switched-on screen in a row, in the order they are now.
pub fn side_by_side(mons: &mut [Monitor], can_scale: bool) {
    let mut order: Vec<usize> = (0..mons.len()).filter(|&i| mons[i].enabled).collect();
    order.sort_by_key(|&i| (mons[i].x, mons[i].y));
    let mut x = 0;
    for i in order {
        mons[i].x = x;
        mons[i].y = 0;
        x += layout_size(&mons[i], can_scale).0;
    }
}

/// Changes monitor `i`'s size with `change` and moves the screens right of it and below it along with its
/// edges.
pub fn resize(mons: &mut [Monitor], i: usize, can_scale: bool, change: impl FnOnce(&mut Monitor)) {
    let (ow, oh) = layout_size(&mons[i], can_scale);
    let (right, bottom) = (mons[i].x + ow, mons[i].y + oh);
    change(&mut mons[i]);
    let (nw, nh) = layout_size(&mons[i], can_scale);
    for (j, o) in mons.iter_mut().enumerate() {
        if j == i || !o.enabled {
            continue;
        }
        if o.x >= right {
            o.x += nw - ow;
        }
        if o.y >= bottom {
            o.y += nh - oh;
        }
    }
    normalise(mons);
}

/// The sizes a monitor can do, its own first when the list lacks it.
pub fn sizes(m: &Monitor) -> Vec<(i32, i32)> {
    let mut out: Vec<(i32, i32)> = Vec::new();
    for &(w, h, _) in &m.modes {
        if !out.contains(&(w, h)) {
            out.push((w, h));
        }
    }
    if !out.contains(&(m.width, m.height)) {
        out.insert(0, (m.width, m.height));
    }
    out
}

/// The refresh rates of its current size, fastest first, its own included.
pub fn rates(m: &Monitor) -> Vec<f64> {
    let mut out = rates_of(m, m.width, m.height);
    if !out.iter().any(|r| (r - m.refresh).abs() < 0.005) {
        out.insert(0, m.refresh);
    }
    out
}

pub fn rates_of(m: &Monitor, w: i32, h: i32) -> Vec<f64> {
    let mut out: Vec<f64> = Vec::new();
    for &(mw, mh, hz) in &m.modes {
        if (mw, mh) == (w, h) && !out.iter().any(|r| (r - hz).abs() < 0.005) {
            out.push(hz);
        }
    }
    out.sort_by(|a, b| b.total_cmp(a));
    out
}

fn mode_text(m: &Monitor) -> String {
    format!("{}x{}@{:.2}", m.width, m.height, m.refresh)
}

/// The monitors as lines for a config file, to keep them for good: `hl.monitor` lines for monitors.lua on
/// Hyprland, one xrandr command on X11.
pub fn config_text(mons: &[Monitor], backend: Backend) -> String {
    let mut out: Vec<String> = Vec::new();
    for m in mons {
        match backend {
            Backend::Hyprland => {
                if !m.enabled {
                    out.push(format!("hl.monitor({{ output = \"{}\", disabled = true }})", m.name));
                    continue;
                }
                let mut extra = String::new();
                if m.transform != 0 {
                    extra.push_str(&format!(", transform = {}", m.transform));
                }
                if let Some(vrr) = m.vrr {
                    extra.push_str(&format!(", vrr = {vrr}"));
                }
                out.push(format!(
                    "hl.monitor({{ output = \"{}\", mode = \"{}\", position = \"{}x{}\", scale = \"{}\"{extra} }})",
                    m.name,
                    mode_text(m),
                    m.x,
                    m.y,
                    g(if m.scale > 0.0 { m.scale } else { 1.0 })
                ));
            }
            Backend::X11 => out.push(xrandr_args(m).join(" ")),
            _ => {
                let main = if m.primary { " (main)" } else { "" };
                out.push(format!("{}: {} at {}, {}{main}", m.name, mode_text(m), m.x, m.y));
            }
        }
    }
    match backend {
        Backend::Hyprland => out.insert(
            0,
            "-- Hyprland Lua config (hyprland.conf: monitor = NAME, MODE, POSITION, SCALE)".into(),
        ),
        Backend::X11 => out = vec![format!("xrandr {}", out.join(" "))],
        _ => {}
    }
    out.join("\n")
}

/// "2560x1440@143.97" → (2560, 1440, 143.97).
pub fn parse_mode(text: &str) -> Option<(i32, i32, f64)> {
    let (size, hz) = text.split_once('@')?;
    let (w, h) = size.split_once('x')?;
    let hz: f64 = hz.trim_end_matches("Hz").parse().ok()?;
    Some((w.parse().ok()?, h.parse().ok()?, (hz * 100.0).round() / 100.0))
}

/// Hyprland's `j/monitors all`.
pub fn parse_hypr(data: &Value) -> Vec<Monitor> {
    data.as_array()
        .into_iter()
        .flatten()
        .map(|d| {
            let modes: Vec<(i32, i32, f64)> = d["availableModes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|t| parse_mode(t.as_str()?))
                .collect();
            let num = |k: &str| d[k].as_f64().unwrap_or(0.0);
            let (mut w, mut h) = (num("width") as i32, num("height") as i32);
            if (w == 0 || h == 0)
                && let Some(first) = modes.first()
            {
                (w, h) = (first.0, first.1);
            }
            let make_model: Vec<&str> = [d["make"].as_str(), d["model"].as_str()]
                .into_iter()
                .flatten()
                .filter(|s| !s.is_empty())
                .collect();
            let label = if make_model.is_empty() {
                d["description"].as_str().unwrap_or_default().to_owned()
            } else {
                make_model.join(" ")
            };
            let refresh =
                d["refreshRate"].as_f64().filter(|r| *r > 0.0).or(modes.first().map(|m| m.2)).unwrap_or(60.0);
            let mirror = match &d["mirrorOf"] {
                Value::String(s) if s != "none" => s.clone(),
                _ => String::new(),
            };
            Monitor {
                name: d["name"].as_str().unwrap_or_default().to_owned(),
                label,
                x: num("x") as i32,
                y: num("y") as i32,
                width: w,
                height: h,
                refresh: (refresh * 100.0).round() / 100.0,
                scale: d["scale"].as_f64().filter(|s| *s > 0.0).unwrap_or(1.0),
                transform: (d["transform"].as_u64().unwrap_or(0) % 4) as u8,
                enabled: !d["disabled"].as_bool().unwrap_or(false),
                primary: false,
                vrr: None,
                focused: d["focused"].as_bool().unwrap_or(false),
                mirror,
                modes,
            }
        })
        .collect()
}

/// One monitor as Hyprland Lua.
pub fn hypr_lua(m: &Monitor) -> String {
    let name = lstr(&m.name);
    if !m.enabled {
        return format!("hl.monitor({{ output = {name}, disabled = true }})");
    }
    let mode = lstr(&mode_text(m));
    let pos = lstr(&format!("{}x{}", m.x, m.y));
    let scale = lstr(&g(if m.scale > 0.0 { m.scale } else { 1.0 }));
    let mut extra = String::new();
    if let Some(vrr) = m.vrr {
        extra.push_str(&format!(", vrr = {vrr}"));
    }
    if !m.mirror.is_empty() {
        extra.push_str(&format!(", mirror = {}", lstr(&m.mirror)));
    }
    format!(
        "hl.monitor({{ output = {name}, disabled = false, mode = {mode}, position = {pos}, scale = {scale}, transform = {}{extra} }})",
        m.transform
    )
}

/// A Lua string literal (lum-hypr's, which is not built on Windows).
fn lstr(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n"))
}

/// All monitors in one Lua call: switched-on ones first, so the desktop never ends up with no screen at all
/// for a moment.
pub fn hypr_apply_code(mons: &[Monitor]) -> Result<String, String> {
    if !mons.is_empty() && !mons.iter().any(|m| m.enabled) {
        return Err("At least one monitor has to stay on.".into());
    }
    let mut order: Vec<&Monitor> = mons.iter().collect();
    order.sort_by_key(|m| !m.enabled);
    Ok(order.iter().map(|m| hypr_lua(m)).collect::<Vec<_>>().join(" "))
}

const XR_ROT: [&str; 4] = ["normal", "left", "inverted", "right"];

/// `xrandr --query`.
pub fn parse_xrandr(text: &str) -> Vec<Monitor> {
    let mut out: Vec<Monitor> = Vec::new();
    let mut current = false;
    for line in text.lines() {
        if !line.starts_with(' ') && !line.starts_with('\t') {
            current = false;
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() < 2 || parts[1] != "connected" {
                continue;
            }
            let mut rest = &parts[2..];
            let primary = rest.first() == Some(&"primary");
            if primary {
                rest = &rest[1..];
            }
            let geometry = rest.first().and_then(|g| {
                let (size, pos) = g.split_once('+')?;
                let (w, h) = size.split_once('x')?;
                let (x, y) = pos.split_once('+')?;
                Some((
                    w.parse::<i32>().ok()?,
                    h.parse::<i32>().ok()?,
                    x.parse::<i32>().ok()?,
                    y.parse::<i32>().ok()?,
                ))
            });
            let rotation = if geometry.is_some() { rest.get(1) } else { None };
            let transform =
                rotation.and_then(|r| XR_ROT.iter().position(|n| n == r)).filter(|&p| p > 0).unwrap_or(0)
                    as u8;
            let (mut w, mut h, x, y) = geometry.unwrap_or((0, 0, 0, 0));
            if transform % 2 == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            out.push(Monitor {
                name: parts[0].to_owned(),
                label: parts[0].to_owned(),
                x,
                y,
                width: w,
                height: h,
                transform,
                enabled: geometry.is_some(),
                primary,
                ..Monitor::default()
            });
            current = true;
            continue;
        }
        let Some(m) = out.last_mut().filter(|_| current) else { continue };
        let mut parts = line.split_whitespace();
        let Some((w, h)) = parts.next().and_then(|p| {
            let (w, h) = p.split_once('x')?;
            let h: String = h.chars().take_while(char::is_ascii_digit).collect();
            Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?))
        }) else {
            continue;
        };
        for rate in parts {
            let Ok(hz) = rate.trim_end_matches(['*', '+']).parse::<f64>() else { continue };
            let hz = (hz * 100.0).round() / 100.0;
            m.modes.push((w, h, hz));
            if rate.contains('*') {
                (m.width, m.height, m.refresh) = (w, h, hz);
            }
        }
    }
    for m in &mut out {
        if m.width == 0
            && let Some(&(w, h, hz)) = m.modes.first()
        {
            (m.width, m.height, m.refresh) = (w, h, hz);
        }
    }
    out
}

pub fn xrandr_args(m: &Monitor) -> Vec<String> {
    if !m.enabled {
        return vec!["--output".into(), m.name.clone(), "--off".into()];
    }
    let mut args: Vec<String> = vec![
        "--output".into(),
        m.name.clone(),
        "--mode".into(),
        format!("{}x{}", m.width, m.height),
        "--rate".into(),
        format!("{:.2}", m.refresh),
        "--pos".into(),
        format!("{}x{}", m.x, m.y),
        "--rotate".into(),
        XR_ROT[usize::from(m.transform % 4)].into(),
    ];
    if m.primary {
        args.push("--primary".into());
    }
    args
}

/// Every monitor plugged in, switched on or not. Empty when they can not be read here.
pub fn monitors(desk: &Desk) -> Vec<Monitor> {
    match desk.backend {
        #[cfg(unix)]
        Backend::Hyprland => desk
            .hypr
            .as_ref()
            .and_then(|h| h.query("monitors all"))
            .map(|d| parse_hypr(&d))
            .unwrap_or_default(),
        Backend::X11 => super::output("xrandr", &["--query"], std::time::Duration::from_secs(5))
            .map(|t| parse_xrandr(&t))
            .unwrap_or_default(),
        #[cfg(windows)]
        Backend::Windows => super::win::monitors(),
        _ => Vec::new(),
    }
}

/// Puts every monitor in `mons` as it says.
pub fn apply(desk: &Desk, mons: &[Monitor]) -> Result<(), String> {
    match desk.backend {
        #[cfg(unix)]
        Backend::Hyprland => {
            let code = hypr_apply_code(mons)?;
            desk.hypr.as_ref().ok_or("Hyprland is not running")?.lua(&code)
        }
        Backend::X11 => {
            let args: Vec<String> = mons.iter().flat_map(xrandr_args).collect();
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            super::run_err("xrandr", &args, std::time::Duration::from_secs(10))
        }
        #[cfg(windows)]
        Backend::Windows => super::win::apply_monitors(mons),
        _ => Err("Changing monitors needs Hyprland, an X11 session or Windows.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, x: i32, y: i32, w: i32, h: i32) -> Monitor {
        Monitor { name: name.into(), x, y, width: w, height: h, ..Monitor::default() }
    }

    #[test]
    fn numbers_as_python_shows_them() {
        assert_eq!(g(1.0), "1");
        assert_eq!(g(1.25), "1.25");
        assert_eq!(g(1.6667), "1.6667");
        assert_eq!(g(143.97), "143.97");
        assert_eq!(g(59.951), "59.951");
    }

    #[test]
    fn a_dragged_screen_snaps_beside_the_other() {
        let mut mons = vec![mon("A", 0, 0, 1920, 1080), mon("B", 1700, 40, 1920, 1080)];
        place(&mut mons, 1, true);
        // to the right of A, lined up with its top (40 is within 8 % of 1920)
        assert_eq!((mons[1].x, mons[1].y), (1920, 0));
        let mut mons = vec![mon("A", 0, 0, 1920, 1080), mon("B", -1900, 300, 1920, 1080)];
        place(&mut mons, 1, true);
        // to the left, then everything moves so the top-left is 0, 0
        assert_eq!((mons[1].x, mons[1].y), (0, 300));
        assert_eq!((mons[0].x, mons[0].y), (1920, 0));
    }

    #[test]
    fn scaled_and_rotated_screens_take_their_real_room() {
        let mut m = mon("A", 0, 0, 2560, 1440);
        m.scale = 1.25;
        assert_eq!(layout_size(&m, true), (2048, 1152));
        assert_eq!(layout_size(&m, false), (2560, 1440));
        m.transform = 1;
        assert_eq!(layout_size(&m, true), (1152, 2048));
    }

    #[test]
    fn side_by_side_and_resize() {
        let mut mons = vec![mon("A", 3000, 500, 1920, 1080), mon("B", 0, 0, 2560, 1440)];
        side_by_side(&mut mons, true);
        assert_eq!((mons[1].x, mons[0].x, mons[0].y), (0, 2560, 0));
        resize(&mut mons, 1, true, |m| {
            m.width = 1920;
            m.height = 1080;
        });
        assert_eq!(mons[0].x, 1920);
        mons[0].enabled = false;
        normalise(&mut mons);
        assert_eq!(mons[1].x, 0);
    }

    #[test]
    fn hyprland_monitors_and_lua() {
        let data = json!([{
            "name": "DP-1", "make": "Dell", "model": "U2720Q", "x": 0, "y": 0, "width": 3840, "height": 2160,
            "refreshRate": 59.997, "scale": 1.5, "transform": 0, "disabled": false, "focused": true,
            "mirrorOf": "none", "availableModes": ["3840x2160@60.00Hz", "2560x1440@59.95Hz"]
        }, {"name": "HDMI-A-1", "description": "Some TV", "x": 2560, "y": 0, "width": 0, "height": 0,
            "disabled": true, "availableModes": ["1920x1080@60.00Hz"]}]);
        let mons = parse_hypr(&data);
        assert_eq!(mons[0].label, "Dell U2720Q");
        assert_eq!(mons[0].refresh, 60.0);
        assert_eq!(mons[0].modes[1], (2560, 1440, 59.95));
        assert_eq!((mons[1].width, mons[1].height, mons[1].enabled), (1920, 1080, false));
        assert_eq!(mons[1].label, "Some TV");
        assert_eq!(
            hypr_lua(&mons[0]),
            "hl.monitor({ output = \"DP-1\", disabled = false, mode = \"3840x2160@60.00\", position = \"0x0\", scale = \"1.5\", transform = 0 })"
        );
        let code = hypr_apply_code(&[mons[1].clone(), mons[0].clone()]).expect("one is on");
        assert!(code.starts_with("hl.monitor({ output = \"DP-1\""), "switched-on first: {code}");
        assert!(code.ends_with("hl.monitor({ output = \"HDMI-A-1\", disabled = true })"));
        let mut off = mons.clone();
        off[0].enabled = false;
        assert!(hypr_apply_code(&off).is_err());
    }

    #[test]
    fn copy_as_config() {
        let mut a = mon("DP-1", 0, 0, 2560, 1440);
        a.refresh = 143.97;
        a.scale = 1.25;
        a.vrr = Some(2);
        let mut b = mon("HDMI-A-1", 2048, 0, 1920, 1080);
        b.transform = 1;
        let mut c = mon("DP-2", 0, 0, 1920, 1080);
        c.enabled = false;
        let text = config_text(&[a.clone(), b, c], Backend::Hyprland);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "-- Hyprland Lua config (hyprland.conf: monitor = NAME, MODE, POSITION, SCALE)");
        assert_eq!(
            lines[1],
            "hl.monitor({ output = \"DP-1\", mode = \"2560x1440@143.97\", position = \"0x0\", scale = \"1.25\", vrr = 2 })"
        );
        assert_eq!(
            lines[2],
            "hl.monitor({ output = \"HDMI-A-1\", mode = \"1920x1080@60.00\", position = \"2048x0\", scale = \"1\", transform = 1 })"
        );
        assert_eq!(lines[3], "hl.monitor({ output = \"DP-2\", disabled = true })");
        a.primary = true;
        assert_eq!(
            config_text(&[a.clone()], Backend::X11),
            "xrandr --output DP-1 --mode 2560x1440 --rate 143.97 --pos 0x0 --rotate normal --primary"
        );
        assert_eq!(config_text(&[a], Backend::Windows), "DP-1: 2560x1440@143.97 at 0, 0 (main)");
    }

    #[test]
    fn xrandr_query() {
        let text = "Screen 0: minimum 8 x 8, current 4480 x 1440, maximum 32767 x 32767
DP-0 connected primary 2560x1440+0+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440     59.95 + 143.97*
   1920x1080     60.00    50.00
HDMI-0 connected 1080x1920+2560+0 left (normal left inverted right x axis y axis) 527mm x 296mm
   1920x1080     60.00*+
DP-1 disconnected (normal left inverted right x axis y axis)
DP-2 connected (normal left inverted right x axis y axis)
   1280x1024     60.02 +
";
        let mons = parse_xrandr(text);
        assert_eq!(mons.len(), 3);
        assert_eq!(
            (mons[0].width, mons[0].height, mons[0].refresh, mons[0].primary),
            (2560, 1440, 143.97, true)
        );
        assert_eq!(mons[0].modes.len(), 4);
        assert_eq!((mons[1].x, mons[1].width, mons[1].height, mons[1].transform), (2560, 1920, 1080, 1));
        assert_eq!((mons[2].enabled, mons[2].width, mons[2].refresh), (false, 1280, 60.02));
        assert_eq!(xrandr_args(&mons[2]), ["--output", "DP-2", "--off"]);
    }

    #[test]
    fn saved_monitors_round_trip() {
        let mut m = mon("DP-1", 10, 20, 1920, 1080);
        m.modes = vec![(1920, 1080, 60.0)];
        m.vrr = Some(1);
        let saved = m.saved();
        assert!(saved.get("modes").is_none() && saved.get("label").is_none());
        let plugged = Monitor { modes: m.modes.clone(), ..mon("DP-1", 0, 0, 1280, 720) };
        assert_eq!(plugged.with_saved(&saved), m);
    }
}
