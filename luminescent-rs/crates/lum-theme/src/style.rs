//! The shapes and the motion a theme brings (its `style`), besides its colours. Everything in it can be left out: a theme
//! without a style looks the way it always did.

use serde_json::{Map, Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dots {
    #[default]
    Grid,
    None,
    Lines,
    Cross,
}

/// How cards and boxes stand out from the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Card {
    /// A fill and a line round it.
    #[default]
    Outline,
    /// Only the fill.
    Filled,
    /// Only the line.
    Flat,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    /// How thick the lines round things are, 0 to 3.
    pub border_width: f32,
    /// Of buttons, inputs and rows; `None` follows the theme's corner radius.
    pub control_radius: Option<f32>,
    /// Of pills, switches and chips; `None` is as round as they get (square in a theme without corners).
    pub pill_radius: Option<f32>,
    /// Under menus and pop-ups: how far down, how soft and how dark (`None`: what suits the background).
    pub shadow_offset: f32,
    pub shadow_blur: f32,
    pub shadow_opacity: Option<f32>,
    /// 1 is the usual glow, 0 none, 2 twice as strong.
    pub glow_strength: f32,
    pub dots: Dots,
    pub dot_step: f32,
    /// As a part of how strong the dots usually are.
    pub dot_opacity: f32,
    pub card: Card,
    /// An installed font for hotkeys, counts and code; empty for Geist Mono.
    pub mono_font: String,
    /// The notification cards' style, when not the one from Settings.
    pub toast_style: String,
    /// `animations.style` and `animations.speed`, when not the ones from Settings.
    pub motion_style: String,
    pub motion_speed: String,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            border_width: 1.0,
            control_radius: None,
            pill_radius: None,
            shadow_offset: 6.0,
            shadow_blur: 18.0,
            shadow_opacity: None,
            glow_strength: 1.0,
            dots: Dots::Grid,
            dot_step: 20.0,
            dot_opacity: 1.0,
            card: Card::Outline,
            mono_font: String::new(),
            toast_style: String::new(),
            motion_style: String::new(),
            motion_speed: String::new(),
        }
    }
}

pub const DOTS: [(&str, Dots); 4] =
    [("grid", Dots::Grid), ("none", Dots::None), ("lines", Dots::Lines), ("cross", Dots::Cross)];
pub const CARDS: [(&str, Card); 3] =
    [("outline", Card::Outline), ("filled", Card::Filled), ("flat", Card::Flat)];

impl Style {
    /// Reads a theme's `style`. What is missing or can not be read stays as it is without one.
    pub fn from_value(value: Option<&Value>) -> Style {
        let d = Style::default();
        let Some(map) = value.and_then(Value::as_object) else { return d };
        let part = |key: &str| map.get(key).and_then(Value::as_object);
        let within = |map: Option<&Map<String, Value>>, key: &str, lo: f64, hi: f64| {
            map?.get(key)?.as_f64().filter(|v| v.is_finite()).map(|v| v.clamp(lo, hi) as f32)
        };
        let number = |key: &str, lo: f64, hi: f64| within(Some(map), key, lo, hi);
        let text = |map: Option<&Map<String, Value>>, key: &str| {
            map.and_then(|m| m.get(key)?.as_str()).unwrap_or_default().trim().to_owned()
        };
        let (shadow, dots, motion) = (part("shadow"), part("dots"), part("motion"));
        let pattern = text(dots, "style");
        let card = text(Some(map), "card");
        Style {
            border_width: number("border_width", 0.0, 3.0).unwrap_or(d.border_width),
            control_radius: number("control_radius", 0.0, 30.0),
            pill_radius: number("pill_radius", 0.0, 30.0),
            shadow_offset: within(shadow, "offset", 0.0, 40.0).unwrap_or(d.shadow_offset),
            shadow_blur: within(shadow, "blur", 0.0, 80.0).unwrap_or(d.shadow_blur),
            shadow_opacity: within(shadow, "opacity", 0.0, 1.0),
            glow_strength: number("glow_strength", 0.0, 2.0).unwrap_or(d.glow_strength),
            dots: DOTS.iter().find(|(k, _)| *k == pattern).map_or(d.dots, |(_, v)| *v),
            dot_step: within(dots, "step", 8.0, 80.0).unwrap_or(d.dot_step),
            dot_opacity: within(dots, "opacity", 0.0, 4.0).unwrap_or(d.dot_opacity),
            card: CARDS.iter().find(|(k, _)| *k == card).map_or(d.card, |(_, v)| *v),
            mono_font: text(Some(map), "mono_font"),
            toast_style: text(Some(map), "toast_style"),
            motion_style: text(motion, "style"),
            motion_speed: text(motion, "speed"),
        }
    }

    /// This one `t` of the way (0 to 1) to `to`: sizes blend, the rest changes half way.
    #[must_use]
    pub fn towards(&self, to: &Style, t: f32) -> Style {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let rest = if t < 0.5 { self } else { to };
        Style {
            border_width: mix(self.border_width, to.border_width),
            shadow_offset: mix(self.shadow_offset, to.shadow_offset),
            shadow_blur: mix(self.shadow_blur, to.shadow_blur),
            glow_strength: mix(self.glow_strength, to.glow_strength),
            dot_opacity: mix(self.dot_opacity, to.dot_opacity),
            ..rest.clone()
        }
    }
}

/// Whole styles to start from in the theme editor: the name, the corner radius that goes with it and the style.
pub fn presets() -> Vec<(&'static str, i64, Value)> {
    vec![
        ("Luminescent", 10, json!({})),
        (
            "Sharp",
            0,
            json!({"control_radius": 0, "pill_radius": 0, "glow_strength": 0, "dots": {"style": "lines", "step": 32},
                "motion": {"style": "snappy", "speed": "fast"}, "toast_style": "outline"}),
        ),
        (
            "Soft",
            18,
            json!({"border_width": 0, "control_radius": 14, "card": "filled", "dots": {"style": "none"},
                "shadow": {"offset": 10, "blur": 36, "opacity": 0.45}, "motion": {"style": "caelestia"}}),
        ),
        (
            "Flat",
            8,
            json!({"border_width": 0, "card": "filled", "glow_strength": 0, "dots": {"style": "none"},
                "shadow": {"offset": 0, "blur": 0, "opacity": 0}}),
        ),
        (
            "Terminal",
            2,
            json!({"control_radius": 2, "pill_radius": 2, "card": "flat", "glow_strength": 0.4,
                "dots": {"style": "cross", "step": 40}, "motion": {"style": "snappy"}, "toast_style": "outline"}),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_without_a_style_keeps_the_usual_one() {
        assert_eq!(Style::from_value(None), Style::default());
        assert_eq!(Style::from_value(Some(&json!("odd"))), Style::default());
        assert_eq!(
            Style::from_value(Some(&json!({"border_width": "x", "dots": 3, "new": 1}))),
            Style::default()
        );
    }

    #[test]
    fn what_a_style_says_is_read_within_its_limits() {
        let s = Style::from_value(Some(&json!({
            "border_width": 9, "control_radius": 0, "card": "flat", "dots": {"style": "cross", "step": 1},
            "shadow": {"opacity": 0.5}, "motion": {"speed": "fast"}
        })));
        assert_eq!((s.border_width, s.control_radius, s.pill_radius), (3.0, Some(0.0), None));
        assert_eq!((s.card, s.dots, s.dot_step), (Card::Flat, Dots::Cross, 8.0));
        assert_eq!((s.shadow_opacity, s.shadow_blur, s.motion_speed.as_str()), (Some(0.5), 18.0, "fast"));
        for (name, _, value) in presets() {
            let is_usual = Style::from_value(Some(&value)) == Style::default();
            assert_eq!(is_usual, name == "Luminescent", "{name}");
        }
        let half = Style::default().towards(&s, 0.5);
        assert_eq!((half.border_width, half.card), (2.0, Card::Flat));
    }
}
