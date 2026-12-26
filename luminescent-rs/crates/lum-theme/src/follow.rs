//! The built-in theme that follows Caelestia: its colours are those of the shell's scheme, made again whenever that changes.

use serde_json::{Map, Value, json};

use crate::colour::Rgb;
use crate::palette::{Palette, Role, colours_from_roles};
use crate::theme::Theme;
use crate::tones::Colours;
use crate::{readable, shades};

/// The theme's id and name.
pub const ID: &str = "caelestia";
pub const NAME: &str = "Follow Caelestia";

/// What Caelestia draws with right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scheme {
    /// Colour role and `#RRGGBB`, as scheme.json has them.
    pub colours: Vec<(String, String)>,
    /// The font of its texts, when shell.json names one.
    pub font: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Follow {
    /// `caelestia.follow_keeps_font`: only the colours are Caelestia's.
    pub keeps_font: bool,
    /// `caelestia.follow_contrast_fix`: texts that are hard to read get another tone.
    pub fixes_contrast: bool,
}

impl Scheme {
    fn pick(&self, names: &[&str]) -> Option<Rgb> {
        let of = |name: &&str| self.colours.iter().find(|(k, _)| k == name).and_then(|(_, v)| Rgb::parse(v));
        names.iter().find_map(of)
    }

    /// A theme's colours from the scheme; `None` when it has no accent or no background.
    fn theme_colours(&self, fix: bool, keep_shades: bool) -> Option<Colours> {
        let primary = self.pick(&["primary"])?;
        let bg = self.pick(&["surface", "background"])?;
        let mut roles = Map::new();
        for (role, colour) in [
            ("primary", Some(primary)),
            ("bg", Some(bg)),
            ("card", self.pick(&["surfaceContainer"])),
            ("text", self.pick(&["onSurface", "onBackground"])),
            ("muted", self.pick(&["onSurfaceVariant"])),
            ("border", self.pick(&["outlineVariant", "outline"])),
        ] {
            if let Some(c) = colour {
                roles.insert(role.into(), json!(c.hex()));
            }
        }
        // what the scheme has no colour for is worked out as in any other theme
        let mut out =
            if keep_shades { shades::colours_from_roles(&roles) } else { colours_from_roles(&roles) };
        for (role, names) in [
            (Role::OnPrimary, "onPrimary"),
            (Role::BgCardHover, "surfaceContainerHigh"),
            (Role::BgFrame, "surfaceContainerLowest"),
            (Role::BgHeader, "surfaceContainerLow"),
            (Role::TextMuted, "outline"),
        ] {
            if let Some(c) = self.pick(&[names]) {
                out.insert(role.key().into(), c.hex());
            }
        }
        if fix {
            let values: Map<String, Value> = out.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            let mut palette = Palette::from_values(&values);
            for role in Role::ALL {
                if readable::check(&palette, role).is_some_and(|c| !c.reads()) {
                    let better = readable::fixed(&palette, role).solid();
                    palette.set(role, better);
                    out.insert(role.key().into(), better.hex());
                }
            }
        }
        Some(out)
    }

    /// `old` in the scheme's colours. Its name, key, wallpaper and everything else stay.
    pub fn onto(&self, old: &Theme, follow: Follow, keep_shades: bool) -> Option<Theme> {
        let colours = self.theme_colours(follow.fixes_contrast, keep_shades)?;
        let mut t = old.clone();
        t.set("colours", Value::Object(colours.into_iter().map(|(k, v)| (k, json!(v))).collect()));
        // a gradient would be drawn over the scheme's colours, and colours of its own would be written into the scheme
        t.0.shift_remove("gradients");
        if let Some(cael) = t.0.get_mut("caelestia").and_then(Value::as_object_mut) {
            cael.shift_remove("colours");
        }
        let status: Map<String, Value> = [("danger", "error"), ("ok", "success")]
            .into_iter()
            .filter_map(|(key, name)| Some((key.to_owned(), json!(self.pick(&[name])?.hex()))))
            .collect();
        if status.is_empty() {
            t.0.shift_remove("status");
        } else {
            t.set("status", Value::Object(status));
        }
        if !follow.keeps_font
            && let Some(font) = &self.font
        {
            t.set("font_family", json!(font));
        }
        Some(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tones::contrast;

    fn scheme(list: &[(&str, &str)]) -> Scheme {
        Scheme {
            colours: list.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect(),
            font: Some("Rubik".into()),
        }
    }

    const DARK: &[(&str, &str)] = &[
        ("primary", "#a0ceff"),
        ("onPrimary", "#003257"),
        ("surface", "#101418"),
        ("surfaceContainer", "#1c2024"),
        ("surfaceContainerHigh", "#272a2f"),
        ("surfaceContainerLow", "#181c20"),
        ("surfaceContainerLowest", "#0b0f12"),
        ("onSurface", "#e0e2e8"),
        ("onSurfaceVariant", "#c2c7cf"),
        ("outline", "#8c9199"),
        ("outlineVariant", "#42474e"),
        ("error", "#ffb4ab"),
    ];

    #[test]
    fn the_schemes_roles_become_the_themes() {
        let mut old = Theme::builtin(ID, NAME);
        old.set("hotkey", json!("alt+9"));
        old.set("caelestia", json!({"colours": {"primary": "#ff0000"}, "extras": {"glow": 1}}));
        let follow = Follow { keeps_font: true, fixes_contrast: true };
        let t = scheme(DARK).onto(&old, follow, true).expect("a scheme with an accent");
        let p = t.palette();
        assert_eq!(p.get(Role::Primary), Rgb::from_u32(0xA0CEFF));
        assert_eq!(p.get(Role::BgBase), Rgb::from_u32(0x101418));
        assert_eq!(p.get(Role::BgCard), Rgb::from_u32(0x1C2024));
        assert_eq!(p.get(Role::Border), Rgb::from_u32(0x42474E));
        assert_eq!(p.get(Role::TextPrimary), Rgb::from_u32(0xE0E2E8));
        assert!(!p.is_light());
        assert_eq!((t.hotkey(), t.font_family()), ("alt+9", "Geist"));
        assert_eq!(t.get("caelestia"), Some(&json!({"extras": {"glow": 1}})), "never written back");
        let theirs = scheme(DARK).onto(&old, Follow { keeps_font: false, ..follow }, true).expect("a theme");
        assert_eq!(theirs.font_family(), "Rubik");
    }

    #[test]
    fn a_light_scheme_with_pale_text_is_put_right() {
        let light = scheme(&[("primary", "#7fb0ff"), ("surface", "#fafafa"), ("onSurface", "#9a9a9a")]);
        let old = Theme::builtin(ID, NAME);
        let on = |fixes_contrast| Follow { keeps_font: true, fixes_contrast };
        let as_is = light.onto(&old, on(false), true).expect("a theme").palette();
        assert_eq!(as_is.get(Role::TextPrimary), Rgb::from_u32(0x9A9A9A));
        let fixed = light.onto(&old, on(true), true).expect("a theme").palette();
        assert!(fixed.is_light());
        assert!(contrast(fixed.get(Role::TextPrimary), fixed.get(Role::BgBase)) >= 4.5);
        assert!(scheme(&[("surface", "#000000")]).onto(&old, on(true), true).is_none());
    }
}
