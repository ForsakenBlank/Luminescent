//! cava's colours per theme: the `[color]` section of `~/.config/cava/config`. Only the keys a theme sets are
//! touched (every other line stays as it is), cava's config is copied to `data/desktop-backups` before the first
//! change, and what the keys said before is remembered so a theme without cava colours puts them back. A running
//! cava is told with SIGUSR2, which makes it read its colours again.

use std::fs;
use std::path::PathBuf;

use lum_theme::{Palette, Rgb, Role, tones};
use serde_json::{Map, Value, json};

use crate::caelestia::{backup_into, replace_file};
use crate::places::Places;

/// The most colours cava takes in a gradient.
pub const MAX_STEPS: i64 = 8;

/// The keys of `[color]` a theme may set.
const KEYS: [&str; 12] = [
    "background",
    "foreground",
    "gradient",
    "gradient_count",
    "gradient_color_1",
    "gradient_color_2",
    "gradient_color_3",
    "gradient_color_4",
    "gradient_color_5",
    "gradient_color_6",
    "gradient_color_7",
    "gradient_color_8",
];

pub fn config_file(places: &Places) -> PathBuf {
    places.config.join("cava").join("config")
}

fn quoted(c: Rgb) -> String {
    format!("'{}'", c.hex().to_lowercase())
}

/// What a theme's `cava` key asks for, as `[color]` values: `{"on": true, "steps": 0 to 8, "background": bool}`.
/// The bars take the theme's accent; with steps they run from its muted accent at the bottom to its accent text
/// at the top. `None` when the theme leaves cava alone.
pub fn wanted(theme: Option<&Value>, palette: &Palette) -> Option<Vec<(&'static str, String)>> {
    let d = theme?.as_object()?;
    if !d.get("on").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let mut out = vec![("foreground", quoted(palette.get(Role::Primary)))];
    if d.get("background").and_then(Value::as_bool).unwrap_or(false) {
        out.push(("background", quoted(palette.get(Role::BgBase))));
    }
    let steps = d.get("steps").and_then(Value::as_i64).unwrap_or(0).clamp(0, MAX_STEPS);
    if steps >= 2 {
        out.push(("gradient", "1".to_owned()));
        out.push(("gradient_count", steps.to_string()));
        let stops =
            [palette.get(Role::PrimaryMuted), palette.get(Role::Primary), palette.get(Role::PrimaryText)];
        for i in 0..steps {
            let t = i as f64 / (steps - 1) as f64 * 2.0;
            let (a, b, f) = if t <= 1.0 { (stops[0], stops[1], t) } else { (stops[1], stops[2], t - 1.0) };
            out.push((KEYS[4 + i as usize], quoted(tones::mix(a, b, f))));
        }
    } else {
        out.push(("gradient", "0".to_owned()));
    }
    Some(out)
}

fn key_of(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if t.starts_with([';', '#', '[']) {
        return None;
    }
    let (key, _) = t.split_once('=')?;
    Some(key.trim())
}

/// The `[color]` section's lines as (start, end) indexes, the header included; `None` when there is none.
fn section(lines: &[String]) -> Option<(usize, usize)> {
    let start = lines.iter().position(|l| l.trim().eq_ignore_ascii_case("[color]"))?;
    let end = lines[start + 1..]
        .iter()
        .position(|l| l.trim_start().starts_with('['))
        .map_or(lines.len(), |i| start + 1 + i);
    Some((start, end))
}

/// The value `key` has in `[color]`, `None` when it is not set there.
pub fn value_of(text: &str, key: &str) -> Option<String> {
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let (start, end) = section(&lines)?;
    lines[start + 1..end]
        .iter()
        .find(|l| key_of(l) == Some(key))
        .and_then(|l| l.split_once('=').map(|(_, v)| v.trim().to_owned()))
}

/// `text` with each key set (`Some`) or taken out (`None`) in `[color]`, which is added when missing.
pub fn with_values(text: &str, values: &[(String, Option<String>)]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if section(&lines).is_none() {
        if lines.last().is_some_and(|l| !l.trim().is_empty()) {
            lines.push(String::new());
        }
        lines.push("[color]".to_owned());
    }
    for (key, value) in values {
        let (start, end) = section(&lines).expect("the section was just made sure of");
        let at = (start + 1..end).find(|i| key_of(&lines[*i]) == Some(key.as_str()));
        match (at, value) {
            (Some(i), Some(v)) => lines[i] = format!("{key} = {v}"),
            (Some(i), None) => {
                lines.remove(i);
            }
            (None, Some(v)) => {
                // after the last setting of the section, before the blank lines that end it
                let mut put = end;
                while put > start + 1 && lines[put - 1].trim().is_empty() {
                    put -= 1;
                }
                lines.insert(put, format!("{key} = {v}"));
            }
            (None, None) => {}
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

/// What happened to cava's config.
#[derive(Debug, Clone, PartialEq)]
pub enum Done {
    Nothing,
    /// The new memory of what the keys said before (`ui.cava_before`); empty when nothing is changed any more.
    Remember(Map<String, Value>),
}

/// Gives cava the theme's colours, or puts back what was there before when `want` is `None`. `before` is
/// `ui.cava_before`: the keys a theme changed, each with its old value (`null` when it was not set).
pub fn apply(
    places: &Places,
    want: Option<&[(&'static str, String)]>,
    before: &Map<String, Value>,
) -> Result<Done, String> {
    let path = config_file(places);
    let Ok(text) = fs::read_to_string(&path) else {
        // cava writes its config the first time it runs; without one there is nothing to colour
        return Ok(if before.is_empty() { Done::Nothing } else { Done::Remember(Map::new()) });
    };
    let mut memory = before.clone();
    let mut values: Vec<(String, Option<String>)> = Vec::new();
    match want {
        Some(want) => {
            for (key, value) in want {
                if !memory.contains_key(*key) {
                    memory.insert((*key).to_owned(), value_of(&text, key).map_or(Value::Null, |v| json!(v)));
                }
                values.push(((*key).to_owned(), Some(value.clone())));
            }
            // keys an earlier theme set that this one does not go back to what they were
            for (key, old) in before.iter().filter(|(k, _)| !want.iter().any(|(w, _)| w == k)) {
                values.push((key.clone(), old.as_str().map(str::to_owned)));
                memory.shift_remove(key);
            }
        }
        None => {
            for (key, old) in before {
                values.push((key.clone(), old.as_str().map(str::to_owned)));
            }
            memory.clear();
        }
    }
    let new = with_values(&text, &values);
    if new != text {
        backup_into(&places.desktop_backups(), &path)
            .map_err(|e| format!("Could not copy cava's config: {e}"))?;
        replace_file(&path, &new).map_err(|e| format!("Could not write cava's config: {e}"))?;
        if places.signal_programs {
            #[cfg(unix)]
            crate::procs::signal_named("cava", libc::SIGUSR2);
        }
    }
    Ok(if memory == *before { Done::Nothing } else { Done::Remember(memory) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_change_in_place_and_others_stay() {
        let text = "[general]\nframerate = 60\n\n[color]\n; background = default\nforeground = 'red'\n\n[smoothing]\nnoise_reduction = 77\n";
        let out = with_values(
            text,
            &[("foreground".into(), Some("'#ff0000'".into())), ("gradient".into(), Some("1".into()))],
        );
        assert_eq!(
            out,
            "[general]\nframerate = 60\n\n[color]\n; background = default\nforeground = '#ff0000'\ngradient = 1\n\n[smoothing]\nnoise_reduction = 77\n"
        );
        assert_eq!(value_of(&out, "foreground").as_deref(), Some("'#ff0000'"));
        assert_eq!(value_of(&out, "background"), None);
        let back =
            with_values(&out, &[("foreground".into(), Some("'red'".into())), ("gradient".into(), None)]);
        assert_eq!(back, text);
    }

    #[test]
    fn a_config_without_colours_gets_a_section() {
        let out = with_values("[general]\nbars = 0", &[("foreground".into(), Some("'#112233'".into()))]);
        assert_eq!(out, "[general]\nbars = 0\n\n[color]\nforeground = '#112233'\n");
    }

    #[test]
    fn the_gradient_runs_through_the_accent() {
        let p = Palette::dark();
        let want = wanted(Some(&json!({"on": true, "steps": 3})), &p).expect("on");
        let get = |k: &str| want.iter().find(|(w, _)| *w == k).map(|(_, v)| v.clone());
        assert_eq!(get("gradient_count").as_deref(), Some("3"));
        assert_eq!(get("gradient_color_2"), Some(quoted(p.get(Role::Primary))));
        assert!(wanted(Some(&json!({"on": false})), &p).is_none());
        assert!(wanted(None, &p).is_none());
    }
}
