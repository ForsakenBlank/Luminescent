//! `~/.local/state/caelestia/scheme.json`: the colours Caelestia draws with, one flat value per colour role.

use std::fs;
use std::path::PathBuf;

use lum_core::pyjson::{self, Style};
use serde_json::{Map, Value};

use super::{backup, replace_file, state_dir};
use crate::places::Places;

pub fn path(places: &Places) -> PathBuf {
    state_dir(places).join("scheme.json")
}

/// `#rgb`, `#rrggbb` or `#rrggbbaa`.
pub fn is_colour(v: &str) -> bool {
    v.starts_with('#') && matches!(v.len(), 4 | 7 | 9) && v[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// A JSON value that is a colour, with or without its `#`, as `#...`.
fn hashed(v: &Value) -> Option<String> {
    let text = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let text = if text.starts_with('#') { text } else { format!("#{text}") };
    is_colour(&text).then_some(text)
}

/// scheme.json as it is (`None` when there is none or it can not be read).
pub fn file(places: &Places) -> Option<Map<String, Value>> {
    let text = fs::read_to_string(path(places)).ok()?;
    match serde_json::from_str::<Value>(&text).ok()? {
        Value::Object(map) => Some(map),
        _ => None,
    }
}

/// The part of the file that holds the colours.
fn colours_of(d: &Map<String, Value>) -> &Map<String, Value> {
    for key in ["colours", "colors"] {
        if let Some(Value::Object(c)) = d.get(key) {
            return c;
        }
    }
    d
}

fn colours_of_mut(d: &mut Map<String, Value>) -> &mut Map<String, Value> {
    let key = ["colours", "colors"].into_iter().find(|k| matches!(d.get(*k), Some(Value::Object(_))));
    match key {
        Some(k) => match d.get_mut(k) {
            Some(Value::Object(c)) => c,
            _ => unreachable!("the key was checked to hold an object"),
        },
        None => d,
    }
}

/// The colours of Caelestia's current scheme, `[]` when there is none.
pub fn colours(places: &Places) -> Vec<(String, String)> {
    let Some(d) = file(places) else { return Vec::new() };
    colours_of(&d).iter().filter_map(|(k, v)| Some((k.clone(), hashed(v)?))).collect()
}

/// "name / flavour / mode" of a scheme.json, the key colours are saved under for that scheme.
pub fn scheme_id(d: Option<&Map<String, Value>>) -> String {
    let Some(d) = d else { return String::new() };
    let parts: Vec<&str> = ["name", "flavour", "mode"]
        .iter()
        .filter_map(|k| d.get(*k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .collect();
    if parts.is_empty() { "scheme".to_owned() } else { parts.join(" / ") }
}

/// Puts `changes` into scheme.json the way it already writes colours (with or without the `#`). A copy of the
/// old file goes to the backups first.
pub fn write_colours(places: &Places, changes: &[(String, String)]) -> Result<(), String> {
    write(places, changes, true)
}

/// The same without a copy: more changes on top of ones just written, as a live preview makes them. A copy of each
/// would push the older ones out of the backups.
pub fn write_more_colours(places: &Places, changes: &[(String, String)]) -> Result<(), String> {
    write(places, changes, false)
}

fn write(places: &Places, changes: &[(String, String)], copy: bool) -> Result<(), String> {
    let mut d =
        file(places).ok_or("Caelestia's scheme.json was not found (is Caelestia installed and running?).")?;
    let cols = colours_of_mut(&mut d);
    let with_hash = cols.values().any(|v| v.as_str().is_some_and(|s| s.starts_with('#')));
    for (k, v) in changes {
        if cols.contains_key(k) && is_colour(v) {
            let text = if with_hash { v.clone() } else { v.trim_start_matches('#').to_lowercase() };
            cols.insert(k.clone(), Value::String(text));
        }
    }
    let path = path(places);
    if copy {
        backup(places, &path).map_err(|e| format!("Could not write scheme.json: {e}"))?;
    }
    let text = pyjson::to_string(&Value::Object(d), Style::COMPACT);
    replace_file(&path, &text).map_err(|e| format!("Could not write scheme.json: {e}"))
}

/// The wallpaper Caelestia shows, `None` when it can not tell.
pub fn wallpaper(places: &Places) -> Option<PathBuf> {
    let dir = state_dir(places);
    for name in ["wallpaper/path.txt", "wallpaper/last.txt"] {
        if let Ok(text) = fs::read_to_string(dir.join(name)) {
            let p = PathBuf::from(text.trim());
            if !text.trim().is_empty() && p.is_file() {
                return Some(p);
            }
        }
    }
    fs::canonicalize(dir.join("wallpaper").join("current")).ok()
}
