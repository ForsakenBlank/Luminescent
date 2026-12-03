//! Shades that keep their colour ("Keep my colour in the shades", `appearance.keep_shades`).
//!
//! The older way to make a header, a frame or a hover colour (`palette::colours_from_roles`, `generate` and
//! `accent_roles`, which follow the Python app) mixes the background with white, black or a card in RGB, and a
//! mix drains the hue: a blue background came out with grey headers. Here every shade is worked in OKLCH
//! instead. Its hue is the source colour's, its chroma is [`KEEP_CHROMA`] of the source's (a grey source stays
//! grey) and only the tone moves. Text that is made here always has [`READABLE`] contrast on the card it sits on.
//! The older functions stay exactly as they were, for the Python fixtures and for switching the setting off.

use serde_json::{Map, Value};

use crate::colour::Rgb;
use crate::palette::{Role, preset_colours};
use crate::tones::{
    Colours, GREY_CHROMA, KEEP_CHROMA, READABLE, TEXT_CHROMA, contrast, ensure_contrast, oklch,
    shade_at_tone, tone,
};

/// Hue, and the chroma shades of `c` keep.
fn hue_and_chroma(c: Rgb) -> (f64, f64) {
    let (_, chroma, hue) = oklch(c);
    (hue, chroma * KEEP_CHROMA)
}

/// The colour a shade between two backgrounds takes its hue from: the first, unless that one is grey and the
/// second is not.
fn source_of(first: Rgb, second: Rgb) -> Rgb {
    if oklch(first).1 < GREY_CHROMA && oklch(second).1 >= GREY_CHROMA { second } else { first }
}

/// The inputs and the settings sidebar: a step away from the background, darker on dark and lighter on light.
pub fn frame(bg: Rgb) -> Rgb {
    let t = tone(bg);
    let (hue, chroma) = hue_and_chroma(bg);
    let to = if t > 55.0 {
        if 100.0 - t < 2.0 { t - 3.0 } else { t + (100.0 - t) * 0.4 }
    } else if t >= 3.0 {
        t * 0.7
    } else {
        t + 1.5
    };
    shade_at_tone(hue, chroma, to)
}

/// Headers: half way between the background and the cards.
pub fn header(bg: Rgb, card: Rgb) -> Rgb {
    let (hue, chroma) = hue_and_chroma(source_of(bg, card));
    shade_at_tone(hue, chroma, (tone(bg) + tone(card)) / 2.0)
}

/// A card under the pointer: a step towards the text.
pub fn card_hover(card: Rgb, text: Rgb) -> Rgb {
    let (t, tt) = (tone(card), tone(text));
    let step = ((tt - t).abs() * 0.05).max(3.0);
    let (hue, chroma) = hue_and_chroma(card);
    shade_at_tone(hue, chroma, if tt >= t { t + step } else { t - step })
}

/// Muted text: secondary text 40 % of the way to the background, and still readable on the card.
pub fn muted_text(secondary: Rgb, bg: Rgb, card: Rgb) -> Rgb {
    let (hue, chroma) = hue_and_chroma(source_of(secondary, bg));
    let (ts, tb) = (tone(secondary), tone(bg));
    let dim = shade_at_tone(hue, chroma.min(TEXT_CHROMA), ts + (tb - ts) * 0.4);
    ensure_contrast(dim, card, READABLE)
}

/// `palette::accent_roles` with the accent's own hue and chroma in every shade.
pub fn accent_roles(accent: Rgb, bg: Rgb) -> [(Role, Rgb); 5] {
    let light = bg.luminance() > 140.0;
    let (_, chroma, hue) = oklch(accent);
    let (at, bt) = (tone(accent), tone(bg));
    let step = if light { -1.0 } else { 1.0 };
    let hover = shade_at_tone(hue, chroma, at + if light { -6.0 } else { 7.0 });
    let muted = shade_at_tone(hue, (chroma * KEEP_CHROMA).min(0.08), bt + step * 9.0);
    let text = ensure_contrast(shade_at_tone(hue, chroma, if light { 38.0 } else { 78.0 }), bg, READABLE);
    let on_accent = text_on(accent);
    [
        (Role::Primary, accent),
        (Role::PrimaryHover, hover),
        (Role::PrimaryMuted, muted),
        (Role::PrimaryText, text),
        (Role::OnPrimary, on_accent),
    ]
}

/// Light or dark text for on top of `bg`, whichever can be made to read better, with [`READABLE`] contrast where
/// the colour allows it.
fn text_on(bg: Rgb) -> Rgb {
    let (_, chroma, hue) = oklch(bg);
    let chroma = chroma.min(0.04);
    let light = ensure_contrast(shade_at_tone(hue, chroma, 98.0), bg, READABLE);
    let dark = ensure_contrast(shade_at_tone(hue, chroma, 12.0), bg, READABLE);
    if contrast(light, bg) >= contrast(dark, bg) { light } else { dark }
}

/// The tones of the built-in themes' backgrounds and text, so a made theme looks like they do.
struct Ladder {
    base: f64,
    card: f64,
    hover: f64,
    frame: f64,
    header: f64,
    border: f64,
    text: f64,
    secondary: f64,
    muted: f64,
}

const DARK: Ladder = Ladder {
    base: 7.0,
    card: 10.5,
    hover: 14.5,
    frame: 4.2,
    header: 8.7,
    border: 17.5,
    text: 93.5,
    secondary: 68.0,
    muted: 46.0,
};
const LIGHT: Ladder = Ladder {
    base: 100.0,
    card: 96.5,
    hover: 94.2,
    frame: 95.0,
    header: 98.2,
    border: 90.5,
    text: 9.5,
    secondary: 33.0,
    muted: 55.0,
};

/// `palette::generate`: a whole theme that goes with one accent, on a dark or light background that leans a
/// little towards the accent's hue.
pub fn generate(accent: Rgb, light: bool) -> Colours {
    let (_, accent_chroma, hue) = oklch(accent);
    let tint = if accent_chroma < GREY_CHROMA { 0.0 } else { (accent_chroma * 0.12).min(0.03) };
    let ladder = if light { &LIGHT } else { &DARK };
    let make = |t: f64, chroma: f64| shade_at_tone(hue, chroma, t);
    let bg = make(ladder.base, tint);
    let card = make(ladder.card, tint);
    let on_card = |t: f64| ensure_contrast(make(t, tint * 0.6), card, READABLE);
    let mut c = Colours::new();
    let mut put = |key: &str, v: Rgb| {
        c.insert(key.to_owned(), v.hex());
    };
    put("bg_base", bg);
    put("bg_card", card);
    put("bg_card_hover", make(ladder.hover, tint));
    put("bg_frame", make(ladder.frame, tint));
    put("bg_header", make(ladder.header, tint));
    put("border", make(ladder.border, tint));
    put("text_primary", on_card(ladder.text));
    put("text_secondary", on_card(ladder.secondary));
    put("text_muted", on_card(ladder.muted));
    for (role, colour) in accent_roles(accent, bg) {
        c.insert(role.key().to_owned(), colour.hex());
    }
    let primary_text = c["primary_text"].clone();
    c.insert("folder_color".into(), card.hex());
    c.insert("folder_border".into(), primary_text);
    c
}

/// `palette::colours_from_roles` with shades that keep the background's colour.
pub fn colours_from_roles(roles: &Map<String, Value>) -> Colours {
    let get = |key: &str| roles.get(key).and_then(Value::as_str).unwrap_or("");
    let Some(accent) = get("primary").strip_prefix('#').and_then(|_| Rgb::parse(get("primary"))) else {
        return Colours::new();
    };
    let bg = get("bg");
    let light = Rgb::parse(bg).filter(|_| !bg.is_empty()).is_some_and(|c| c.luminance() > 140.0);
    let mut cols = preset_colours(light);
    for (k, v) in generate(accent, light) {
        cols.insert(k, v);
    }
    for (role, keys) in [
        ("bg", &["bg_base"][..]),
        ("card", &["bg_card", "folder_color"]),
        ("text", &["text_primary"]),
        ("muted", &["text_secondary"]),
        ("border", &["border"]),
    ] {
        if get(role).starts_with('#') {
            for k in keys {
                cols.insert((*k).to_owned(), get(role).to_owned());
            }
        }
    }
    if bg.starts_with('#') {
        let colour = |cols: &Colours, key: &str, default: Rgb| {
            cols.get(key).and_then(|c| Rgb::parse(c)).unwrap_or(default)
        };
        let bg_rgb = Rgb::parse(bg).unwrap_or(Rgb::BLACK);
        let card = colour(&cols, "bg_card", bg_rgb);
        let text = colour(&cols, "text_primary", Rgb::WHITE);
        let secondary = colour(&cols, "text_secondary", text);
        cols.insert("bg_frame".into(), frame(bg_rgb).hex());
        cols.insert("bg_header".into(), header(bg_rgb, card).hex());
        cols.insert("bg_card_hover".into(), card_hover(card, text).hex());
        cols.insert("text_muted".into(), muted_text(secondary, bg_rgb, card).hex());
    }
    cols
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tones::{Main, contrast, hue_diff, lum_roles, lum_roles_keeping};

    /// A dark and a light background of each hue family, a grey and a near black.
    const BACKGROUNDS: [(&str, u32); 6] = [
        ("blue", 0x0F1E44),
        ("green", 0x10301F),
        ("red", 0x3A1414),
        ("purple", 0x2A1650),
        ("grey", 0x242424),
        ("near black", 0x05060F),
    ];

    fn rgb(v: u32) -> Rgb {
        Rgb::from_u32(v)
    }

    fn pale(c: Rgb) -> Rgb {
        crate::tones::at_tone(oklch(c).2, oklch(c).1 * 0.5, 95.0)
    }

    #[test]
    fn shades_of_a_colourful_background_keep_its_hue_and_most_of_its_colour() {
        for (name, value) in BACKGROUNDS {
            let bg = rgb(value);
            let (_, source_chroma, source_hue) = oklch(bg);
            if source_chroma < GREY_CHROMA {
                continue;
            }
            for (what, shade) in [("frame", frame(bg)), ("header", header(bg, bg))] {
                let (_, chroma, hue) = oklch(shade);
                assert!(hue_diff(source_hue, hue).abs() < 12.0, "{name} {what}: hue {source_hue} to {hue}");
                assert!(
                    chroma >= source_chroma * 0.55,
                    "{name} {what}: chroma {source_chroma:.3} fell to {chroma:.3}"
                );
            }
        }
    }

    #[test]
    fn a_blue_background_no_longer_gives_grey_headers() {
        let roles: Map<String, Value> = [("primary", "#7B6CF6"), ("bg", "#0F1E44")]
            .into_iter()
            .map(|(k, v)| (k.to_owned(), Value::String(v.to_owned())))
            .collect();
        let old = Rgb::parse(&crate::palette::colours_from_roles(&roles)["bg_header"]).unwrap();
        let new = Rgb::parse(&colours_from_roles(&roles)["bg_header"]).unwrap();
        assert!(oklch(new).1 > oklch(old).1 + 0.01, "{} against {}", new.hex(), old.hex());
        assert!(oklch(new).1 > GREY_CHROMA);
    }

    #[test]
    fn a_grey_background_stays_grey() {
        let bg = rgb(0x242424);
        for shade in [frame(bg), header(bg, bg), card_hover(bg, rgb(0xEEEEEE))] {
            assert!(oklch(shade).1 < GREY_CHROMA, "{}", shade.hex());
        }
    }

    #[test]
    fn made_text_reads_on_the_cards_in_dark_and_light() {
        for (name, value) in BACKGROUNDS {
            for light in [false, true] {
                let bg = if light { pale(rgb(value)) } else { rgb(value) };
                let main = Main { accent: "#7B6CF6".into(), background: bg.hex(), ..Main::default() };
                let got = lum_roles_keeping(&main);
                let card = Rgb::parse(&got["bg_card"]).unwrap();
                for key in ["text_secondary", "text_muted", "primary_text"] {
                    let c = Rgb::parse(&got[key]).unwrap();
                    let against =
                        if key == "primary_text" { Rgb::parse(&got["bg_card"]).unwrap() } else { card };
                    assert!(
                        contrast(c, against) >= READABLE - 0.01,
                        "{name} light={light} {key}: {}",
                        c.hex()
                    );
                }
            }
        }
    }

    #[test]
    fn the_main_colours_tool_keeps_a_blue_background_blue() {
        let bg = rgb(0x0F1E44);
        let main = Main { accent: "#7B6CF6".into(), background: bg.hex(), ..Main::default() };
        let (_, source_chroma, source_hue) = oklch(bg);
        let keeping = lum_roles_keeping(&main);
        let classic = lum_roles(&main);
        for key in ["bg_card", "bg_card_hover", "bg_frame", "bg_header"] {
            let new = oklch(Rgb::parse(&keeping[key]).unwrap());
            let old = oklch(Rgb::parse(&classic[key]).unwrap());
            assert!(hue_diff(source_hue, new.2).abs() < 12.0, "{key}: hue {source_hue} to {}", new.2);
            assert!(new.1 > old.1, "{key}: {:.3} is not more colour than {:.3}", new.1, old.1);
            assert!(new.1 > source_chroma * 0.5, "{key}: {:.3} of {:.3}", new.1, source_chroma);
        }
    }

    #[test]
    fn imported_colours_get_shades_that_keep_the_background() {
        let roles: Map<String, Value> = [
            ("primary", "#89B4FA"),
            ("bg", "#0F1E44"),
            ("card", "#172A5C"),
            ("text", "#E6ECFF"),
            ("muted", "#9AA9D6"),
            ("border", "#2A3F78"),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), Value::String(v.to_owned())))
        .collect();
        let cols = colours_from_roles(&roles);
        let hue = oklch(rgb(0x0F1E44)).2;
        for key in ["bg_frame", "bg_header", "bg_card_hover"] {
            let (_, chroma, h) = oklch(Rgb::parse(&cols[key]).unwrap());
            assert!(hue_diff(hue, h).abs() < 15.0, "{key} hue {h}");
            assert!(chroma > 0.04, "{key} chroma {chroma:.3}");
        }
        let muted = Rgb::parse(&cols["text_muted"]).unwrap();
        assert!(contrast(muted, Rgb::parse(&cols["bg_card"]).unwrap()) >= READABLE - 0.01);
    }

    #[test]
    fn a_theme_made_from_an_accent_has_tinted_backgrounds_and_readable_text() {
        for accent in [0x7B6CF6u32, 0x30A46C, 0xE5484D, 0x3E63DD, 0x808080] {
            for light in [false, true] {
                let cols = generate(rgb(accent), light);
                let card = Rgb::parse(&cols["bg_card"]).unwrap();
                for key in ["text_primary", "text_secondary", "text_muted"] {
                    let c = Rgb::parse(&cols[key]).unwrap();
                    assert!(contrast(c, card) >= READABLE - 0.01, "{accent:06X} light={light} {key}");
                }
                let hue = oklch(rgb(accent));
                let bg = oklch(Rgb::parse(&cols["bg_base"]).unwrap());
                if hue.1 >= GREY_CHROMA && !light {
                    assert!(hue_diff(hue.2, bg.2).abs() < 20.0 && bg.1 > 0.004, "{accent:06X} bg {bg:?}");
                }
            }
        }
    }

    #[test]
    fn accent_shades_keep_the_accent() {
        for accent in [0x7B6CF6u32, 0x30A46C, 0xF2B705] {
            let a = rgb(accent);
            for bg in [rgb(0x131317), rgb(0xFFFFFF)] {
                let roles = accent_roles(a, bg);
                let hue = oklch(a).2;
                for (role, c) in roles {
                    if matches!(role, Role::PrimaryHover | Role::PrimaryMuted | Role::PrimaryText) {
                        assert!(hue_diff(hue, oklch(c).2).abs() < 12.0, "{accent:06X} {role:?} {}", c.hex());
                    }
                }
                let by = |r: Role| roles.iter().find(|(k, _)| *k == r).unwrap().1;
                assert!(contrast(by(Role::PrimaryText), bg) >= READABLE - 0.01);
                // some accents are too mid-toned for 4.5 with any text, and then the best there is will do
                let best = contrast(Rgb::WHITE, a).max(contrast(Rgb::BLACK, a));
                assert!(contrast(by(Role::OnPrimary), a) >= READABLE.min(best) - 0.15, "{accent:06X}");
            }
        }
    }
}
