//! A theme's window borders in Hyprland (`core/hypr.py`'s `set_borders`): the active colour or a gradient of two,
//! and the inactive colour. What Hyprland had before is remembered so a theme without borders puts it back;
//! a config reload brings the config's own borders back by itself, so the memory is dropped then.

use std::collections::BTreeMap;
use std::sync::Mutex;

use lum_hypr::Hypr;
use lum_hypr::lua::lstr;
use serde_json::{Map, Value};

const OPTIONS: [&str; 2] = ["col.active_border", "col.inactive_border"];

/// `#RRGGBB` as Hyprland's `rgba(rrggbbff)`.
fn rgba(hex: &str) -> String {
    let digits: String = hex.trim_start_matches('#').chars().take(6).collect();
    format!("rgba({}ff)", digits.to_lowercase())
}

fn gradient(colours: &[String], angle: i64) -> String {
    let list: Vec<String> = colours.iter().map(|c| lstr(c)).collect();
    format!("{{ colors = {{ {} }}, angle = {angle} }}", list.join(", "))
}

/// Hyprland's own `aarrggbb aarrggbb 45deg` back into a Lua gradient.
fn from_gradient(text: &str) -> Option<String> {
    let mut colours = Vec::new();
    let mut angle = 0;
    for part in text.split_whitespace() {
        if let Some(deg) = part.strip_suffix("deg") {
            angle = deg.parse::<f64>().map_or(angle, |a| a as i64);
        } else if part.len() == 8 {
            colours.push(format!("rgba({}{})", &part[2..], &part[..2]));
        }
    }
    (!colours.is_empty()).then(|| gradient(&colours, angle))
}

fn text(b: &Map<String, Value>, key: &str) -> Option<String> {
    b.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()).map(str::to_owned)
}

#[derive(Debug, Default)]
pub struct Borders {
    /// Each option as Hyprland had it before a theme changed it.
    before: Mutex<BTreeMap<&'static str, String>>,
}

impl Borders {
    /// What an earlier run remembered and could not put back.
    pub fn remember(&self, before: &BTreeMap<String, String>) {
        if let Ok(mut own) = self.before.lock() {
            for name in OPTIONS {
                if let Some(was) = before.get(name) {
                    own.insert(name, was.clone());
                }
            }
        }
    }

    pub fn remembered(&self) -> BTreeMap<String, String> {
        let own = self.before.lock().map(|b| b.clone()).unwrap_or_default();
        own.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
    }
}

impl Borders {
    /// Hyprland reloaded its config, so the borders are the config's own again.
    pub fn forget(&self) {
        if let Ok(mut before) = self.before.lock() {
            before.clear();
        }
    }

    fn now(hypr: &Hypr, option: &str) -> String {
        let reply = hypr.request(&format!("j/getoption general:{option}")).unwrap_or_default();
        let value: Value = serde_json::from_str(&reply).unwrap_or(Value::Null);
        value["gradient"].as_str().unwrap_or_default().to_owned()
    }

    /// Gives Hyprland the borders `wanted` describes (`active`, `active2` for a gradient, `angle`, `inactive`).
    /// `None` or an empty map puts back what was there before.
    pub fn set(&self, hypr: &Hypr, wanted: Option<&Map<String, Value>>) -> Result<(), String> {
        if !hypr.available() {
            return Ok(());
        }
        let empty = Map::new();
        let b = wanted.unwrap_or(&empty);
        let mut want: BTreeMap<&str, String> = BTreeMap::new();
        if let Some(active) = text(b, "active") {
            let mut colours = vec![rgba(&active)];
            colours.extend(text(b, "active2").map(|c| rgba(&c)));
            let angle = b
                .get("angle")
                .and_then(|a| a.as_i64().or_else(|| a.as_f64().map(|f| f as i64)))
                .unwrap_or(45);
            want.insert(OPTIONS[0], gradient(&colours, angle));
        }
        if let Some(inactive) = text(b, "inactive") {
            want.insert(OPTIONS[1], gradient(&[rgba(&inactive)], 0));
        }
        let mut before = self.before.lock().map_err(|e| e.to_string())?;
        let mut out: Vec<(&str, String)> = Vec::new();
        for name in OPTIONS {
            if let Some(value) = want.remove(name) {
                if !before.contains_key(name) {
                    let was = Self::now(hypr, name);
                    if was.is_empty() {
                        continue;
                    }
                    before.insert(name, was);
                }
                out.push((name, value));
            } else if let Some(was) = before.remove(name)
                && let Some(back) = from_gradient(&was)
            {
                out.push((name, back));
            }
        }
        if out.is_empty() {
            return Ok(());
        }
        let col: Vec<String> = out
            .iter()
            .map(|(k, v)| format!("{} = {v}", k.split_once('.').map_or(*k, |(_, leaf)| leaf)))
            .collect();
        hypr.lua(&format!("hl.config({{ general = {{ col = {{ {} }} }} }})", col.join(", ")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_and_gradients_read_like_hyprland_writes_them() {
        assert_eq!(rgba("#7B6CF6"), "rgba(7b6cf6ff)");
        assert_eq!(
            from_gradient("ff112233 80445566 90deg").as_deref(),
            Some(r#"{ colors = { "rgba(112233ff)", "rgba(44556680)" }, angle = 90 }"#)
        );
        assert_eq!(from_gradient(""), None);
    }
}
