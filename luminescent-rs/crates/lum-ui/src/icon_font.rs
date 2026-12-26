//! A font made of the icons in [`crate::widgets::icons`], built when the app starts (it takes about a millisecond). It
//! goes in front of the symbol fonts, so ✕, 🔒 and the others in labels are the app's own icons, all as wide as each
//! other and as heavy as Settings says.
//!
//! Only what egui reads is in it: outlines (`glyf`), widths and which character is which. Everything is straight lines;
//! the curves have enough of them for the sizes icons are shown at.

use crate::widgets::icons::{ALL, IconLook, IconShape, IconStyle, Part, SYMBOLS, parts};

const EM: f32 = 2048.0;
/// The icon's grid, as a part of the font size: a little larger than the letters beside it.
pub const SIZE: f32 = 1.2;
/// How far an icon in a label takes.
const ADVANCE: f32 = 1.3;
/// Folding arrows are signs beside a word, not pictures.
const ARROW_ADVANCE: f32 = 0.95;
/// The middle of the icon above the baseline: half the height of a capital letter.
const MIDDLE: f32 = 0.355;
const ASCENT: f32 = 0.95;
const DESCENT: f32 = -0.24;

type Contour = Vec<[f32; 2]>;

/// Signs that say something by themselves stay when icons are off.
fn is_sign(icon: IconShape) -> bool {
    use IconShape::*;
    matches!(
        icon,
        Check
            | Close
            | Warning
            | Star
            | StarFull
            | ChevronDown
            | ChevronUp
            | ChevronRight
            | Backspace
            | Enter
            | More
    )
}

fn area(points: &[[f32; 2]]) -> f32 {
    let next = points.iter().cycle().skip(1);
    points.iter().zip(next).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() / 2.0
}

/// The same outline, turning the way that adds ink (`true`) or takes it away.
fn turned(mut points: Contour, adds: bool) -> Contour {
    if (area(&points) > 0.0) != adds {
        points.reverse();
    }
    points
}

fn circle(at: [f32; 2], r: f32) -> Contour {
    let steps = if r > 3.0 { 32 } else { 10 };
    let on = |i: usize| (i as f32 / steps as f32 * std::f32::consts::TAU).sin_cos();
    (0..steps).map(|i| [at[0] + r * on(i).1, at[1] + r * on(i).0]).collect()
}

fn is_inside(p: [f32; 2], outline: &[[f32; 2]]) -> bool {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).fold(false, |inside, (a, b)| {
        let crosses =
            (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0];
        inside != crosses
    })
}

/// The ink of a line `width` thick with round ends and corners: a box for each piece and a disc at each point. They
/// lie over each other, which a font may have.
fn stroke(points: &[[f32; 2]], closed: bool, width: f32, adds: bool, out: &mut Vec<Contour>) {
    let r = width / 2.0;
    let mut pieces: Vec<([f32; 2], [f32; 2])> = points.windows(2).map(|w| (w[0], w[1])).collect();
    if closed {
        pieces.push((points[points.len() - 1], points[0]));
    }
    for (a, b) in pieces {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let long = dx.hypot(dy);
        if long < 1e-4 {
            continue;
        }
        let (nx, ny) = (-dy / long * r, dx / long * r);
        let piece = vec![
            [a[0] + nx, a[1] + ny],
            [b[0] + nx, b[1] + ny],
            [b[0] - nx, b[1] - ny],
            [a[0] - nx, a[1] - ny],
        ];
        out.push(turned(piece, adds));
    }
    out.extend(points.iter().map(|p| turned(circle(*p, r), adds)));
}

/// One outline round a line, without its pieces lying over each other: what is cut out of a filled icon must take ink
/// away exactly once.
fn cut(points: &[[f32; 2]], width: f32) -> Contour {
    let r = width / 2.0;
    let last = points.len() - 1;
    let side = |i: usize, s: f32| {
        let unit = |a: [f32; 2], b: [f32; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let long = dx.hypot(dy).max(1e-4);
            [dx / long, dy / long]
        };
        let before = unit(points[i.saturating_sub(1).min(last - 1)], points[i.max(1)]);
        let after = unit(points[i.min(last - 1)], points[(i + 1).min(last)]);
        // the corner where both sides meet, not further out than twice the width
        let n = [-(before[1] + after[1]), before[0] + after[0]];
        let long = n[0].hypot(n[1]).max(1e-4);
        let reach = (2.0 / long).min(2.0) * r * s;
        [points[i][0] + n[0] / long * reach, points[i][1] + n[1] / long * reach]
    };
    (0..=last).map(|i| side(i, 1.0)).chain((0..=last).rev().map(|i| side(i, -1.0))).collect()
}

/// The outlines of an icon on its grid.
fn outlines(icon: IconShape, look: IconLook) -> Vec<Contour> {
    let parts = parts(icon.lines());
    let mut out = Vec::new();
    let body = |p: &Part| match p {
        Part::Line { points, closed: true, .. } if area(points).abs() > 60.0 => Some(points.clone()),
        _ => None,
    };
    let bodies: Vec<Contour> = parts.iter().filter_map(body).collect();
    // a star that is not a favourite is an outline in every look, and what has a dark half already keeps it
    let half = parts.iter().any(|p| matches!(p, Part::Line { filled: true, .. }));
    let solid = look.style == IconStyle::Filled && icon != IconShape::Star && !half;
    let within = |p: [f32; 2]| solid && bodies.iter().any(|b| is_inside(p, b));
    for part in &parts {
        match part {
            Part::Dot { at, r } => out.push(turned(circle(*at, r.max(0.9)), !within(*at))),
            Part::Line { points, closed, filled } => {
                let is_body = solid && *closed && bodies.contains(points);
                let nested =
                    is_body && bodies.iter().any(|b| b != points && points.iter().all(|p| is_inside(*p, b)));
                if nested {
                    out.push(turned(points.clone(), false));
                    continue;
                }
                if is_body || *filled {
                    out.push(turned(points.clone(), true));
                }
                let middle = points[points.len() / 2];
                let half_way = [(points[0][0] + middle[0]) / 2.0, (points[0][1] + middle[1]) / 2.0];
                if !is_body && !*filled && within(half_way) {
                    if *closed {
                        out.push(turned(points.clone(), false));
                    } else {
                        out.push(turned(cut(points, look.weight), false));
                    }
                } else {
                    stroke(points, *closed, look.weight, true, &mut out);
                }
            }
        }
    }
    out
}

fn u16s(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// A glyph's entry in `glyf`, every point of it on the curve.
fn glyph(contours: &[Contour]) -> Vec<u8> {
    if contours.is_empty() {
        return Vec::new();
    }
    let k = SIZE * EM / 24.0;
    // the grid's y goes down, a font's up
    let place = |p: &[f32; 2]| {
        [
            ((p[0] - 12.0) * k + ADVANCE * EM / 2.0).round() as i16,
            ((12.0 - p[1]) * k + MIDDLE * EM).round() as i16,
        ]
    };
    let points: Vec<[i16; 2]> = contours.iter().flatten().map(place).collect();
    let least = |axis: usize| points.iter().map(|p| p[axis]).min().unwrap_or(0);
    let most = |axis: usize| points.iter().map(|p| p[axis]).max().unwrap_or(0);
    let mut out = (contours.len() as i16).to_be_bytes().to_vec();
    for v in [least(0), least(1), most(0), most(1)] {
        out.extend(v.to_be_bytes());
    }
    let mut end = 0;
    for c in contours {
        end += c.len() as u16;
        out.extend((end - 1).to_be_bytes());
    }
    // no instructions; one flag for each point: on the curve, both coordinates as two bytes
    out.extend([0, 0]);
    out.extend(std::iter::repeat_n(1u8, points.len()));
    for axis in [0, 1] {
        let mut last = 0i16;
        for p in &points {
            out.extend((p[axis] - last).to_be_bytes());
            last = p[axis];
        }
    }
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
    out
}

/// The font file.
pub fn build(look: IconLook) -> Vec<u8> {
    let shown = |icon: IconShape| look.style != IconStyle::None || is_sign(icon);
    // glyph 0 is the one for characters a font does not have
    let mut glyf = Vec::new();
    let mut loca: Vec<u32> = vec![0, 0];
    let mut hmtx = u16s(&[0, 0]);
    let mut codes: Vec<(u32, u16)> = Vec::new();
    for (i, icon) in ALL.iter().enumerate() {
        glyf.extend(glyph(&outlines(*icon, look)));
        loca.push(glyf.len() as u32);
        hmtx.extend(u16s(&[(ADVANCE * EM) as u16, 0]));
        codes.push((icon.code() as u32, i as u16 + 1));
    }
    // the symbols are glyphs of their own: arrows are narrower there, and off takes no room at all
    for (icon, symbols) in SYMBOLS {
        let arrow = matches!(icon, IconShape::ChevronDown | IconShape::ChevronUp | IconShape::ChevronRight);
        let (width, contours) = match (shown(icon), arrow) {
            (false, _) => (0.0, Vec::new()),
            (true, false) => (ADVANCE, outlines(icon, look)),
            (true, true) => {
                let mut c = outlines(icon, look);
                // around its middle, a little smaller, in its narrower place
                let shift = (ARROW_ADVANCE - ADVANCE) / 2.0 / SIZE * 24.0;
                c.iter_mut()
                    .flatten()
                    .for_each(|p| *p = [(p[0] - 12.0) * 0.95 + 12.0 + shift, (p[1] - 12.0) * 0.95 + 12.0]);
                (ARROW_ADVANCE, c)
            }
        };
        glyf.extend(glyph(&contours));
        loca.push(glyf.len() as u32);
        hmtx.extend(u16s(&[(width * EM) as u16, 0]));
        let index = loca.len() as u16 - 2;
        codes.extend(symbols.chars().map(|c| (c as u32, index)));
    }
    codes.sort_unstable();
    let glyphs = loca.len() as u16 - 1;

    // format 12: groups of characters in a row, here one for each
    let mut cmap = u16s(&[0, 1, 3, 10, 0, 12, 12, 0]);
    cmap.extend((16 + 12 * codes.len() as u32).to_be_bytes());
    cmap.extend(0u32.to_be_bytes());
    cmap.extend((codes.len() as u32).to_be_bytes());
    for (code, index) in &codes {
        for v in [*code, *code, u32::from(*index)] {
            cmap.extend(v.to_be_bytes());
        }
    }

    let em = |v: f32| (v * EM) as i16 as u16;
    let mut head = u16s(&[1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, EM as u16]);
    head.extend([0; 16]);
    head.extend(u16s(&[0, em(DESCENT), em(ADVANCE), em(ASCENT), 0, 8, 2, 1, 0]));
    let mut hhea = u16s(&[1, 0, em(ASCENT), em(DESCENT), 0, em(ADVANCE), 0, 0, em(ADVANCE), 1, 0, 0]);
    hhea.extend(u16s(&[0, 0, 0, 0, 0, glyphs]));
    let mut maxp = u16s(&[1, 0, glyphs, 4000, 400, 0, 0, 1]);
    maxp.extend([0; 16]);
    let loca: Vec<u8> = loca.iter().flat_map(|v| v.to_be_bytes()).collect();

    let tables: [(&[u8; 4], Vec<u8>); 7] = [
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    let count = tables.len() as u16;
    let mut out = u16s(&[1, 0, count, 64, 2, count * 16 - 64]);
    let mut at = out.len() + tables.len() * 16;
    for (tag, data) in &tables {
        out.extend(*tag);
        // nothing that reads it looks at the checksum
        for v in [0, at as u32, data.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        at += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        let padded = data.len().next_multiple_of(4) - data.len();
        out.extend(data);
        out.extend(std::iter::repeat_n(0, padded));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn width(ctx: &egui::Context, text: &str) -> f32 {
        let font = crate::fonts::font(100.0, crate::fonts::Weight::Medium, false);
        ctx.fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE).size().x)
    }

    #[test]
    fn symbols_in_labels_are_icons_of_one_width() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        for c in "🔒⚙▭🔔🎮✎🗑★⚠".chars() {
            assert!(
                (width(&ctx, &c.to_string()) - 130.0).abs() < 1.0,
                "{c} is {}",
                width(&ctx, &c.to_string())
            );
        }
        assert!((width(&ctx, "▸") - 95.0).abs() < 1.0);
        crate::fonts::follow_icons(&ctx, IconLook { style: IconStyle::None, ..IconLook::default() });
        crate::headless_pass(&ctx, egui::RawInput::default(), |_| {});
        assert!(width(&ctx, "🔒") < 1.0 && width(&ctx, "⚠") > 100.0);
    }

    #[test]
    fn every_look_makes_a_font_of_a_sensible_size() {
        for style in [IconStyle::Line, IconStyle::Filled, IconStyle::None] {
            for weight in [1.2, 2.2] {
                let font = build(IconLook { style, weight });
                assert!((20_000..600_000).contains(&font.len()), "{style:?} {}", font.len());
            }
        }
    }
}
