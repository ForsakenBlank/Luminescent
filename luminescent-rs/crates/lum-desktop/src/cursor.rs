//! The mouse cursor per theme: a cursor theme, its size and, on Linux, a colour. A colour is a tinted copy of an
//! XCursor theme made once in `~/.local/share/icons/luminescent-<theme>-<colour>` and used again after that.
//! Hyprland is told with `setcursor` (which also covers XWayland apps), GTK apps with the `cursor-theme` and
//! `cursor-size` keys. What was there before the first theme changed it is remembered (`ui.cursor_before`) and
//! put back when a theme without a cursor comes on. Windows: the cursor scheme in `HKCU\Control Panel\Cursors`.

use std::fs;
use std::path::{Path, PathBuf};

use lum_theme::Rgb;
#[cfg(unix)]
use serde_json::json;
use serde_json::{Map, Value};

use crate::places::{Places, Tools};

/// What a theme's `cursor` key asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    pub theme: String,
    pub size: i64,
    pub colour: Option<Rgb>,
}

pub const DEFAULT_SIZE: i64 = 24;

/// `{"theme": name, "size": 24, "colour": "#RRGGBB"}`; `None` without a theme name.
pub fn wanted(v: Option<&Value>) -> Option<Wanted> {
    let d = v?.as_object()?;
    let theme = d.get("theme").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty())?;
    Some(Wanted {
        theme: theme.to_owned(),
        size: d.get("size").and_then(Value::as_i64).unwrap_or(DEFAULT_SIZE).clamp(8, 256),
        colour: d.get("colour").and_then(Value::as_str).and_then(Rgb::parse_strict),
    })
}

/// Where cursor themes are installed, the user's own first.
pub fn search_dirs(places: &Places) -> Vec<PathBuf> {
    vec![
        places.share.join("icons"),
        places.home.join(".icons"),
        PathBuf::from("/usr/share/icons"),
        PathBuf::from("/usr/local/share/icons"),
    ]
}

/// Every cursor scheme of Control Panel by name.
#[cfg(windows)]
pub fn installed(_places: &Places) -> Vec<String> {
    windows::schemes()
}

/// Every installed cursor theme by name (a folder with `cursors` or `hyprcursors` in it), ours left out.
#[cfg(not(windows))]
pub fn installed(places: &Places) -> Vec<String> {
    let mut names: Vec<String> = search_dirs(places)
        .iter()
        .filter_map(|d| fs::read_dir(d).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| e.path().join("cursors").is_dir() || e.path().join("hyprcursors").is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with("luminescent-"))
        .collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

fn find_xcursors(places: &Places, theme: &str) -> Option<PathBuf> {
    search_dirs(places).into_iter().map(|d| d.join(theme).join("cursors")).find(|d| d.is_dir())
}

/// The name of the tinted copy of `theme` in `colour`.
pub fn tinted_name(theme: &str, colour: Rgb) -> String {
    let safe: String =
        theme.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    format!("luminescent-{safe}-{}", colour.hex().trim_start_matches('#').to_lowercase())
}

const XCURSOR_MAGIC: &[u8; 4] = b"Xcur";
const IMAGE_TYPE: u32 = 0xfffd_0002;

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// The cursor's pictures recoloured: the main body takes `colour`, outlines and shading keep their lightness.
/// A dark cursor (black with a white edge) has its dark parts coloured, a light one its light parts.
/// `None` when the bytes are not an XCursor file.
pub fn tint_xcursor(bytes: &[u8], colour: Rgb) -> Option<Vec<u8>> {
    if bytes.get(..4)? != XCURSOR_MAGIC {
        return None;
    }
    let count = u32_at(bytes, 12)? as usize;
    let mut images = Vec::new();
    for i in 0..count.min(4096) {
        let entry = 16 + i * 12;
        if u32_at(bytes, entry)? == IMAGE_TYPE {
            let at = u32_at(bytes, entry + 8)? as usize;
            let (w, h) = (u32_at(bytes, at + 16)? as usize, u32_at(bytes, at + 20)? as usize);
            let pixels = at + 36;
            bytes.get(pixels..pixels + w * h * 4)?;
            images.push((pixels, w * h));
        }
    }
    let unpremultiply = |px: u32| {
        let a = (px >> 24) & 0xff;
        if a == 0 {
            return (0.0, [0.0; 3]);
        }
        let f = |shift: u32| (((px >> shift) & 0xff) as f64 / a as f64).min(1.0);
        (a as f64 / 255.0, [f(16), f(8), f(0)])
    };
    // is the body dark or light: the average lightness of what is solid
    let (mut sum, mut n) = (0.0, 0.0);
    for &(start, len) in &images {
        for i in 0..len {
            let (a, rgb) = unpremultiply(u32_at(bytes, start + i * 4)?);
            if a > 0.9 {
                sum += 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
                n += 1.0;
            }
        }
    }
    let dark = n == 0.0 || sum / n < 0.5;
    let target = colour.floats();
    let mut out = bytes.to_vec();
    for &(start, len) in &images {
        for i in 0..len {
            let at = start + i * 4;
            let (a, rgb) = unpremultiply(u32_at(bytes, at)?);
            if a == 0.0 {
                continue;
            }
            let lum = 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2];
            let new: Vec<f64> =
                (0..3).map(|c| if dark { target[c] * (1.0 - lum) + lum } else { target[c] * lum }).collect();
            let alpha = (a * 255.0).round() as u32;
            let channel = |v: f64| ((v * a).clamp(0.0, 1.0) * 255.0).round() as u32;
            let px = (alpha << 24) | (channel(new[0]) << 16) | (channel(new[1]) << 8) | channel(new[2]);
            out[at..at + 4].copy_from_slice(&px.to_le_bytes());
        }
    }
    Some(out)
}

/// Makes the tinted copy of `theme` once and gives back its name. A theme with no XCursor files (only
/// hyprcursors) can not be tinted.
pub fn make_tinted(places: &Places, theme: &str, colour: Rgb) -> Result<String, String> {
    let name = tinted_name(theme, colour);
    let dir = places.share.join("icons").join(&name);
    let mark = dir.join(".luminescent");
    if mark.is_file() {
        return Ok(name);
    }
    let source = find_xcursors(places, theme)
        .ok_or_else(|| format!("{theme} has no XCursor files, so it can not be given a colour."))?;
    let tmp = dir.with_extension("lum-new");
    let _ = fs::remove_dir_all(&tmp);
    let made = fill_tinted(&source, &tmp.join("cursors"), colour).and_then(|()| {
        let index = format!(
            "[Icon Theme]\nName={name}\nComment={theme} in {}, made by Luminescent\nInherits={theme}\n",
            colour.hex()
        );
        fs::write(tmp.join("index.theme"), index)?;
        fs::write(tmp.join(".luminescent"), format!("{theme}\n{}\n", colour.hex()))?;
        let _ = fs::remove_dir_all(&dir);
        fs::rename(&tmp, &dir)
    });
    made.map_err(|e| {
        let _ = fs::remove_dir_all(&tmp);
        format!("Could not make the coloured cursor: {e}")
    })?;
    Ok(name)
}

fn fill_tinted(source: &Path, to: &Path, colour: Rgb) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let name = entry.file_name();
        let path = entry.path();
        // the aliases most themes have (hand2 -> pointer) stay aliases
        if let Ok(target) = fs::read_link(&path)
            && target.components().count() == 1
        {
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, to.join(&name))?;
            continue;
        }
        let bytes = fs::read(&path)?;
        let tinted = tint_xcursor(&bytes, colour).unwrap_or(bytes);
        fs::write(to.join(&name), tinted)?;
    }
    Ok(())
}

/// The cursor writers. Programs are only started when `tools` finds them. Windows keeps its cursors in the
/// registry, so it needs neither.
#[cfg_attr(windows, allow(dead_code))]
pub struct Cursor {
    places: Places,
    tools: Tools,
}

#[cfg(unix)]
fn text(d: &Map<String, Value>, key: &str) -> Option<String> {
    d.get(key).and_then(Value::as_str).map(str::to_owned)
}

impl Cursor {
    pub fn new(places: Places, tools: Tools) -> Cursor {
        Cursor { places, tools }
    }

    /// Gives the desktop the theme's cursor, or puts back the one from before when `want` is `None`. Gives
    /// back the new `ui.cursor_before` when it changed.
    pub fn apply(
        &self,
        #[cfg(unix)] hypr: Option<&lum_hypr::Hypr>,
        want: Option<&Wanted>,
        before: &Map<String, Value>,
    ) -> Result<Option<Map<String, Value>>, String> {
        match want {
            Some(want) => {
                let memory = if before.is_empty() { self.now() } else { before.clone() };
                #[cfg(unix)]
                {
                    let name = match want.colour {
                        Some(c) => make_tinted(&self.places, &want.theme, c)?,
                        None => want.theme.clone(),
                    };
                    self.set_unix(hypr, &name, want.size);
                }
                #[cfg(windows)]
                windows::set(&want.theme, want.size)?;
                Ok((memory != *before).then_some(memory))
            }
            None if before.is_empty() => Ok(None),
            None => {
                #[cfg(unix)]
                {
                    let theme = text(before, "theme").unwrap_or_else(|| "default".to_owned());
                    let size = before.get("size").and_then(Value::as_i64).unwrap_or(DEFAULT_SIZE);
                    if let Some(h) = hypr {
                        let _ = h.request(&format!("setcursor {theme} {size}"));
                    }
                    if let (Some(t), Some(s)) =
                        (text(before, "gtk_theme"), before.get("gtk_size").and_then(Value::as_i64))
                    {
                        self.gsettings_set(&t, s);
                    }
                }
                #[cfg(windows)]
                windows::restore(before)?;
                Ok(Some(Map::new()))
            }
        }
    }

    /// What the desktop has now, to put back later.
    fn now(&self) -> Map<String, Value> {
        #[cfg(unix)]
        {
            let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
            let mut m = Map::new();
            m.insert("theme".into(), json!(env("XCURSOR_THEME").unwrap_or_else(|| "default".to_owned())));
            m.insert(
                "size".into(),
                json!(env("XCURSOR_SIZE").and_then(|s| s.parse::<i64>().ok()).unwrap_or(DEFAULT_SIZE)),
            );
            if let Some((t, s)) = self.gsettings_now() {
                m.insert("gtk_theme".into(), json!(t));
                m.insert("gtk_size".into(), json!(s));
            }
            m
        }
        #[cfg(windows)]
        {
            windows::now()
        }
    }

    #[cfg(unix)]
    fn set_unix(&self, hypr: Option<&lum_hypr::Hypr>, name: &str, size: i64) {
        if let Some(h) = hypr
            && let Err(e) = h.request(&format!("setcursor {name} {size}"))
        {
            tracing::warn!("cursor: {e}");
        }
        self.gsettings_set(name, size);
    }

    #[cfg(unix)]
    fn gsettings_now(&self) -> Option<(String, i64)> {
        let exe = self.tools.which("gsettings")?;
        let get = |key: &str| {
            let args = ["get", "org.gnome.desktop.interface", key].map(str::to_owned);
            crate::procs::output(&exe, &args, std::time::Duration::from_secs(5)).ok()
        };
        let theme = get("cursor-theme")?.trim().trim_matches('\'').to_owned();
        let size = get("cursor-size")?.trim().parse().ok()?;
        Some((theme, size))
    }

    #[cfg(unix)]
    fn gsettings_set(&self, theme: &str, size: i64) {
        let Some(exe) = self.tools.which("gsettings") else { return };
        for (key, value) in [("cursor-theme", theme.to_owned()), ("cursor-size", size.to_string())] {
            let args = ["set".to_owned(), "org.gnome.desktop.interface".to_owned(), key.to_owned(), value];
            if let Err(e) = crate::procs::run(&exe, &args, std::time::Duration::from_secs(5)) {
                tracing::warn!("cursor (GTK): {e}");
            }
        }
    }
}

#[cfg(windows)]
mod windows {
    use serde_json::{Map, Value, json};
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE};

    /// The order of the paths in a saved scheme.
    const ROLES: [&str; 17] = [
        "Arrow",
        "Help",
        "AppStarting",
        "Wait",
        "Crosshair",
        "IBeam",
        "NWPen",
        "No",
        "SizeNS",
        "SizeWE",
        "SizeNWSE",
        "SizeNESW",
        "SizeAll",
        "UpArrow",
        "Hand",
        "Pin",
        "Person",
    ];
    const KEY: &str = r"Control Panel\Cursors";

    fn scheme_paths(name: &str) -> Option<Vec<String>> {
        let user = RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{KEY}\Schemes")).ok();
        let system = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\Cursors\Schemes")
            .ok();
        let line: String = [user, system].into_iter().flatten().find_map(|k| k.get_value(name).ok())?;
        Some(line.split(',').map(str::to_owned).collect())
    }

    fn reload() -> Result<(), String> {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SPI_SETCURSORS, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SystemParametersInfoW,
        };
        // SAFETY: SPI_SETCURSORS takes no buffer; the call only tells Windows to load the cursors again.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_SETCURSORS,
                0,
                std::ptr::null_mut(),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        };
        if ok == 0 { Err("Windows did not load the cursors again.".to_owned()) } else { Ok(()) }
    }

    pub fn schemes() -> Vec<String> {
        let user = RegKey::predef(HKEY_CURRENT_USER).open_subkey(format!(r"{KEY}\Schemes")).ok();
        let system = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Control Panel\Cursors\Schemes")
            .ok();
        let mut names: Vec<String> = [user, system]
            .into_iter()
            .flatten()
            .flat_map(|k| k.enum_values().filter_map(Result::ok).map(|(n, _)| n).collect::<Vec<_>>())
            .collect();
        names.sort_by_key(|n| n.to_lowercase());
        names.dedup();
        names
    }

    pub fn now() -> Map<String, Value> {
        let mut m = Map::new();
        let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(KEY, KEY_READ) else {
            return m;
        };
        m.insert("scheme".into(), json!(key.get_value::<String, _>("").unwrap_or_default()));
        let size: u32 = key.get_value("CursorBaseSize").unwrap_or(32);
        m.insert("size".into(), json!(size));
        let paths: Map<String, Value> = ROLES
            .iter()
            .map(|r| ((*r).to_owned(), json!(key.get_value::<String, _>(*r).unwrap_or_default())))
            .collect();
        m.insert("paths".into(), Value::Object(paths));
        m
    }

    pub fn set(scheme: &str, size: i64) -> Result<(), String> {
        let paths =
            scheme_paths(scheme).ok_or_else(|| format!("The cursor scheme {scheme} was not found."))?;
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(KEY, KEY_WRITE)
            .map_err(|e| e.to_string())?;
        key.set_value("", &scheme.to_owned()).map_err(|e| e.to_string())?;
        for (role, path) in ROLES.iter().zip(paths.iter().chain(std::iter::repeat(&String::new()))) {
            key.set_value(*role, path).map_err(|e| e.to_string())?;
        }
        key.set_value("CursorBaseSize", &(size.clamp(32, 256) as u32)).map_err(|e| e.to_string())?;
        reload()
    }

    pub fn restore(before: &Map<String, Value>) -> Result<(), String> {
        let key = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(KEY, KEY_WRITE)
            .map_err(|e| e.to_string())?;
        let scheme = before.get("scheme").and_then(Value::as_str).unwrap_or_default().to_owned();
        key.set_value("", &scheme).map_err(|e| e.to_string())?;
        if let Some(paths) = before.get("paths").and_then(Value::as_object) {
            for (role, path) in paths {
                key.set_value(role, &path.as_str().unwrap_or_default().to_owned())
                    .map_err(|e| e.to_string())?;
            }
        }
        if let Some(size) = before.get("size").and_then(Value::as_u64) {
            key.set_value("CursorBaseSize", &(size as u32)).map_err(|e| e.to_string())?;
        }
        reload()
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use serde_json::json;

    use super::*;

    fn xcursor(pixels: &[u32]) -> Vec<u8> {
        let mut b = Vec::new();
        for v in [u32::from_le_bytes(*XCURSOR_MAGIC), 16, 0x1_0000, 1, IMAGE_TYPE, 24, 28] {
            b.extend(v.to_le_bytes());
        }
        let w = pixels.len() as u32;
        for v in [36, IMAGE_TYPE, 24, 1, w, 1, 0, 0, 50] {
            b.extend(v.to_le_bytes());
        }
        for p in pixels {
            b.extend(p.to_le_bytes());
        }
        b
    }

    fn pixel(b: &[u8], i: usize) -> u32 {
        u32_at(b, 28 + 36 + i * 4).expect("a pixel")
    }

    #[test]
    fn a_dark_cursor_gets_the_colour_and_keeps_its_white_edge() {
        let src = xcursor(&[0xff00_0000, 0xff00_0000, 0xffff_ffff, 0]);
        let out = tint_xcursor(&src, Rgb::from_u32(0x3366cc)).expect("an xcursor");
        assert_eq!(pixel(&out, 0), 0xff33_66cc);
        assert_eq!(pixel(&out, 2), 0xffff_ffff);
        assert_eq!(pixel(&out, 3), 0);
        assert_eq!(out.len(), src.len());
        assert!(tint_xcursor(b"not a cursor", Rgb::from_u32(0)).is_none());
    }

    #[test]
    fn a_light_cursor_gets_the_colour_and_keeps_its_dark_edge() {
        let src = xcursor(&[0xffff_ffff, 0xffff_ffff, 0xff00_0000]);
        let out = tint_xcursor(&src, Rgb::from_u32(0x3366cc)).expect("an xcursor");
        assert_eq!(pixel(&out, 0), 0xff33_66cc);
        assert_eq!(pixel(&out, 2), 0xff00_0000);
    }

    #[test]
    fn the_tinted_copy_is_made_once() {
        let root = tempfile::tempdir().expect("a temp folder");
        let places = Places::under(root.path(), root.path().join("data"));
        let src = places.share.join("icons").join("Plain").join("cursors");
        fs::create_dir_all(&src).expect("folders");
        fs::write(src.join("left_ptr"), xcursor(&[0xff00_0000])).expect("a cursor");
        #[cfg(unix)]
        std::os::unix::fs::symlink("left_ptr", src.join("default")).expect("a link");
        let c = Rgb::from_u32(0x3366cc);
        let name = make_tinted(&places, "Plain", c).expect("made");
        assert_eq!(name, "luminescent-Plain-3366cc");
        let made = places.share.join("icons").join(&name);
        assert_eq!(pixel(&fs::read(made.join("cursors").join("left_ptr")).expect("read"), 0), 0xff33_66cc);
        #[cfg(unix)]
        assert!(fs::read_link(made.join("cursors").join("default")).is_ok());
        assert!(fs::read_to_string(made.join("index.theme")).expect("index").contains("Inherits=Plain"));
        #[cfg(not(windows))]
        {
            let names = installed(&places);
            assert!(names.contains(&"Plain".to_owned()));
            assert!(!names.iter().any(|n| n.starts_with("luminescent-")));
        }
        assert!(make_tinted(&places, "Missing", c).is_err());
    }

    // on Windows the writer is the registry of whoever runs the tests, so this runs on Linux only
    #[cfg(unix)]
    #[test]
    fn a_theme_without_a_cursor_puts_nothing_back_until_one_was_set() {
        let root = tempfile::tempdir().expect("a temp folder");
        let places = Places::under(root.path(), root.path().join("data"));
        let cursor = Cursor::new(places, Tools::in_dirs(Vec::new()));
        assert_eq!(cursor.apply(None, None, &Map::new()), Ok(None));
        let before = Map::from_iter([("theme".to_owned(), json!("Adwaita")), ("size".to_owned(), json!(24))]);
        assert_eq!(cursor.apply(None, None, &before), Ok(Some(Map::new())));
        let want = wanted(Some(&json!({"theme": "Adwaita", "size": 32}))).expect("a cursor");
        assert_eq!(cursor.apply(None, Some(&want), &before), Ok(None));
        assert_eq!(want.size, 32);
    }
}
