//! How the navigation bar looks: every option of Settings → Navigation bar in one value, the ready-made styles,
//! and a style as a line of text to share.

use lum_core::settings::Settings;
use serde_json::{Map, Value, json};

macro_rules! choices {
    ($(#[$about:meta])* $name:ident { $($(#[$note:meta])* $variant:ident = $key:literal),+ $(,)? }) => {
        $(#[$about])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum $name { $($(#[$note])* $variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// The word the settings store.
            pub fn key(self) -> &'static str {
                match self { $($name::$variant => $key),+ }
            }

            /// The first one for a word this version does not know.
            pub fn from_key(key: &str) -> $name {
                Self::ALL.iter().copied().find(|v| v.key() == key).unwrap_or(Self::ALL[0])
            }
        }
    };
}

choices!(
    /// The edge of the screen the bar is on.
    Side { Top = "top", Bottom = "bottom", Left = "left", Right = "right" }
);
choices!(Along { Centre = "centre", Start = "start", End = "end" });
choices!(Shape {
    /// Hangs from the edge, round only on the other side.
    Tab = "tab",
    Pill = "pill",
    Rounded = "rounded",
    Square = "square",
    /// From one end of the edge to the other.
    Full = "full",
    /// Grows out of the edge with concave corners.
    Flow = "flow",
});
choices!(Shows {
    Names = "names",
    Icons = "icons",
    Both = "both",
    /// Icons, and the open page's name too.
    Open = "open",
});
choices!(Marker {
    Pill = "pill",
    Tint = "tint",
    Outline = "outline",
    Underline = "underline",
    /// A line on the bar's outer edge.
    EdgeLine = "edge",
    Dot = "dot",
    Glow = "glow",
    /// A raised card.
    Card = "card",
    Brackets = "brackets",
    /// Only the colour of the words.
    Text = "text",
});
choices!(Motion { Slide = "slide", Stretch = "stretch", Fade = "fade", None = "none" });
choices!(Face { Interface = "ui", Mono = "mono" });
choices!(Heft { Regular = "regular", Medium = "medium", Bold = "bold" });
choices!(Ground {
    Base = "base",
    Card = "card",
    Accent = "accent",
    Gradient = "gradient",
    Glass = "glass",
    /// The colour of Caelestia's own bar and border.
    Caelestia = "caelestia",
    None = "none",
});
choices!(Border { Line = "line", Accent = "accent", Gradient = "gradient", None = "none" });
choices!(AccentLine { Outer = "outer", Inner = "inner", None = "none" });
choices!(Numbers { WithCtrl = "ctrl", Always = "always", Never = "never" });
choices!(Hides { Never = "never", OnFullPages = "full", Always = "always" });
choices!(
    /// What can sit at the two ends of the bar.
    Extra {
        Logo = "logo",
        Clock = "clock",
        Date = "date",
        Battery = "battery",
        Playing = "media",
        Timers = "timers",
        Search = "search",
        Edit = "edit",
        Close = "close",
    }
);

impl Side {
    /// The pages run from left to right.
    pub fn lies(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct NavStyle {
    pub side: Side,
    pub along: Along,
    pub gap: f32,
    pub shape: Shape,
    /// `None` follows the theme's rounding.
    pub rounding: Option<f32>,
    pub shows: Shows,
    pub marker: Marker,
    pub motion: Motion,
    pub text_size: f32,
    /// Room inside a pill, at its ends and above and below.
    pub pad: (f32, f32),
    pub spacing: f32,
    pub face: Face,
    pub heft: Heft,
    pub capitals: bool,
    /// In hundredths of the text size.
    pub letters: f32,
    pub ground: Ground,
    pub opacity: f32,
    pub border: Border,
    pub border_width: f32,
    pub accent_line: AccentLine,
    pub accent_width: f32,
    pub shadow: f32,
    pub glow: f32,
    pub dividers: bool,
    /// Icons grow a little under the mouse.
    pub grow: bool,
    /// Only the open page, until the mouse is on the bar.
    pub island: bool,
    pub numbers: Numbers,
    pub hides: Hides,
    pub start: Vec<Extra>,
    pub end: Vec<Extra>,
    /// Between the bar's edge and its pages. Not an option: it only shrinks with a picture of the bar.
    pub edge_pad: f32,
}

/// The options a style is made of, as `nav.<key>` in the settings and in a theme's `nav`.
pub const KEYS: &[&str] = &[
    "edge",
    "place",
    "gap",
    "shape",
    "theme_rounding",
    "rounding",
    "shows",
    "marker",
    "motion",
    "text_size",
    "pad",
    "pad_across",
    "spacing",
    "font",
    "weight",
    "capitals",
    "letters",
    "background",
    "opacity",
    "border",
    "border_width",
    "accent_line",
    "accent_width",
    "shadow",
    "glow",
    "dividers",
    "grow",
    "island",
    "numbers",
    "hides",
    "start",
    "end",
];

impl Default for NavStyle {
    fn default() -> NavStyle {
        NavStyle::read(|_| None)
    }
}

impl NavStyle {
    /// A style from wherever its options are kept. What is missing or makes no sense is as in Classic.
    pub fn read(get: impl Fn(&str) -> Option<Value>) -> NavStyle {
        let word = |k: &str| get(k).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
        let yes = |k: &str| get(k).and_then(|v| v.as_bool()).unwrap_or(false);
        let num = |k: &str, default: f64, low: f64, high: f64| {
            get(k).and_then(|v| v.as_f64()).unwrap_or(default).clamp(low, high) as f32
        };
        let extras = |k: &str| {
            let list = get(k).and_then(|v| v.as_array().cloned()).unwrap_or_default();
            let wanted: Vec<&str> = list.iter().filter_map(Value::as_str).collect();
            Extra::ALL.iter().copied().filter(|e| wanted.contains(&e.key())).collect()
        };
        NavStyle {
            side: Side::from_key(&word("edge")),
            along: Along::from_key(&word("place")),
            gap: num("gap", 0.0, 0.0, 48.0),
            shape: Shape::from_key(&word("shape")),
            rounding: (!yes("theme_rounding")).then(|| num("rounding", 16.0, 0.0, 32.0)),
            shows: Shows::from_key(&word("shows")),
            marker: Marker::from_key(&word("marker")),
            motion: Motion::from_key(&word("motion")),
            text_size: num("text_size", 14.0, 11.0, 20.0),
            pad: (num("pad", 20.0, 4.0, 40.0), num("pad_across", 9.0, 2.0, 24.0)),
            spacing: num("spacing", 2.0, 0.0, 32.0),
            face: Face::from_key(&word("font")),
            heft: match word("weight").as_str() {
                "" => Heft::Medium,
                key => Heft::from_key(key),
            },
            capitals: yes("capitals"),
            letters: num("letters", 0.0, 0.0, 40.0),
            ground: Ground::from_key(&word("background")),
            opacity: num("opacity", 1.0, 0.0, 1.0),
            border: Border::from_key(&word("border")),
            border_width: num("border_width", 1.0, 1.0, 3.0),
            accent_line: AccentLine::from_key(&word("accent_line")),
            accent_width: num("accent_width", 2.0, 1.0, 4.0),
            shadow: num("shadow", 0.0, 0.0, 100.0),
            glow: num("glow", 0.0, 0.0, 100.0),
            dividers: yes("dividers"),
            grow: yes("grow"),
            island: yes("island"),
            numbers: Numbers::from_key(&word("numbers")),
            hides: Hides::from_key(&word("hides")),
            start: extras("start"),
            end: extras("end"),
            edge_pad: 6.0,
        }
    }

    pub fn from_settings(settings: &Settings) -> NavStyle {
        NavStyle::read(|key| settings.get(&format!("nav.{key}")).cloned())
    }

    pub fn from_map(map: &Map<String, Value>) -> NavStyle {
        NavStyle::read(|key| map.get(key).cloned())
    }

    /// The same bar smaller, for a picture of it.
    pub fn scaled(&self, by: f32) -> NavStyle {
        NavStyle {
            gap: self.gap * by,
            rounding: Some(self.rounding.unwrap_or(10.0) * by),
            text_size: self.text_size * by,
            pad: (self.pad.0 * by, self.pad.1 * by),
            spacing: self.spacing * by,
            edge_pad: self.edge_pad * by,
            accent_width: (self.accent_width * by).max(1.0),
            shadow: self.shadow * by,
            glow: self.glow * by,
            ..self.clone()
        }
    }

    /// Every option, as [`NavStyle::read`] takes them.
    pub fn to_map(&self) -> Map<String, Value> {
        let whole = |n: f32| json!(n.round() as i64);
        let extras = |list: &[Extra]| json!(list.iter().map(|e| e.key()).collect::<Vec<_>>());
        let values = [
            json!(self.side.key()),
            json!(self.along.key()),
            whole(self.gap),
            json!(self.shape.key()),
            json!(self.rounding.is_none()),
            whole(self.rounding.unwrap_or(16.0)),
            json!(self.shows.key()),
            json!(self.marker.key()),
            json!(self.motion.key()),
            whole(self.text_size),
            whole(self.pad.0),
            whole(self.pad.1),
            whole(self.spacing),
            json!(self.face.key()),
            json!(self.heft.key()),
            json!(self.capitals),
            whole(self.letters),
            json!(self.ground.key()),
            json!(f64::from((self.opacity * 100.0).round()) / 100.0),
            json!(self.border.key()),
            whole(self.border_width),
            json!(self.accent_line.key()),
            whole(self.accent_width),
            whole(self.shadow),
            whole(self.glow),
            json!(self.dividers),
            json!(self.grow),
            json!(self.island),
            json!(self.numbers.key()),
            json!(self.hides.key()),
            extras(&self.start),
            extras(&self.end),
        ];
        KEYS.iter().map(|k| (*k).to_owned()).zip(values).collect()
    }

    /// The options that are not as in Classic: short enough to share.
    fn differences(&self) -> Map<String, Value> {
        let classic = NavStyle::default().to_map();
        self.to_map().into_iter().filter(|(k, v)| classic.get(k) != Some(v)).collect()
    }

    /// The style as one line of text.
    pub fn to_text(&self) -> String {
        format!("{TEXT_START}{}", Value::Object(self.differences()))
    }

    /// A style somebody shared, with whatever else was copied around it.
    pub fn from_text(text: &str) -> Option<NavStyle> {
        let from = text.find(TEXT_START)? + TEXT_START.len();
        let mut values = serde_json::Deserializer::from_str(&text[from..]).into_iter::<Value>();
        match values.next() {
            Some(Ok(Value::Object(map))) => Some(NavStyle::from_map(&map)),
            _ => None,
        }
    }
}

const TEXT_START: &str = "luminescent-bar:";

/// The ready-made styles: key, name, and what differs from the first one.
const PRESETS: &[(&str, &str, &str)] = &[
    ("classic", "Classic", "{}"),
    (
        "floating",
        "Floating pill",
        r#"{"gap": 12, "shape": "pill", "background": "glass", "opacity": 0.88, "accent_line": "none", "shadow": 45}"#,
    ),
    (
        "caelestia",
        "Caelestia",
        r#"{"shape": "flow", "rounding": 20, "background": "caelestia", "border": "none", "accent_line": "none",
            "shows": "open", "motion": "stretch", "pad": 16, "spacing": 4}"#,
    ),
    (
        "underline",
        "Underline",
        r#"{"shape": "full", "background": "glass", "opacity": 0.8, "accent_line": "none", "marker": "underline",
            "text_size": 13, "pad": 16, "spacing": 6}"#,
    ),
    (
        "segmented",
        "Segmented",
        r#"{"gap": 10, "shape": "rounded", "rounding": 12, "background": "card", "accent_line": "none",
            "marker": "card", "dividers": true, "text_size": 13, "spacing": 4}"#,
    ),
    (
        "minimal",
        "Minimal",
        r#"{"gap": 10, "background": "none", "border": "none", "accent_line": "none", "marker": "dot",
            "letters": 12, "text_size": 13}"#,
    ),
    (
        "dock",
        "Dock",
        r#"{"edge": "bottom", "gap": 14, "shape": "rounded", "rounding": 20, "background": "glass", "opacity": 0.85,
            "accent_line": "none", "shows": "icons", "text_size": 20, "marker": "dot", "grow": true, "pad": 12,
            "pad_across": 10, "spacing": 4, "shadow": 50}"#,
    ),
    (
        "island",
        "Island",
        r#"{"gap": 10, "shape": "pill", "accent_line": "none", "shows": "both", "marker": "text", "island": true,
            "motion": "fade", "shadow": 40}"#,
    ),
    (
        "rail",
        "Side rail",
        r#"{"edge": "left", "shape": "rounded", "rounding": 14, "gap": 10, "accent_line": "none", "shows": "icons",
            "text_size": 16, "marker": "edge", "accent_width": 3, "pad": 14, "pad_across": 12, "spacing": 4}"#,
    ),
    (
        "glow",
        "Glow",
        r#"{"gap": 14, "shape": "pill", "border": "gradient", "border_width": 2, "accent_line": "none", "glow": 80,
            "marker": "glow", "motion": "stretch"}"#,
    ),
    (
        "terminal",
        "Terminal",
        r#"{"shape": "square", "rounding": 0, "background": "none", "border": "none", "accent_line": "none",
            "font": "mono", "capitals": true, "marker": "brackets", "motion": "none", "text_size": 13, "gap": 6}"#,
    ),
    (
        "solid",
        "Solid",
        r#"{"background": "gradient", "border": "none", "accent_line": "none", "weight": "bold", "shadow": 35}"#,
    ),
];

/// Key and name of every ready-made style.
pub fn presets() -> impl Iterator<Item = (&'static str, &'static str)> {
    PRESETS.iter().map(|(key, name, _)| (*key, *name))
}

pub fn preset(key: &str) -> Option<NavStyle> {
    let (_, _, text) = PRESETS.iter().find(|(k, _, _)| *k == key)?;
    let map: Map<String, Value> = serde_json::from_str(text).expect("the ready-made styles are valid JSON");
    Some(NavStyle::from_map(&map))
}

/// The ready-made style these options are, if they are one.
pub fn preset_of(style: &NavStyle) -> Option<&'static str> {
    presets().map(|(key, _)| key).find(|key| preset(key).as_ref() == Some(style))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_ready_made_style_is_read_whole() {
        let known: Vec<String> = KEYS.iter().map(|k| (*k).to_owned()).collect();
        for (key, _, text) in PRESETS {
            let map: Map<String, Value> = serde_json::from_str(text).unwrap();
            let style = preset(key).unwrap();
            let read = style.to_map();
            for (k, v) in &map {
                assert!(known.contains(k), "{key}: {k} is no option");
                assert_eq!(read.get(k), Some(v), "{key}: {k}");
            }
            assert_eq!(preset_of(&style), Some(*key), "no two are the same");
            assert_eq!(NavStyle::from_map(&read), style, "{key} comes back from the settings");
        }
        assert_eq!(preset("classic"), Some(NavStyle::default()));
    }

    #[test]
    fn a_style_travels_as_a_line_of_text() {
        for (key, _) in presets() {
            let style = preset(key).unwrap();
            let text = style.to_text();
            assert!(!text.contains('\n'));
            assert_eq!(NavStyle::from_text(&format!("  try this: {text} nice!")), Some(style));
        }
        assert_eq!(NavStyle::from_text("nothing here"), None);
        assert_eq!(NavStyle::from_text("luminescent-bar:oops"), None);
    }

    #[test]
    fn nonsense_in_the_settings_falls_back() {
        let map = json!({"edge": "sideways", "gap": 9000, "text_size": "big", "opacity": -3, "start": ["clock", 5]});
        let style = NavStyle::from_map(map.as_object().unwrap());
        assert_eq!((style.side, style.gap, style.text_size, style.opacity), (Side::Top, 48.0, 14.0, 0.0));
        assert_eq!(style.start, [Extra::Clock]);
    }
}
