//! The colour picker's text formats, the arrow-key nudge, and `colours.json`: the last 10 colours picked
//! from the screen, which the tray, the palette and the colour dialog's recent row list.

use std::path::{Path, PathBuf};

use lum_core::pyjson::Style;
use lum_core::store;
use lum_theme::colour::Rgb;
use serde_json::{Map, Value};

use crate::{Point, py_round};

/// How many colours `colours.json` keeps.
pub const RECENT: usize = 10;

/// The "Copy as" setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Format {
    #[default]
    Hex,
    Rgb,
    Hsl,
    Rgba,
    Cmyk,
    Oklch,
    /// `colorpicker.custom_format`.
    Custom,
}

impl Format {
    pub const ALL: [Format; 7] =
        [Format::Hex, Format::Rgb, Format::Hsl, Format::Rgba, Format::Cmyk, Format::Oklch, Format::Custom];

    /// The one Tab goes on to.
    pub fn next(self) -> Format {
        let at = Format::ALL.iter().position(|f| *f == self).unwrap_or(0);
        Format::ALL[(at + 1) % Format::ALL.len()]
    }

    /// From the setting's value; anything unknown is hex, as in Python.
    pub fn from_setting(value: &str) -> Format {
        Format::ALL.into_iter().find(|f| f.name() == value).unwrap_or_default()
    }

    /// Its short name, for the setting and the picker's hint.
    pub fn name(self) -> &'static str {
        match self {
            Format::Hex => "hex",
            Format::Rgb => "rgb",
            Format::Hsl => "hsl",
            Format::Rgba => "rgba",
            Format::Cmyk => "cmyk",
            Format::Oklch => "oklch",
            Format::Custom => "custom",
        }
    }
}

/// `colorsys.rgb_to_hls` on 0..1 channels: (hue 0..1, lightness, saturation).
pub fn rgb_to_hls(r: f64, g: f64, b: f64) -> (f64, f64, f64) {
    let (maxc, minc) = (r.max(g).max(b), r.min(g).min(b));
    let (sum, range) = (maxc + minc, maxc - minc);
    let l = sum / 2.0;
    if maxc == minc {
        return (0.0, l, 0.0);
    }
    let s = if l <= 0.5 { range / sum } else { range / (2.0 - maxc - minc) };
    let (rc, gc, bc) = ((maxc - r) / range, (maxc - g) / range, (maxc - b) / range);
    let h = if r == maxc {
        bc - gc
    } else if g == maxc {
        2.0 + rc - bc
    } else {
        4.0 + gc - rc
    };
    ((h / 6.0).rem_euclid(1.0), l, s)
}

/// How the picker writes a colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Writing {
    pub format: Format,
    /// Hex in capitals.
    pub upper: bool,
    /// The template of [`Format::Custom`].
    pub custom: String,
}

impl Writing {
    pub fn text(&self, c: Rgb) -> String {
        if self.format == Format::Custom { filled(c, &self.custom) } else { text(c, self.format, self.upper) }
    }
}

/// Black, cyan and so on in percent, the plain sum without a printer's profile.
fn cmyk(c: Rgb) -> [i64; 4] {
    let [r, g, b] = c.floats();
    let k = 1.0 - r.max(g).max(b);
    let of = |v: f64| if k >= 1.0 { 0.0 } else { (1.0 - v - k) / (1.0 - k) };
    [of(r), of(g), of(b), k].map(|v| py_round(v * 100.0))
}

/// `template` with its `{names}` replaced; what is not a name stays as it is.
fn filled(c: Rgb, template: &str) -> String {
    let [r, g, b] = c.floats();
    let (h, l, s) = rgb_to_hls(r, g, b);
    let mut out = template.to_owned();
    for (name, value) in [("r", c.r), ("g", c.g), ("b", c.b)] {
        let double = name.repeat(2);
        out = out
            .replace(&format!("{{{}}}", double.to_uppercase()), &format!("{value:02X}"))
            .replace(&format!("{{{double}}}"), &format!("{value:02x}"))
            .replace(&format!("{{{name}f}}"), &format!("{:.3}", f64::from(value) / 255.0))
            .replace(&format!("{{{name}}}"), &value.to_string());
    }
    for (name, value) in [("{h}", h * 360.0), ("{s}", s * 100.0), ("{l}", l * 100.0)] {
        out = out.replace(name, &py_round(value).to_string());
    }
    out
}

/// How well one colour reads on the other: the ratio and what of the web's rules (WCAG) it passes.
pub fn compared(a: Rgb, b: Rgb) -> (f64, &'static str) {
    let ratio = lum_theme::picker::contrast(a, b);
    let passes = match ratio {
        r if r >= 7.0 => "AAA",
        r if r >= 4.5 => "AA",
        r if r >= 3.0 => "AA for large text",
        _ => "too faint",
    };
    (ratio, passes)
}

/// The colour as the picker copies it: `#7B6CF6` (or lower case), `rgb(123, 108, 246)` or `hsl(246, 89%, 69%)`.
pub fn text(c: Rgb, format: Format, upper: bool) -> String {
    match format {
        Format::Rgba => format!("rgba({}, {}, {}, 1)", c.r, c.g, c.b),
        Format::Cmyk => {
            let [cy, m, y, k] = cmyk(c);
            format!("cmyk({cy}%, {m}%, {y}%, {k}%)")
        }
        Format::Oklch => {
            let (l, chroma, hue) = lum_theme::tones::oklch(c);
            // a grey has no hue, only noise
            let hue = if chroma < 0.0005 { 0.0 } else { hue };
            format!("oklch({:.1}% {chroma:.3} {hue:.1})", l * 100.0)
        }
        Format::Rgb => format!("rgb({}, {}, {})", c.r, c.g, c.b),
        Format::Hsl => {
            let [r, g, b] = c.floats();
            let (h, l, s) = rgb_to_hls(r, g, b);
            format!("hsl({}, {}%, {}%)", py_round(h * 360.0), py_round(s * 100.0), py_round(l * 100.0))
        }
        Format::Hex if upper => c.hex(),
        Format::Hex | Format::Custom => c.hex().to_lowercase(),
    }
}

/// Where an arrow key moves the pointer: 1 px, or 10 with Shift.
pub fn nudge(at: Point, dx: i32, dy: i32, shift: bool) -> Point {
    let step = if shift { 10 } else { 1 };
    Point::new(at.x + dx * step, at.y + dy * step)
}

/// The last colours picked from the screen, newest first, as `colours.json` keeps them.
#[derive(Debug, Clone, PartialEq)]
pub struct Recent {
    path: PathBuf,
    /// The file's other keys, kept as they were.
    raw: Map<String, Value>,
    pub colours: Vec<String>,
}

impl Recent {
    /// Reads the file; a missing or broken one is an empty list (a broken one is kept as `.bad`).
    pub fn load(path: &Path) -> Recent {
        let raw = match store::load_json(path) {
            Some(Value::Object(map)) => map,
            _ => Map::new(),
        };
        let colours = raw
            .get("recent")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(Value::as_str)
                    .filter(|c| Rgb::is_hex(c))
                    .take(RECENT)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Recent { path: path.to_owned(), raw, colours }
    }

    /// Puts a picked colour at the front (`#RRGGBB`), once, and keeps ten.
    pub fn push(&mut self, c: Rgb) {
        let name = c.hex();
        let mut list = vec![name.clone()];
        list.extend(self.colours.iter().filter(|r| **r != name).take(RECENT - 1).cloned());
        self.colours = list;
    }

    /// The file's text: Python's `json.dump` without indentation.
    pub fn to_json(&self) -> String {
        let mut raw = self.raw.clone();
        raw.insert("recent".into(), Value::Array(self.colours.iter().cloned().map(Value::String).collect()));
        lum_core::pyjson::to_string(&Value::Object(raw), Style::COMPACT)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn save(&self) -> Result<(), store::StoreError> {
        store::save_text(&self.path, &self.to_json())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_match_the_python_picker() {
        let c = Rgb::new(0x7B, 0x6C, 0xF6);
        assert_eq!(text(c, Format::Hex, true), "#7B6CF6");
        assert_eq!(text(c, Format::Hex, false), "#7b6cf6");
        assert_eq!(text(c, Format::Rgb, true), "rgb(123, 108, 246)");
        // what Python's colorsys gives (the setting's label rounds its example differently)
        assert_eq!(text(c, Format::Hsl, true), "hsl(247, 88%, 69%)");
        assert_eq!(text(Rgb::new(128, 128, 128), Format::Hsl, true), "hsl(0, 0%, 50%)");
        assert_eq!(text(Rgb::new(255, 0, 0), Format::Hsl, true), "hsl(0, 100%, 50%)");
        assert_eq!(text(Rgb::new(0, 255, 0), Format::Hsl, true), "hsl(120, 100%, 50%)");
        assert_eq!(Format::from_setting("nonsense"), Format::Hex);
    }

    #[test]
    fn the_other_formats_and_a_template() {
        let c = Rgb::new(0x7B, 0x6C, 0xF6);
        assert_eq!(text(c, Format::Rgba, true), "rgba(123, 108, 246, 1)");
        assert_eq!(text(c, Format::Cmyk, true), "cmyk(50%, 56%, 0%, 4%)");
        assert_eq!(text(Rgb::BLACK, Format::Cmyk, true), "cmyk(0%, 0%, 0%, 100%)");
        assert_eq!(text(Rgb::new(255, 0, 0), Format::Oklch, true), "oklch(62.8% 0.258 29.2)");
        assert_eq!(text(Rgb::WHITE, Format::Oklch, true), "oklch(100.0% 0.000 0.0)");
        let custom = |t: &str| Writing { format: Format::Custom, upper: true, custom: t.to_owned() }.text(c);
        assert_eq!(custom("#{RR}{GG}{BB}"), "#7B6CF6");
        assert_eq!(custom("0x{rr}{gg}{bb} {r},{g},{b} {rf} {h} {no}"), "0x7b6cf6 123,108,246 0.482 247 {no}");
        let mut seen = vec![Format::Hex];
        while seen.last().map(|f| f.next()) != Some(Format::Hex) {
            let next = seen[seen.len() - 1].next();
            assert_eq!(Format::from_setting(next.name()), next);
            seen.push(next);
        }
        assert_eq!(seen, Format::ALL);
    }

    #[test]
    fn two_colours_are_compared() {
        assert_eq!(compared(Rgb::BLACK, Rgb::WHITE), (21.0, "AAA"));
        assert_eq!(compared(Rgb::new(0x76, 0x76, 0x76), Rgb::WHITE).1, "AA");
        assert_eq!(compared(Rgb::new(0x94, 0x94, 0x94), Rgb::WHITE).1, "AA for large text");
        assert_eq!(compared(Rgb::new(0xEE, 0xEE, 0xEE), Rgb::WHITE).1, "too faint");
    }

    #[test]
    fn hls_rounds_halves_to_even_like_python() {
        // 0.5 * 100 = 50 exactly; 0.125 lightness * 100 = 12.5 rounds down to 12
        let (_, l, _) = rgb_to_hls(0.125, 0.125, 0.125);
        assert_eq!(py_round(l * 100.0), 12);
        let (h, _, _) = rgb_to_hls(0.0, 0.0, 1.0);
        assert_eq!(py_round(h * 360.0), 240);
        let (h, _, _) = rgb_to_hls(1.0, 0.0, 0.5);
        assert!((h - 0.9166).abs() < 1e-3, "{h}");
    }

    #[test]
    fn arrows_nudge_one_or_ten_pixels() {
        assert_eq!(nudge(Point::new(10, 10), -1, 0, false), Point::new(9, 10));
        assert_eq!(nudge(Point::new(10, 10), 0, 1, true), Point::new(10, 20));
    }

    #[test]
    fn the_sample_file_is_read_and_saved_back_unchanged() {
        let sample = lum_fixtures::path("sample_home/data/colours.json");
        let text = std::fs::read_to_string(&sample).expect("the sample colours.json");
        let recent = Recent::load(&sample);
        assert_eq!(recent.colours, ["#7B6CF6", "#FF5A8A", "#30A46C"]);
        assert_eq!(recent.to_json(), text.trim_end());
    }

    #[test]
    fn a_pick_goes_first_once_and_ten_are_kept() {
        let dir = tempfile::tempdir().expect("a temp folder");
        let path = dir.path().join("colours.json");
        std::fs::write(&path, r##"{"recent": ["#111111", "nope", "#222222"], "kept": 1}"##).expect("written");
        let mut recent = Recent::load(&path);
        assert_eq!(recent.colours, ["#111111", "#222222"]);
        recent.push(Rgb::new(0x22, 0x22, 0x22));
        assert_eq!(recent.colours, ["#222222", "#111111"]);
        for i in 0..20u8 {
            recent.push(Rgb::new(i, i, i));
        }
        assert_eq!(recent.colours.len(), RECENT);
        assert_eq!(recent.colours[0], "#131313");
        recent.save().expect("saved");
        let back = std::fs::read_to_string(&path).expect("read");
        assert!(back.starts_with(r##"{"recent": ["#131313", "##), "{back}");
        assert!(back.ends_with(r#""kept": 1}"#), "{back}");
    }
}
