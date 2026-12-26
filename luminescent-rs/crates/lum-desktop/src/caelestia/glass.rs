//! See-through windows: per app how see-through it is when focused and when not, whether what is behind gets
//! blurred, plus an opacity for every other app and Hyprland's blur strength. These are window rules Luminescent
//! adds while it runs (nothing is written to the Hyprland config); a config reload takes them away and they are
//! sent again. The blur and the opacity of every app are Hyprland's own options, changed for this session only.

use serde_json::{Map, Value, json};
#[cfg(unix)]
use {lum_hypr::Hypr, lum_hypr::lua::lstr, std::collections::BTreeMap, std::sync::Mutex};

/// One app's rule: `{"cls", "active", "inactive", "blur"}`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub cls: String,
    pub active: f64,
    pub inactive: f64,
    pub blur: bool,
}

impl Rule {
    pub fn from_value(v: &Value) -> Option<Rule> {
        let o = v.as_object()?;
        let cls = o.get("cls")?.as_str()?.to_owned();
        if cls.is_empty() {
            return None;
        }
        let number = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(1.0);
        Some(Rule {
            cls,
            active: number("active"),
            inactive: number("inactive"),
            blur: lum_theme::theme::truthy(o.get("blur").or(Some(&json!(true)))),
        })
    }

    pub fn to_value(&self) -> Value {
        json!({"cls": self.cls, "active": self.active, "inactive": self.inactive, "blur": self.blur})
    }
}

/// What the theme says about glass, and the settings under Caelestia & Glass.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    pub rules: Vec<Rule>,
    /// Opacity of every app without a rule: focused, unfocused; 0 is Hyprland's own.
    pub all_active: f64,
    pub all_inactive: f64,
    pub blur_size: i64,
    pub blur_passes: i64,
    /// The active theme's `glass` key: its numbers win over the settings.
    pub theme: Map<String, Value>,
}

impl Settings {
    fn theme_number(&self, key: &str) -> Option<f64> {
        self.theme.get(key).filter(|v| !v.is_boolean()).and_then(Value::as_f64)
    }

    /// Focused and unfocused opacity for every app without a rule of its own.
    pub fn every_app(&self) -> (f64, f64) {
        let (a, i) = (self.theme_number("active"), self.theme_number("inactive"));
        if a.is_some() || i.is_some() {
            return (a.unwrap_or(1.0), i.unwrap_or(1.0));
        }
        (self.all_active, self.all_inactive)
    }

    #[cfg(unix)]
    pub(crate) fn blur(&self) -> (i64, i64) {
        let size = self.theme_number("blur_size").map_or(self.blur_size, |n| n as i64);
        let passes = self.theme_number("blur_passes").map_or(self.blur_passes, |n| n as i64);
        (size, passes)
    }
}

/// The Lua that replaces our glass rules with `rules`.
#[cfg(unix)]
fn rules_lua(rules: &[Rule]) -> String {
    let mut parts = vec![
        "LUMI = LUMI or {} for _, r in pairs(LUMI.glass or {}) do pcall(function() r:set_enabled(false) end) end \
         LUMI.glass = {}"
            .to_owned(),
    ];
    for r in rules {
        let a = r.active.clamp(0.05, 1.0);
        let i = r.inactive.clamp(0.05, 1.0);
        let cls = format!("^({})$", r.cls.replace('\\', "\\\\"));
        let no_blur = if r.blur { "false" } else { "true" };
        parts.push(format!(
            "LUMI.glass[#LUMI.glass + 1] = hl.window_rule({{ match = {{ class = {} }}, opacity = {}, no_blur = {no_blur} }})",
            lstr(&cls),
            lstr(&format!("{a:.2} {i:.2}")),
        ));
    }
    parts.join(" ")
}

/// Decoration options as a Lua table: `blur.size` becomes `{ blur = { size = 8 } }`.
#[cfg(unix)]
fn decoration_lua(values: &BTreeMap<String, f64>) -> String {
    let mut groups: BTreeMap<String, Vec<(String, f64)>> = BTreeMap::new();
    let mut flat: Vec<(String, f64)> = Vec::new();
    for (name, v) in values {
        match name.split_once('.') {
            Some((group, leaf)) => groups.entry(group.to_owned()).or_default().push((leaf.to_owned(), *v)),
            None => flat.push((name.clone(), *v)),
        }
    }
    let number = |v: f64| if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") };
    let mut items: Vec<String> = flat.iter().map(|(k, v)| format!("{k} = {}", number(*v))).collect();
    for (group, leaves) in groups {
        let inner: Vec<String> = leaves.iter().map(|(k, v)| format!("{k} = {}", number(*v))).collect();
        items.push(format!("{group} = {{ {} }}", inner.join(", ")));
    }
    format!("hl.config({{ decoration = {{ {} }} }})", items.join(", "))
}

#[cfg(unix)]
#[derive(Debug, Default)]
pub struct Glass {
    /// Each decoration option as Hyprland had it before glass changed it.
    original: Mutex<BTreeMap<String, f64>>,
}

#[cfg(unix)]
impl Glass {
    /// Hyprland reloaded its config, so the options are its own again.
    pub fn forget(&self) {
        if let Ok(mut o) = self.original.lock() {
            o.clear();
        }
    }

    /// What an earlier run remembered and could not put back.
    pub fn remember(&self, original: BTreeMap<String, f64>) {
        if let Ok(mut o) = self.original.lock() {
            *o = original;
        }
    }

    pub fn remembered(&self) -> BTreeMap<String, f64> {
        self.original.lock().map(|o| o.clone()).unwrap_or_default()
    }

    fn option(hypr: &Hypr, name: &str) -> Option<f64> {
        let reply = hypr.request(&format!("j/getoption decoration:{}", name.replace('.', ":"))).ok()?;
        let d: Value = serde_json::from_str(&reply).ok()?;
        d.get("float").or_else(|| d.get("int")).and_then(Value::as_f64)
    }

    /// Changes Hyprland decoration options for this session, remembering what they were so they can go back.
    /// `None` puts the remembered value back (Hyprland's own).
    fn set_decoration(&self, hypr: &Hypr, values: &[(&str, Option<f64>)]) -> Result<(), String> {
        let mut original = self.original.lock().map_err(|e| e.to_string())?;
        let mut out = BTreeMap::new();
        for (name, v) in values {
            match v {
                None => {
                    if let Some(was) = original.remove(*name) {
                        out.insert((*name).to_owned(), was);
                    }
                }
                Some(v) => {
                    if !original.contains_key(*name) {
                        let Some(was) = Self::option(hypr, name) else { continue };
                        original.insert((*name).to_owned(), was);
                    }
                    out.insert((*name).to_owned(), *v);
                }
            }
        }
        if out.is_empty() {
            return Ok(());
        }
        hypr.lua(&decoration_lua(&out))
    }

    /// Replaces our glass window rules with the ones in `s`; `off` takes them all away.
    pub fn apply(&self, hypr: &Hypr, s: &Settings, off: bool) -> Result<(), String> {
        let rules: &[Rule] = if off { &[] } else { &s.rules };
        hypr.lua(&rules_lua(rules)).map_err(|e| format!("Hyprland did not take the window rules: {e}"))?;
        let (size, passes) = s.blur();
        let (active, inactive) = if off { (0.0, 0.0) } else { s.every_app() };
        let some = |v: f64| (v != 0.0).then_some(v);
        let round = |v: f64| some((v * 100.0).round() / 100.0);
        self.set_decoration(
            hypr,
            &[
                ("blur.size", if off { None } else { some(size as f64) }),
                ("blur.passes", if off { None } else { some(passes as f64) }),
                ("active_opacity", round(active)),
                ("inactive_opacity", round(inactive)),
            ],
        )
        .map_err(|e| {
            format!("The window rules are on, but Hyprland did not take the blur or every app's opacity: {e}")
        })
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn rules_are_clamped_and_escaped() {
        let r = Rule { cls: "my\\app".into(), active: 2.0, inactive: 0.0, blur: false };
        let lua = rules_lua(&[r]);
        assert!(lua.contains(r#"class = "^(my\\\\app)$""#), "{lua}");
        assert!(lua.contains(r#"opacity = "1.00 0.05""#));
        assert!(lua.contains("no_blur = true"));
    }

    #[test]
    fn decoration_options_are_grouped() {
        let mut v = BTreeMap::new();
        v.insert("blur.size".to_owned(), 8.0);
        v.insert("blur.passes".to_owned(), 2.0);
        v.insert("active_opacity".to_owned(), 0.9);
        assert_eq!(
            decoration_lua(&v),
            "hl.config({ decoration = { active_opacity = 0.9, blur = { passes = 2, size = 8 } } })"
        );
    }

    #[test]
    fn the_theme_wins_over_the_settings() {
        let mut s = Settings { all_active: 0.8, all_inactive: 0.7, blur_size: 4, ..Settings::default() };
        assert_eq!(s.every_app(), (0.8, 0.7));
        s.theme = json!({"active": 0.95, "blur_size": 10}).as_object().cloned().unwrap_or_default();
        assert_eq!(s.every_app(), (0.95, 1.0));
        assert_eq!(s.blur(), (10, 0));
    }
}
