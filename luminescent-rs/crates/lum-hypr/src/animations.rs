//! How Hyprland moves things: the speed, the curve and the style of each kind of animation, read from what it has now and
//! changed with `hl.animation` and `hl.curve`. Like every option set that way it lasts until the config is read again.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use crate::lua::lstr;
use crate::workspaces::slide_parts;

/// Hyprland's name of the animation, ours, and the styles it knows (the first one is how it comes).
pub const KINDS: [(&str, &str, &[&str]); 7] = [
    ("windowsIn", "Windows opening", &["", "popin 80%", "popin 92%", "slide", "gnomed"]),
    ("windowsOut", "Windows closing", &["", "popin 80%", "popin 92%", "slide", "gnomed"]),
    ("windowsMove", "Windows moving", &[""]),
    ("fade", "Fading in and out", &[""]),
    (
        "workspaces",
        "Going to another workspace",
        &["slide", "slidevert", "fade", "slidefade 20%", "slidefadevert 20%"],
    ),
    ("layers", "Bars, menus and overlays", &["", "slide", "popin 80%", "fade"]),
    ("border", "The colour of the border", &[""]),
];

/// The two handles of a curve from (0, 0) to (1, 1). The second number of each can go past the end, which bounces.
pub type Curve = [f64; 4];

#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    pub on: bool,
    /// How long it takes in tenths of a second, which is what Hyprland calls speed.
    pub tenths: f64,
    pub curve: Curve,
    pub style: String,
}

impl Default for Motion {
    fn default() -> Motion {
        Motion { on: true, tenths: 8.0, curve: [0.0, 0.75, 0.15, 1.0], style: String::new() }
    }
}

impl Motion {
    pub fn read(v: &Value) -> Option<Motion> {
        let numbers: Vec<f64> = v["curve"].as_array()?.iter().filter_map(Value::as_f64).collect();
        Some(
            Motion {
                on: v["on"].as_bool().unwrap_or(true),
                tenths: v["tenths"].as_f64()?,
                curve: numbers.try_into().ok()?,
                style: v["style"].as_str().unwrap_or_default().to_owned(),
            }
            .tidy(),
        )
    }

    pub fn write(&self) -> Value {
        json!({"on": self.on, "tenths": self.tenths, "curve": self.curve, "style": self.style})
    }

    /// Within what Hyprland takes.
    #[must_use]
    pub fn tidy(mut self) -> Motion {
        let round = |n: f64| (n * 100.0).round() / 100.0;
        self.tenths = (self.tenths.clamp(0.5, 30.0) * 10.0).round() / 10.0;
        for (i, n) in self.curve.iter_mut().enumerate() {
            *n = round(if i % 2 == 0 { n.clamp(0.0, 1.0) } else { n.clamp(-1.0, 2.0) });
        }
        self
    }

    /// How far it is after `t` of its time (both from 0 to 1).
    pub fn at(&self, t: f64) -> f64 {
        let [x1, y1, x2, y2] = self.curve;
        let along = |a: f64, b: f64, s: f64| {
            let r = 1.0 - s;
            3.0 * r * r * s * a + 3.0 * r * s * s * b + s * s * s
        };
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..24 {
            let mid = (low + high) / 2.0;
            if along(x1, x2, mid) < t { low = mid } else { high = mid }
        }
        along(y1, y2, (low + high) / 2.0)
    }
}

/// Some of the kinds, by Hyprland's name.
pub type Set = BTreeMap<String, Motion>;

pub fn read_set(v: &Value) -> Set {
    let known = |leaf: &str| KINDS.iter().any(|k| k.0 == leaf);
    let all = v.as_object().into_iter().flatten().filter(|(leaf, _)| known(leaf));
    all.filter_map(|(leaf, v)| Some((leaf.clone(), Motion::read(v)?))).collect()
}

pub fn write_set(set: &Set) -> Value {
    Value::Object(set.iter().map(|(leaf, m)| (leaf.clone(), m.write())).collect())
}

/// Ready-made ones: name, what it is like, and what each kind does.
pub fn presets() -> Vec<(&'static str, &'static str, Set)> {
    type Row = (&'static str, f64, Curve, &'static str);
    let set = |rows: [Row; 7]| -> Set {
        rows.into_iter()
            .map(|(leaf, tenths, curve, style)| {
                (leaf.into(), Motion { on: true, tenths, curve, style: style.into() })
            })
            .collect()
    };
    let (out, quick, bounce) = ([0.22, 1.0, 0.36, 1.0], [0.2, 0.9, 0.1, 1.0], [0.34, 1.4, 0.5, 1.0]);
    let (arrive, leave, standard) = ([0.05, 0.7, 0.1, 1.0], [0.3, 0.0, 0.8, 0.15], [0.2, 0.0, 0.0, 1.0]);
    let still = |mut set: Set| {
        set.values_mut().for_each(|m| m.on = false);
        set
    };
    let smooth = set([
        ("windowsIn", 5.0, out, "popin 80%"),
        ("windowsOut", 4.0, out, "popin 80%"),
        ("windowsMove", 5.0, out, ""),
        ("fade", 5.0, out, ""),
        ("workspaces", 5.0, out, "slide"),
        ("layers", 4.0, out, "fade"),
        ("border", 8.0, out, ""),
    ]);
    vec![
        ("Smooth", "Slows down softly at the end", smooth.clone()),
        (
            "Snappy",
            "Short, and there at once",
            set([
                ("windowsIn", 2.5, quick, "popin 92%"),
                ("windowsOut", 2.0, quick, "popin 92%"),
                ("windowsMove", 2.5, quick, ""),
                ("fade", 2.0, quick, ""),
                ("workspaces", 2.5, quick, "slide"),
                ("layers", 2.0, quick, "fade"),
                ("border", 3.0, quick, ""),
            ]),
        ),
        (
            "Bouncy",
            "Goes a little past where it stops",
            set([
                ("windowsIn", 5.0, bounce, "popin 80%"),
                ("windowsOut", 4.0, out, "popin 80%"),
                ("windowsMove", 5.0, bounce, ""),
                ("fade", 4.0, out, ""),
                ("workspaces", 5.0, [0.3, 1.15, 0.45, 1.0], "slide"),
                ("layers", 4.0, bounce, "popin 80%"),
                ("border", 6.0, out, ""),
            ]),
        ),
        (
            "Caelestia",
            "The curves its shell moves with",
            set([
                ("windowsIn", 5.0, arrive, "popin 80%"),
                ("windowsOut", 3.0, leave, "popin 80%"),
                ("windowsMove", 6.0, standard, ""),
                ("fade", 6.0, standard, ""),
                ("workspaces", 5.0, standard, "slide"),
                ("layers", 5.0, arrive, "slide"),
                ("border", 6.0, standard, ""),
            ]),
        ),
        ("None", "Everything is there at once", still(smooth)),
    ]
}

/// What Hyprland has, from its answer to `animations`: the animations, and the curves by name.
pub fn now(reply: &Value) -> Set {
    let list = |i: usize| reply.get(i).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    // one that is not set itself does as the one it belongs to
    let find = |leaf: &str| {
        let parents = match leaf {
            "windowsIn" | "windowsOut" | "windowsMove" => [leaf, "windows", "global"],
            _ => [leaf, "global", "global"],
        };
        let set =
            |name: &&str| list(0).iter().find(|a| a["name"] == **name && a["overridden"] != json!(false));
        parents.iter().find_map(set).or_else(|| list(0).iter().find(|a| a["name"] == leaf))
    };
    let curve = |name: &str| -> Curve {
        let named = list(1).iter().find(|c| c["name"] == name);
        let number = |k: &str| named.and_then(|c| c[k].as_f64());
        match (number("X0"), number("Y0"), number("X1"), number("Y1")) {
            (Some(a), Some(b), Some(c), Some(d)) => [a, b, c, d],
            _ if name == "linear" => [0.0, 0.0, 1.0, 1.0],
            _ => Motion::default().curve,
        }
    };
    KINDS
        .iter()
        .filter_map(|(leaf, _, styles)| {
            let a = find(leaf)?;
            let style = a["style"].as_str().unwrap_or_default();
            let motion = Motion {
                on: a["enabled"].as_bool().unwrap_or(true),
                tenths: a["speed"].as_f64().filter(|s| *s > 0.0).unwrap_or(8.0),
                curve: curve(a["bezier"].as_str().unwrap_or("default")),
                style: if style.is_empty() { styles[0].to_owned() } else { style.to_owned() },
            };
            Some(((*leaf).to_owned(), motion.tidy()))
        })
        .collect()
}

/// The Lua that sets them, each with a curve of its own.
pub fn lua(set: &Set) -> String {
    let mut out = String::new();
    for (leaf, m) in set {
        let name = lstr(&format!("luminescent_{leaf}"));
        let [a, b, c, d] = m.curve;
        out.push_str(&format!(
            "hl.curve({name}, {{ type = \"bezier\", points = {{ {{ {a}, {b} }}, {{ {c}, {d} }} }} }}) "
        ));
        let style = if m.style.is_empty() { String::new() } else { format!(", style = {}", lstr(&m.style)) };
        let table = format!(
            "{{ leaf = {}, enabled = {}, speed = {}, bezier = {name}{style} }}",
            lstr(leaf),
            m.on,
            m.tenths
        );
        out.push_str(&format!("hl.animation({table}) "));
        if leaf == "workspaces" {
            // the workspace sets slide each way in your own style, and put it back after
            let (kind, part) = slide_parts(&m.style);
            out.push_str(&format!(
                "if LUMI and LUMI.ws then LUMI.ws.anim = {table} LUMI.ws.kind = {} LUMI.ws.perc = {} end ",
                lstr(kind),
                lstr(&part)
            ));
        }
    }
    out.trim_end().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_hyprland_has_is_read_with_its_parents_and_curves() {
        let reply = json!([
            [
                {"name": "global", "overridden": true, "enabled": true, "speed": 10.0, "bezier": "default", "style": ""},
                {"name": "windows", "overridden": true, "enabled": true, "speed": 4.79, "bezier": "easeOut", "style": ""},
                {"name": "windowsIn", "overridden": true, "enabled": true, "speed": 4.1, "bezier": "easeOut",
                    "style": "popin 87%"},
                {"name": "windowsOut", "overridden": false, "enabled": true, "speed": 0.0, "bezier": "", "style": ""},
                {"name": "fade", "overridden": true, "enabled": false, "speed": 3.0, "bezier": "linear", "style": ""},
                {"name": "workspaces", "overridden": false, "enabled": false, "speed": 1.0, "bezier": "", "style": ""},
            ],
            [{"name": "easeOut", "X0": 0.23, "Y0": 1.0, "X1": 0.32, "Y1": 1.0}],
        ]);
        let set = now(&reply);
        assert_eq!(set["windowsIn"].style, "popin 87%");
        assert_eq!((set["windowsOut"].tenths, set["windowsOut"].curve), (4.8, [0.23, 1.0, 0.32, 1.0]));
        assert!(!set["fade"].on);
        assert_eq!(set["fade"].curve, [0.0, 0.0, 1.0, 1.0]);
        let workspaces = &set["workspaces"];
        assert_eq!((workspaces.on, workspaces.tenths, workspaces.style.as_str()), (true, 10.0, "slide"));
        assert!(now(&json!("unknown request")).is_empty());
    }

    #[test]
    fn a_set_goes_into_the_settings_and_into_lua() {
        for (name, _, set) in presets() {
            assert_eq!(set.len(), KINDS.len(), "{name}");
            assert_eq!(read_set(&write_set(&set)), set, "{name}");
            for (leaf, _, styles) in KINDS {
                assert!(styles.contains(&set[leaf].style.as_str()), "{name}: {leaf}");
            }
        }
        let odd =
            json!({"fade": {"tenths": 900, "curve": [5, 5, -5, -5]}, "nothing": {}, "border": {"tenths": 1}});
        let set = read_set(&odd);
        assert_eq!(set.len(), 1);
        assert_eq!((set["fade"].tenths, set["fade"].curve), (30.0, [1.0, 2.0, 0.0, -1.0]));
        let one = Set::from([(
            "workspaces".to_owned(),
            Motion { on: true, tenths: 4.0, curve: [0.1, 0.2, 0.3, 1.0], style: "slidefade 20%".into() },
        )]);
        let code = lua(&one);
        assert!(code.starts_with(
            r#"hl.curve("luminescent_workspaces", { type = "bezier", points = { { 0.1, 0.2 }, { 0.3, 1 } } }) hl.animation({ leaf = "workspaces", enabled = true, speed = 4, bezier = "luminescent_workspaces", style = "slidefade 20%" })"#
        ), "{code}");
        assert!(code.contains(r#"LUMI.ws.kind = "slidefade" LUMI.ws.perc = " 20%""#), "{code}");
    }

    #[test]
    fn a_curve_starts_and_ends_where_it_should() {
        let m = Motion { curve: [0.34, 1.4, 0.5, 1.0], ..Motion::default() };
        assert!(m.at(0.0).abs() < 1e-3 && (m.at(1.0) - 1.0).abs() < 1e-3);
        assert!((0..100).any(|i| m.at(f64::from(i) / 100.0) > 1.02), "it goes past the end");
        let line = Motion { curve: [0.0, 0.0, 1.0, 1.0], ..Motion::default() };
        assert!((line.at(0.3) - 0.3).abs() < 1e-3);
    }
}
