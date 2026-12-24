//! The drawing pieces of the Performance pages and the System Monitor: history graphs, ring gauges, thin bars
//! and a bar per core.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use crate::fonts::Weight;
use crate::theme::{Tokens, alpha, contrast_of, mix};

pub const GREEN: Color32 = Color32::from_rgb(0x3D, 0xBE, 0x96);
pub const ORANGE: Color32 = Color32::from_rgb(0xE0, 0x89, 0x4E);
pub const BLUE: Color32 = Color32::from_rgb(0x5B, 0x9B, 0xE6);
pub const PINK: Color32 = Color32::from_rgb(0xD6, 0x40, 0x9F);
pub const YELLOW: Color32 = Color32::from_rgb(0xE5, 0xC1, 0x4B);
pub const PURPLE: Color32 = Color32::from_rgb(0x9B, 0x6C, 0xF6);
pub const RED: Color32 = Color32::from_rgb(0xE0, 0x55, 0x55);
pub const CYAN: Color32 = Color32::from_rgb(0x4F, 0xC3, 0xD9);

/// `performance.theme_colours`, and the temperatures (tenths of a degree) that count as warm and hot.
static FIT: AtomicBool = AtomicBool::new(true);
static WARM: AtomicU32 = AtomicU32::new(650);
static HOT: AtomicU32 = AtomicU32::new(820);

pub fn set_limits(fit: bool, warm: f64, hot: f64) {
    FIT.store(fit, Ordering::Relaxed);
    let tenths = |t: f64| (t.clamp(0.0, 200.0) * 10.0) as u32;
    WARM.store(tenths(warm), Ordering::Relaxed);
    HOT.store(tenths(hot.max(warm)), Ordering::Relaxed);
}

/// One of the colours above as it goes with this theme: a touch of its accent, and darker or lighter until a line
/// in it can be seen on a card.
pub fn fit(colour: Color32, tokens: &Tokens) -> Color32 {
    fitted(colour, tokens, 3.0)
}

fn fitted(colour: Color32, tokens: &Tokens, least: f32) -> Color32 {
    if !FIT.load(Ordering::Relaxed) {
        return colour;
    }
    let tinted = mix(colour, tokens.p.primary, 0.08);
    let steps = (0..=10).map(|i| mix(tinted, tokens.p.text_primary, i as f32 / 10.0));
    let mut last = tinted;
    for c in steps {
        last = c;
        if contrast_of(c, tokens.p.bg_card) >= least {
            break;
        }
    }
    last
}

/// How a history is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Area,
    Line,
    Bars,
}

impl Style {
    pub fn from_key(key: &str) -> Style {
        match key {
            "line" => Style::Line,
            "bars" => Style::Bars,
            _ => Style::Area,
        }
    }
}

/// History as a filled line, a line or bars; more than one series is drawn on top of each other. The newest
/// value sits at the right edge and `n` values fill the width. `top`: the value at the top (`None`: a little over
/// the largest value shown). NaN is "not measured": the line breaks there.
#[allow(clippy::too_many_arguments)]
pub fn graph(
    painter: &Painter,
    rect: Rect,
    series: &[(&[f32], Color32)],
    n: usize,
    top: Option<f32>,
    style: Style,
    lines: bool,
    tokens: &Tokens,
) {
    let r = Rect::from_min_max(rect.min + vec2(0.5, 1.0), rect.max - vec2(0.5, 1.0));
    let grid = alpha(tokens.p.border, 110.0 / 255.0);
    for f in [0.25, 0.5, 0.75].into_iter().filter(|_| lines) {
        let y = r.top() + r.height() * f;
        painter.extend(Shape::dashed_line(
            &[pos2(r.left(), y), pos2(r.right(), y)],
            Stroke::new(1.0, grid),
            2.0,
            2.0,
        ));
    }
    painter.line_segment([r.left_bottom(), r.right_bottom()], tokens.p.line());
    let n = n.max(2);
    let top = top.unwrap_or_else(|| top_of(series, n, 1.0));
    let step = r.width() / (n - 1) as f32;
    for (values, colour) in series {
        let values = &values[values.len().saturating_sub(n)..];
        if values.is_empty() {
            continue;
        }
        let x0 = r.right() - step * (values.len() - 1) as f32;
        let at = |i: usize, v: f32| {
            pos2(x0 + i as f32 * step, r.bottom() - (v.max(0.0) / top).min(1.0) * r.height())
        };
        for points in pieces(values.iter().copied(), at) {
            draw_piece(painter, r, points, *colour, step, style);
        }
    }
}

/// The value at the top of a graph with no fixed one: a little over the largest, and never under `least`, so that a
/// few bytes of idle noise do not look like heavy traffic.
pub fn top_of(series: &[(&[f32], Color32)], n: usize, least: f32) -> f32 {
    let shown = series.iter().flat_map(|(s, _)| s.iter().rev().take(n.max(2)));
    // NaN never wins
    shown.fold(0.0f32, |a, b| a.max(*b)).max(least) * 1.1
}

/// The points of a line, in pieces where something was not measured (NaN).
pub fn pieces(values: impl Iterator<Item = f32>, at: impl Fn(usize, f32) -> Pos2) -> Vec<Vec<Pos2>> {
    let mut out: Vec<Vec<Pos2>> = Vec::new();
    let mut open = false;
    for (i, v) in values.enumerate() {
        if v.is_nan() {
            open = false;
            continue;
        }
        if !open {
            out.push(Vec::new());
            open = true;
        }
        if let Some(piece) = out.last_mut() {
            piece.push(at(i, v));
        }
    }
    out
}

fn draw_piece(painter: &Painter, r: Rect, points: Vec<Pos2>, colour: Color32, step: f32, style: Style) {
    {
        match style {
            Style::Bars => {
                let w = (step * 0.7).max(1.0);
                let fill = alpha(colour, 170.0 / 255.0);
                for p in &points {
                    let bar = Rect::from_min_max(pos2(p.x - w / 2.0, p.y), pos2(p.x + w / 2.0, r.bottom()));
                    painter.rect_filled(bar, 0.0, fill);
                }
            }
            Style::Area | Style::Line if points.len() >= 2 => {
                if style == Style::Area {
                    // one quad per step keeps the fill right under a line that goes up and down
                    let fill = alpha(colour, 45.0 / 255.0);
                    let mut mesh = egui::Mesh::default();
                    for pair in points.windows(2) {
                        let i = mesh.vertices.len() as u32;
                        for p in [pair[0], pair[1], pos2(pair[1].x, r.bottom()), pos2(pair[0].x, r.bottom())]
                        {
                            mesh.colored_vertex(p, fill);
                        }
                        mesh.add_triangle(i, i + 1, i + 2);
                        mesh.add_triangle(i, i + 2, i + 3);
                    }
                    painter.add(mesh);
                }
                painter.add(Shape::line(points, Stroke::new(1.6, colour)));
            }
            _ => {}
        }
    }
}

/// A ring that fills up to a percentage, the number in the middle and a small word under it.
pub fn ring(
    painter: &Painter,
    rect: Rect,
    value: Option<f64>,
    colour: Color32,
    text: &str,
    sub: &str,
    tokens: &Tokens,
) {
    let w = 7.0;
    let radius = rect.width().min(rect.height()) / 2.0 - w;
    let centre = rect.center();
    painter.circle_stroke(centre, radius, Stroke::new(w, tokens.p.border));
    let frac = (value.unwrap_or(0.0) / 100.0).clamp(0.0, 1.0) as f32;
    if frac > 0.0 {
        let steps = ((64.0 * frac).ceil() as usize).max(2);
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = -FRAC_PI_2 + TAU * frac * i as f32 / steps as f32;
                centre + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        painter.add(Shape::line(points.clone(), Stroke::new(w, colour)));
        for end in [points[0], points[points.len() - 1]] {
            painter.circle_filled(end, w / 2.0, colour);
        }
    }
    let big = if rect.width() < 90.0 { 13.0 } else { 16.0 };
    let lift = if sub.is_empty() { 0.0 } else { 6.0 };
    painter.text(
        centre - vec2(0.0, lift),
        Align2::CENTER_CENTER,
        text,
        tokens.font(big, Weight::SemiBold, true),
        tokens.p.text_primary,
    );
    if !sub.is_empty() {
        painter.text(
            centre + vec2(0.0, 11.0),
            Align2::CENTER_CENTER,
            sub,
            tokens.font(8.5, Weight::Medium, true),
            tokens.p.text_muted,
        );
    }
}

/// A thin rounded bar filled to a fraction.
pub fn meter(painter: &Painter, rect: Rect, frac: f64, colour: Color32, tokens: &Tokens) {
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, radius, tokens.p.border);
    let frac = frac.clamp(0.0, 1.0) as f32;
    if frac > 0.0 {
        let filled =
            Rect::from_min_size(rect.min, vec2((rect.width() * frac).max(rect.height()), rect.height()));
        painter.rect_filled(filled, radius, colour);
    }
}

/// Every core as a small vertical bar.
pub fn core_bars(painter: &Painter, rect: Rect, values: &[f64], colour: Color32, tokens: &Tokens) {
    let n = values.len();
    if n == 0 {
        return;
    }
    let gap = if n < 40 { 2.0 } else { 1.0 };
    let w = (rect.width() - gap * (n - 1) as f32) / n as f32;
    for (i, v) in values.iter().enumerate() {
        let x = rect.left() + i as f32 * (w + gap);
        let bar = Rect::from_min_size(pos2(x, rect.top()), vec2(w, rect.height()));
        painter.rect_filled(bar, 0.0, tokens.p.border);
        let h = rect.height() * (v / 100.0).clamp(0.0, 1.0) as f32;
        painter.rect_filled(Rect::from_min_max(pos2(x, rect.bottom() - h), bar.max), 0.0, colour);
    }
}

/// Green while cool, yellow when warm, red when hot.
pub fn temp_colour(t: Option<f64>, tokens: &Tokens) -> Color32 {
    match t {
        None => tokens.p.text_secondary,
        Some(t) => {
            let t = (t * 10.0) as u32;
            let colour = if t < WARM.load(Ordering::Relaxed) {
                GREEN
            } else if t < HOT.load(Ordering::Relaxed) {
                YELLOW
            } else {
                RED
            };
            fitted(colour, tokens, 4.5)
        }
    }
}

/// A GPU's name without the maker's words: `Raphael [Radeon 610M]` becomes `Radeon 610M`.
pub fn short_gpu(name: &str) -> String {
    let mut name = name.to_owned();
    for junk in [
        "NVIDIA ",
        "GeForce ",
        "AMD ",
        "Advanced Micro Devices, Inc. ",
        "[AMD/ATI] ",
        "Intel(R) ",
        "Corporation ",
    ] {
        name = name.replace(junk, "");
    }
    if let (Some(a), Some(b)) = (name.find('['), name.find(']'))
        && a < b
    {
        name = name[a + 1..b].to_owned();
    }
    match name.trim() {
        "" => "GPU".to_owned(),
        n => n.to_owned(),
    }
}

/// `42 %`, or `–` when there is no number.
pub fn pct(v: Option<f64>) -> String {
    v.map_or("–".to_owned(), |v| format!("{v:.0} %"))
}

/// `#rrggbb` as a colour.
pub fn hex(text: &str) -> Option<Color32> {
    crate::tools::draw::hex(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_can_be_seen_on_the_cards_of_a_light_theme() {
        for tokens in [Tokens::dark(), Tokens::light()] {
            for colour in [GREEN, ORANGE, BLUE, PINK, YELLOW, PURPLE, RED, CYAN] {
                assert!(contrast_of(fit(colour, &tokens), tokens.p.bg_card) >= 3.0);
            }
            for t in [40.0, 70.0, 95.0] {
                assert!(contrast_of(temp_colour(Some(t), &tokens), tokens.p.bg_card) >= 4.5);
            }
        }
    }

    #[test]
    fn gpu_names_like_python() {
        assert_eq!(short_gpu("NVIDIA GeForce RTX 4070"), "RTX 4070");
        assert_eq!(short_gpu("Raphael [Radeon 610M]"), "Radeon 610M");
        assert_eq!(
            short_gpu("Advanced Micro Devices, Inc. [AMD/ATI] Navi 31 [Radeon RX 7900 XTX]"),
            "Radeon RX 7900 XTX"
        );
        assert_eq!(short_gpu(""), "GPU");
        assert_eq!(pct(Some(41.6)), "42 %");
        assert_eq!(pct(None), "–");
        assert_eq!(Style::from_key("bars"), Style::Bars);
    }
}
