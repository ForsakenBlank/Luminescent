//! cmatrix in the theme's colour. cmatrix only knows the eight named terminal colours (`-C green`), so a fish
//! function runs it with the nearest one; inside kitty with remote control on, that colour's slot is set to the
//! exact colour while cmatrix runs and put back after. The function lives in its own file in fish's `conf.d`,
//! which goes again when the theme stops using it.

use std::fs;
use std::path::PathBuf;

use lum_theme::{Rgb, tones};
use serde_json::Value;

use super::Scheme;
use crate::places::Places;

const HEAD: &str =
    "# Luminescent: cmatrix in the theme's colour. Made by Luminescent, which removes it again.";

/// cmatrix's colour names, in terminal colour order (`-C <name>` draws with colour number `index`).
const NAMED: [(&str, &str); 8] = [
    ("black", "black"),
    ("red", "red"),
    ("green", "green"),
    ("yellow", "yellow"),
    ("blue", "blue"),
    ("magenta", "purple"),
    ("cyan", "cyan"),
    ("white", "white"),
];

pub fn file(places: &Places) -> PathBuf {
    places.config.join("fish").join("conf.d").join("luminescent-cmatrix.fish")
}

/// The colour a theme asks for (`{"colour": "#RRGGBB"}`), if any.
pub fn wanted(theme: Option<&Value>) -> Option<Rgb> {
    theme?.get("colour").and_then(Value::as_str).and_then(Rgb::parse_strict)
}

/// The named colour that looks most like `c` in this terminal's colours: (cmatrix's name, colour number).
pub fn nearest(c: Rgb, scheme: &Scheme) -> (&'static str, usize) {
    let (l, ch, h) = tones::oklch(c);
    let distance = |other: Rgb| {
        let (l2, c2, h2) = tones::oklch(other);
        // hue only counts as much as there is colour to see it in
        let hue = tones::hue_diff(h, h2) / 180.0 * ch.min(c2) * 4.0;
        (l - l2).powi(2) + (ch - c2).powi(2) + hue.powi(2)
    };
    NAMED
        .iter()
        .enumerate()
        .skip(1)
        .map(|(i, (name, key))| (i, *name, Rgb::parse(scheme.get(key)).unwrap_or(Rgb::from_u32(0))))
        .min_by(|a, b| distance(a.2).total_cmp(&distance(b.2)))
        .map_or(("green", 2), |(i, name, _)| (name, i))
}

pub fn script(c: Rgb, scheme: &Scheme) -> String {
    let (name, slot) = nearest(c, scheme);
    let hex = c.hex().to_lowercase();
    format!(
        "{HEAD}
function cmatrix --wraps cmatrix --description 'cmatrix in the colour of the Luminescent theme'
    if set -q KITTY_WINDOW_ID; and command -q kitty; and kitty @ get-colors >/dev/null 2>&1
        set -l old (kitty @ get-colors 2>/dev/null | string match -r -g '^color{slot}\\s+(#\\S+)')
        kitty @ set-colors color{slot}={hex}
        command cmatrix -C {name} $argv
        test -n \"$old\"; and kitty @ set-colors color{slot}=$old
    else
        command cmatrix -C {name} $argv
    end
end
"
    )
}

/// Writes the function for `want`, or takes Luminescent's away when it is `None`. Someone else's file of that
/// name is copied to `data/terminal-backups` first.
pub fn write(places: &Places, want: Option<Rgb>, scheme: &Scheme) -> Result<(), String> {
    let path = file(places);
    let ours = fs::read_to_string(&path).map(|t| t.starts_with(HEAD));
    let Some(c) = want else {
        if ours.unwrap_or(false) {
            fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        return Ok(());
    };
    if !places.config.join("fish").is_dir() {
        return Ok(());
    }
    if ours.is_ok_and(|ours| !ours) {
        super::copy_to(&path, &places.terminal_backups(), "luminescent-cmatrix.fish.yours")?;
    }
    let text = script(c, scheme);
    if fs::read_to_string(&path).is_ok_and(|t| t == text) {
        return Ok(());
    }
    super::write_text(&path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Map, json};

    fn scheme() -> Scheme {
        let mut m = Map::new();
        for (key, hex) in [
            ("black", "#000000"),
            ("red", "#E06C75"),
            ("green", "#98C379"),
            ("yellow", "#E5C07B"),
            ("blue", "#61AFEF"),
            ("purple", "#C678DD"),
            ("cyan", "#56B6C2"),
            ("white", "#DCDFE4"),
        ] {
            m.insert(key.into(), json!(hex));
        }
        Scheme(m)
    }

    #[test]
    fn the_nearest_named_colour_is_picked() {
        let s = scheme();
        assert_eq!(nearest(Rgb::from_u32(0x7B6CF6), &s).0, "magenta");
        assert_eq!(nearest(Rgb::from_u32(0x33DD55), &s), ("green", 2));
        assert_eq!(nearest(Rgb::from_u32(0x2288FF), &s).0, "blue");
        assert_eq!(nearest(Rgb::from_u32(0xF0F0F0), &s).0, "white");
    }

    #[test]
    fn the_function_sets_the_slot_it_uses() {
        let text = script(Rgb::from_u32(0x33DD55), &scheme());
        assert!(text.contains("kitty @ set-colors color2=#33dd55"));
        assert!(text.contains("command cmatrix -C green $argv"));
    }
}
