//! Pictures of the desktop pages: a rough Caelestia desktop, glass windows over a wallpaper, window borders, a
//! terminal with the start-up the theme sets, and the cursor, cava and cmatrix (`paint_caelestia`,
//! `paint_glass`, `paint_borders` and `paint_terminal` in the Python app).

use egui::epaint::PathStroke;
use egui::{Align2, Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use lum_theme::Rgb;
use lum_theme::tones::Colours;
use serde_json::{Map, Value};

use super::table;
use crate::fonts::{self, Weight};
use crate::theme::{Palette, alpha};

/// The Caelestia picture is drawn at this width and scaled to fit.
pub const CAEL_WIDTH: f32 = 380.0;

/// Where each Caelestia colour is on the picture, so the pointer can find it and the editor can light it up.
#[derive(Debug, Clone, Default)]
pub struct KeyReg {
    items: Vec<(Rect, Vec<String>)>,
}

impl KeyReg {
    fn add(&mut self, rect: Rect, keys: &[&str]) {
        self.items.push((rect, keys.iter().map(|k| (*k).to_owned()).collect()));
    }

    /// The smallest thing under `p`, first key of it.
    pub fn at(&self, p: Pos2) -> Option<String> {
        self.items
            .iter()
            .filter(|(r, _)| r.contains(p))
            .min_by(|a, b| (a.0.area()).total_cmp(&b.0.area()))
            .and_then(|(_, keys)| keys.first().cloned())
    }

    pub fn rects(&self, key: &str) -> Vec<Rect> {
        self.items.iter().filter(|(_, keys)| keys.iter().any(|k| k == key)).map(|(r, _)| *r).collect()
    }
}

fn c32(hex: Option<&String>) -> Color32 {
    hex.and_then(|v| Rgb::parse(v)).map_or(Color32::from_gray(0x88), |c| Color32::from_rgb(c.r, c.g, c.b))
}

/// Draws scaled from the 380 px wide picture into the editor's column.
struct Cael<'a> {
    painter: &'a Painter,
    at: Pos2,
    s: f32,
    cols: &'a Colours,
    solid: f32,
    reg: &'a mut KeyReg,
}

impl Cael<'_> {
    fn r(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.at + vec2(x, y) * self.s, vec2(w, h) * self.s)
    }

    fn c(&self, key: &str) -> Color32 {
        c32(self.cols.get(key))
    }

    fn panel(&self, key: &str) -> Color32 {
        alpha(self.c(key), self.solid.clamp(0.05, 1.0))
    }

    fn rect(&mut self, r: Rect, key: &str, rad: f32, panel: bool, pen: Option<&str>) {
        let fill = if panel { self.panel(key) } else { self.c(key) };
        self.painter.rect_filled(r, rad * self.s, fill);
        if let Some(pen) = pen {
            self.painter.rect_stroke(r, rad * self.s, Stroke::new(1.0, self.c(pen)), StrokeKind::Inside);
            self.reg.add(r, &[key, pen]);
        } else {
            self.reg.add(r, &[key]);
        }
    }

    fn text(&mut self, r: Rect, s: &str, key: &str, px: f32, weight: Weight, align: Align2) {
        let pos = match align {
            Align2::CENTER_CENTER => r.center(),
            Align2::RIGHT_CENTER => r.right_center(),
            _ => r.left_center(),
        };
        self.painter.with_clip_rect(r.expand(2.0)).text(
            pos,
            align,
            s,
            fonts::font(px * self.s, weight, false),
            self.c(key),
        );
        self.reg.add(r, &[key]);
    }

    fn ring(&mut self, centre: Pos2, radius: f32, frac: f32) {
        let width = 5.0 * self.s;
        self.painter.circle_stroke(centre, radius, Stroke::new(width, self.c("secondaryContainer")));
        let steps = 40;
        let points: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + frac * std::f32::consts::TAU * i as f32 / steps as f32;
                centre + vec2(a.cos(), a.sin()) * radius
            })
            .collect();
        self.painter.add(Shape::line(points, PathStroke::new(width, self.c("secondary"))));
        let r = Rect::from_center_size(centre, vec2(radius * 2.0, radius * 2.0));
        self.reg.add(r, &["secondary", "secondaryContainer"]);
    }
}

/// A rough Caelestia desktop: the bar, a dashboard drawer, the launcher, notifications, a terminal and the
/// colours other apps take. Gives back the height used.
#[allow(clippy::too_many_arguments)]
pub fn paint_caelestia(
    painter: &Painter,
    at: Pos2,
    width: f32,
    cols: &Colours,
    solid: f32,
    reg: &mut KeyReg,
    highlight: Option<&str>,
    ui_palette: &Palette,
) -> f32 {
    let s = width / CAEL_WIDTH;
    let w = CAEL_WIDTH;
    let mut p = Cael { painter, at, s, cols, solid, reg };
    let lc = Align2::LEFT_CENTER;
    let cc = Align2::CENTER_CENTER;
    if solid < 0.999 {
        // a striped "wallpaper" behind the bar and the drawer, so see-through panels show it
        let back = p.r(0.0, 0.0, w, 262.0);
        painter.rect_filled(back, 14.0 * s, p.c("tertiaryContainer"));
        let clip = painter.with_clip_rect(back.shrink(2.0));
        let stripe = p.c("primaryContainer");
        let mut i = -300.0;
        while i < w + 300.0 {
            let pts = [(i, 0.0), (i + 14.0, 0.0), (i + 14.0 - 262.0, 262.0), (i - 262.0, 262.0)]
                .map(|(x, y)| at + vec2(x, y) * s)
                .to_vec();
            clip.add(Shape::convex_polygon(pts, stripe, Stroke::NONE));
            i += 34.0;
        }
    }
    // the bar, down the left side
    let bar = p.r(0.0, 0.0, 36.0, 262.0);
    p.rect(bar, "surface", 12.0, true, None);
    let r = p.r(0.0, 6.0, 36.0, 20.0);
    p.text(r, "◆", "primary", 11.0, Weight::SemiBold, cc);
    for i in 0..5 {
        let y = 34.0 + i as f32 * 20.0 + if i > 1 { 14.0 } else { 0.0 };
        let r = p.r(10.0, y, 16.0, if i == 1 { 30.0 } else { 16.0 });
        match i {
            1 => {
                p.rect(r, "primary", 8.0, false, None);
                p.text(r, "2", "onPrimary", 8.0, Weight::SemiBold, cc);
            }
            0 | 3 => {
                p.rect(r, "surfaceContainerHighest", 8.0, false, None);
                p.text(r, &(i + 1).to_string(), "onSurfaceVariant", 8.0, Weight::SemiBold, cc);
            }
            _ => p.text(r, "·", "outlineVariant", 12.0, Weight::SemiBold, cc),
        }
    }
    let r = p.r(0.0, 150.0, 36.0, 15.0);
    p.text(r, "12", "tertiary", 9.5, Weight::SemiBold, cc);
    let r = p.r(0.0, 165.0, 36.0, 15.0);
    p.text(r, "45", "tertiary", 9.5, Weight::SemiBold, cc);
    for (i, g) in ["◉", "♪"].iter().enumerate() {
        let r = p.r(0.0, 186.0 + i as f32 * 18.0, 36.0, 16.0);
        p.text(r, g, "onSurfaceVariant", 10.0, Weight::Regular, cc);
    }
    let r = p.r(0.0, 236.0, 36.0, 18.0);
    p.text(r, "◉", "error", 12.0, Weight::SemiBold, cc);
    // the dashboard drawer
    let dash = p.r(46.0, 0.0, w - 46.0, 262.0);
    p.rect(dash, "surface", 16.0, true, None);
    let x0 = 46.0 + 12.0;
    let dw = w - 46.0 - 24.0;
    for (i, t) in ["Dashboard", "Media", "Stats"].iter().enumerate() {
        let r = p.r(x0 + i as f32 * dw / 3.0, 6.0, dw / 3.0, 22.0);
        let (key, weight) =
            if i == 0 { ("primary", Weight::SemiBold) } else { ("onSurfaceVariant", Weight::Regular) };
        p.text(r, t, key, 10.5, weight, cc);
    }
    let under = p.r(x0, 30.0, dw, 1.0);
    painter.rect_filled(under, 0.0, p.c("outlineVariant"));
    p.reg.add(under.expand2(vec2(0.0, 2.0)), &["outlineVariant"]);
    let ind = p.r(x0 + dw / 6.0 - 18.0, 28.0, 36.0, 3.0);
    p.rect(ind, "primary", 1.5, false, None);
    // the user card and the clock
    let card_w = dw * 0.58;
    let card = p.r(x0, 40.0, card_w, 64.0);
    p.rect(card, "tertiaryContainer", 12.0, false, None);
    let av = p.r(x0 + 10.0, 52.0, 40.0, 40.0);
    painter.circle_filled(av.center(), av.width() / 2.0, p.c("primaryContainer"));
    p.reg.add(av, &["primaryContainer"]);
    p.text(av, "B", "onPrimaryContainer", 15.0, Weight::SemiBold, cc);
    let r = p.r(x0 + 60.0, 52.0, card_w - 64.0, 20.0);
    p.text(r, "blank", "onTertiaryContainer", 12.0, Weight::SemiBold, lc);
    let r = p.r(x0 + 60.0, 72.0, card_w - 64.0, 18.0);
    p.text(r, "up 3 hours", "onTertiaryContainer", 10.0, Weight::Regular, lc);
    let ck_x = x0 + card_w + 8.0;
    let ck_w = 46.0 + w - 46.0 - 12.0 - ck_x;
    let ck = p.r(ck_x, 40.0, ck_w, 64.0);
    p.rect(ck, "surfaceContainer", 12.0, false, None);
    let r = p.r(ck_x, 44.0, ck_w, 36.0);
    p.text(r, "12:45", "tertiary", 17.0, Weight::SemiBold, cc);
    let r = p.r(ck_x, 78.0, ck_w, 20.0);
    p.text(r, "Friday", "onSurfaceVariant", 9.5, Weight::Regular, cc);
    // resource rings
    let rr = p.r(x0, 112.0, dw, 64.0);
    p.rect(rr, "surfaceContainer", 12.0, false, None);
    for (i, (name, frac)) in [("CPU", 0.62), ("MEM", 0.41), ("GPU", 0.25)].iter().enumerate() {
        let cx = x0 + 30.0 + i as f32 * (dw - 60.0) / 2.0;
        p.ring(at + vec2(cx, 112.0 + 27.0) * s, 18.0 * s, *frac);
        let r = p.r(cx - 24.0, 112.0 + 47.0, 48.0, 14.0);
        p.text(r, name, "onSurfaceVariant", 8.5, Weight::SemiBold, cc);
    }
    // a slider, a switch on and off
    let y = 186.0;
    let track = p.r(x0, y + 6.0, dw * 0.55, 8.0);
    p.rect(track, "secondaryContainer", 4.0, false, None);
    let fill = p.r(x0, y + 6.0, dw * 0.33, 8.0);
    p.rect(fill, "primary", 4.0, false, None);
    let knob = p.r(x0 + dw * 0.33 - 3.0, y + 1.0, 6.0, 18.0);
    p.rect(knob, "primary", 3.0, false, None);
    let on_x = x0 + dw * 0.55 + 14.0;
    let sw_on = p.r(on_x, y + 1.0, 34.0, 18.0);
    p.rect(sw_on, "primary", 9.0, false, None);
    let k = p.r(on_x + 34.0 - 16.0, y + 3.0, 14.0, 14.0);
    painter.circle_filled(k.center(), k.width() / 2.0, p.c("onPrimary"));
    p.reg.add(k, &["onPrimary"]);
    let sw_off = p.r(on_x + 42.0, y + 1.0, 34.0, 18.0);
    p.rect(sw_off, "surfaceContainerHighest", 9.0, false, Some("outline"));
    let k = p.r(on_x + 46.0, y + 5.0, 10.0, 10.0);
    painter.circle_filled(k.center(), k.width() / 2.0, p.c("outline"));
    // icon buttons and a search field
    let y = 216.0;
    for (i, (bg, fg, g)) in [
        ("secondaryContainer", "onSecondaryContainer", "☾"),
        ("secondaryContainer", "onSecondaryContainer", "✈"),
        ("tertiaryContainer", "onTertiaryContainer", "♫"),
        ("primaryContainer", "onPrimaryContainer", "⚙"),
    ]
    .iter()
    .enumerate()
    {
        let b = p.r(x0 + i as f32 * 42.0, y, 34.0, 34.0);
        p.rect(b, bg, 12.0, false, None);
        p.text(b, g, fg, 13.0, Weight::Regular, cc);
    }
    let tf = p.r(x0 + 4.0 * 42.0 + 4.0, y + 2.0, dw - 4.0 * 42.0 - 4.0, 30.0);
    p.rect(tf, "surfaceContainerHigh", 15.0, false, Some("outline"));
    p.text(tf.shrink2(vec2(12.0 * s, 0.0)), "Search…", "onSurfaceVariant", 10.5, Weight::Regular, lc);

    // the launcher
    let mut y = 274.0;
    let lau = p.r(0.0, y, w, 128.0);
    p.rect(lau, "surfaceContainer", 16.0, true, None);
    let fld = p.r(12.0, y + 10.0, w - 24.0, 28.0);
    p.rect(fld, "surfaceContainerHigh", 14.0, false, None);
    p.text(
        fld.shrink2(vec2(14.0 * s, 0.0)),
        "🔍  Search apps…",
        "onSurfaceVariant",
        11.0,
        Weight::Regular,
        lc,
    );
    for (i, name) in ["Files", "Browser", "Terminal"].iter().enumerate() {
        let r = p.r(12.0, y + 44.0 + i as f32 * 26.0, w - 24.0, 24.0);
        if i == 0 {
            p.rect(r, "primary", 10.0, false, None);
        }
        let (key, weight) =
            if i == 0 { ("onPrimary", Weight::SemiBold) } else { ("onSurface", Weight::Regular) };
        p.text(r.shrink2(vec2(12.0 * s, 0.0)), name, key, 11.0, weight, lc);
        if i > 0 {
            p.text(
                r.shrink2(vec2(12.0 * s, 0.0)),
                "app",
                "outline",
                9.5,
                Weight::Regular,
                Align2::RIGHT_CENTER,
            );
        }
    }
    // notifications: a normal one, an error and a success toast
    y += 140.0;
    let nt = p.r(0.0, y, w, 50.0);
    p.rect(nt, "surfaceContainerHigh", 14.0, false, Some("outlineVariant"));
    let r = p.r(12.0, y + 6.0, w - 24.0, 18.0);
    p.text(r, "Screenshot saved", "onSurface", 11.5, Weight::SemiBold, lc);
    let r = p.r(12.0, y + 25.0, w - 24.0, 18.0);
    p.text(r, "Click to open it in the image viewer", "onSurfaceVariant", 10.0, Weight::Regular, lc);
    y += 58.0;
    let half = (w - 8.0) / 2.0;
    let er = p.r(0.0, y, half, 34.0);
    p.rect(er, "errorContainer", 12.0, false, None);
    p.text(
        er.shrink2(vec2(12.0 * s, 0.0)),
        "✕  Wrong password",
        "onErrorContainer",
        10.5,
        Weight::SemiBold,
        lc,
    );
    let ok = p.r(half + 8.0, y, half, 34.0);
    p.rect(ok, "successContainer", 12.0, false, None);
    p.text(ok.shrink2(vec2(12.0 * s, 0.0)), "✓  Connected", "onSuccessContainer", 10.5, Weight::SemiBold, lc);
    y += 44.0;
    // a terminal
    let term = p.r(0.0, y, w, 96.0);
    p.rect(term, "surface", 12.0, false, Some("outlineVariant"));
    let r = p.r(12.0, y + 8.0, 14.0, 16.0);
    p.text(r, "❯", "term2", 11.0, Weight::SemiBold, lc);
    let r = p.r(28.0, y + 8.0, w - 40.0, 16.0);
    p.text(r, "ls ~/Pictures", "onSurface", 11.0, Weight::Regular, lc);
    let cur = p.r(124.0, y + 9.0, 7.0, 14.0);
    p.rect(cur, "secondary", 0.0, false, None);
    let bw = (w - 24.0) / 8.0;
    for row in 0..2 {
        for i in 0..8 {
            let key = format!("term{}", i + row * 8);
            let r = p.r(12.0 + i as f32 * bw, y + 32.0 + row as f32 * 22.0, bw - 3.0, 18.0);
            p.rect(r, &key, 4.0, false, None);
        }
    }
    let r = p.r(12.0, y + 76.0, w - 24.0, 16.0);
    p.text(r, "0  1  2  3  4  5  6  7   (top: normal, bottom: bright)", "outline", 8.5, Weight::Regular, lc);
    y += 106.0;
    // what other apps take
    let kde: Vec<&str> = table::group_keys("kde").into_iter().step_by(2).collect();
    for (title, keys) in [
        ("APPS (btop, cava, Zed…)", table::group_keys("named")),
        ("STEPS", table::group_keys("steps")),
        ("KDE / QT", kde),
    ] {
        let keys: Vec<&str> = keys.into_iter().filter(|k| cols.contains_key(*k)).collect();
        if keys.is_empty() {
            continue;
        }
        let r = p.r(0.0, y, w, 14.0);
        painter.text(
            r.left_center(),
            Align2::LEFT_CENTER,
            title,
            fonts::font(8.5 * s, Weight::SemiBold, true),
            ui_palette.text_muted,
        );
        y += 16.0;
        let cw = w / keys.len() as f32;
        for (i, k) in keys.iter().enumerate() {
            let r = p.r(i as f32 * cw, y, cw - 2.0, 16.0);
            p.rect(r, k, 3.0, false, None);
        }
        y += 24.0;
    }
    // where the highlighted colour is used
    if let Some(key) = highlight {
        let found = p.reg.rects(key);
        for r in &found {
            let r = r.expand(3.0);
            painter.rect_stroke(r, 6.0, Stroke::new(4.0, Color32::from_black_alpha(170)), StrokeKind::Middle);
            painter.rect_stroke(r, 6.0, Stroke::new(2.0, ui_palette.primary), StrokeKind::Middle);
        }
        let name = table::info(key).1;
        let tag = if found.is_empty() { format!("{name}: not in this preview") } else { name };
        let font = fonts::font(10.0, Weight::SemiBold, false);
        let galley = painter.layout_no_wrap(tag, font, ui_palette.on_primary);
        let tw = galley.size().x + 18.0;
        let left = at.x;
        let top = match found.iter().min_by(|a, b| a.min.y.total_cmp(&b.min.y)) {
            Some(r) => pos2(r.min.x.clamp(left, left + width - tw), (r.min.y - 24.0).max(at.y)),
            None => pos2(left + width - tw, at.y),
        };
        let tr = Rect::from_min_size(top, vec2(tw, 20.0));
        painter.rect_filled(tr, 10.0, ui_palette.primary);
        painter.galley(tr.center() - galley.size() / 2.0, galley, ui_palette.on_primary);
    }
    y * s
}

/// How high the Caelestia picture is at this width.
pub fn caelestia_height(width: f32, cols: &Colours) -> f32 {
    let mut y = 274.0 + 140.0 + 58.0 + 44.0 + 106.0;
    for gid in ["named", "steps", "kde"] {
        if table::group_keys(gid).iter().any(|k| cols.contains_key(*k)) {
            y += 40.0;
        }
    }
    y * width / CAEL_WIDTH
}

fn stripes(painter: &Painter, area: Rect, back: Color32, stripe: Color32) {
    painter.rect_filled(area, 0.0, back);
    let clip = painter.with_clip_rect(area);
    let mut x = area.min.x - 120.0;
    while x < area.max.x + 120.0 {
        clip.rect_filled(Rect::from_min_size(pos2(x, area.min.y), vec2(10.0, area.height())), 0.0, stripe);
        x += 28.0;
    }
}

/// Windows over a striped wallpaper at their glass, and one of Luminescent's own panels. Gives back the height.
#[allow(clippy::too_many_arguments)]
pub fn paint_glass(
    painter: &Painter,
    at: Pos2,
    w: f32,
    p: &Palette,
    active: f32,
    inactive: f32,
    lum_on: bool,
    amount: f32,
) -> f32 {
    let wall = Rect::from_min_size(at, vec2(w, 240.0));
    stripes(painter, wall, p.primary_muted, p.primary);
    let font = fonts::font(12.0, Weight::Regular, false);
    for (x, y, op, name) in [(18.0, 28.0, inactive, "not focused"), (w * 0.38, 70.0, active, "focused")] {
        let win = Rect::from_min_size(at + vec2(x, y), vec2(w * 0.55, 140.0));
        painter.rect_filled(win, 10.0, alpha(p.bg_card, op));
        painter.rect_stroke(win, 10.0, Stroke::new(1.0, p.border), StrokeKind::Inside);
        painter.text(
            win.min + vec2(12.0, 10.0),
            Align2::LEFT_TOP,
            format!("{name} · {} %", (op * 100.0).round()),
            font.clone(),
            p.text_primary,
        );
    }
    let wall = Rect::from_min_size(at + vec2(0.0, 240.0), vec2(w, 134.0));
    stripes(painter, wall, p.primary_muted, p.primary);
    let panel = Rect::from_min_size(at + vec2(w * 0.12, 252.0), vec2(w * 0.76, 110.0));
    let radius = f32::from(p.radius);
    painter.rect_filled(panel, radius, alpha(p.bg_base, if lum_on { amount } else { 1.0 }));
    painter.rect_stroke(panel, radius, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let text = if lum_on {
        format!("A Luminescent panel · glass, {} % solid", (amount * 100.0).round())
    } else {
        "A Luminescent panel · no glass".to_owned()
    };
    painter.text(panel.min + vec2(14.0, 12.0), Align2::LEFT_TOP, text, font, p.text_primary);
    374.0
}

/// Two windows on a plain desktop: the one you're using and another, with the theme's borders.
pub fn paint_borders(
    painter: &Painter,
    at: Pos2,
    w: f32,
    p: &Palette,
    active: (Color32, Option<Color32>, f32),
    other: Color32,
) -> f32 {
    let area = Rect::from_min_size(at, vec2(w, 230.0));
    painter.rect_filled(area, 0.0, p.bg_frame);
    let font = fonts::font(12.0, Weight::Regular, false);
    for (rect, focused) in [
        (Rect::from_min_size(at + vec2(14.0, 16.0), vec2(w * 0.5, 196.0)), false),
        (Rect::from_min_size(at + vec2(w * 0.5 + 24.0, 16.0), vec2(w * 0.5 - 38.0, 196.0)), true),
    ] {
        painter.rect_filled(rect, 10.0, p.bg_card);
        match (focused, active.1) {
            (true, Some(second)) => {
                // a gradient border: the outline drawn in short pieces, each in its own mix of the two
                let (sin, cos) = (-active.2.to_radians()).sin_cos();
                let dir = vec2(cos, sin);
                let half = (rect.width() * cos.abs() + rect.height() * sin.abs()) / 2.0;
                let outline = rounded_outline(rect.shrink(1.5), 10.0);
                for pair in outline.windows(2) {
                    let mid = pos2((pair[0].x + pair[1].x) / 2.0, (pair[0].y + pair[1].y) / 2.0);
                    let t = ((mid - rect.center()).dot(dir) / half.max(1.0) + 1.0) / 2.0;
                    let colour = mix32(active.0, second, t.clamp(0.0, 1.0));
                    painter.line_segment([pair[0], pair[1]], Stroke::new(3.0, colour));
                }
            }
            _ => {
                let colour = if focused { active.0 } else { other };
                painter.rect_stroke(rect, 10.0, Stroke::new(3.0, colour), StrokeKind::Inside);
            }
        }
        let (text, colour) = if focused {
            ("The window you're using", p.text_primary)
        } else {
            ("Another window", p.text_muted)
        };
        let words = painter.layout(text.to_owned(), font.clone(), colour, rect.width() - 24.0);
        painter.with_clip_rect(rect.shrink(4.0)).galley(rect.min + vec2(12.0, 10.0), words, colour);
    }
    230.0
}

fn mix32(a: Color32, b: Color32, t: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// The points around a rounded rectangle, clockwise from the top left.
fn rounded_outline(r: Rect, rad: f32) -> Vec<Pos2> {
    let mut pts = Vec::new();
    let corners = [
        (pos2(r.max.x - rad, r.min.y + rad), -90.0_f32),
        (pos2(r.max.x - rad, r.max.y - rad), 0.0),
        (pos2(r.min.x + rad, r.max.y - rad), 90.0),
        (pos2(r.min.x + rad, r.min.y + rad), 180.0),
    ];
    for (centre, start) in corners {
        for i in 0..=6 {
            let a = (start + 15.0 * i as f32).to_radians();
            pts.push(centre + vec2(a.cos(), a.sin()) * rad);
        }
    }
    pts.push(pts[0]);
    pts
}

fn colour_of(s: &Colours, key: &str) -> Color32 {
    c32(s.get(key))
}

/// A terminal in these colours with the start-up the theme sets (`draw_terminal`). `narrow` is how a narrow
/// terminal does it (`hide`, `top` or `text`), empty for a wide one. Gives back the height drawn.
pub fn paint_terminal(
    painter: &Painter,
    area: Rect,
    s: &Colours,
    term: &Map<String, Value>,
    narrow: &str,
) -> f32 {
    let g = term.get("greeting").and_then(Value::as_object).cloned().unwrap_or_default();
    let on = g.get("on").and_then(Value::as_bool).unwrap_or(false);
    let opacity = term.get("opacity").and_then(Value::as_f64).unwrap_or(1.0) as f32;
    let px = if narrow.is_empty() { 11.0 } else { 10.0 };
    let font = fonts::font(px, Weight::Regular, true);
    let lh = px + 4.0;
    let cw = painter.layout_no_wrap("M".to_owned(), font.clone(), Color32::WHITE).size().x;
    let (x0, mut y) = (area.min.x + 12.0, area.min.y + 12.0);
    let fg = colour_of(s, "foreground");
    let slot = |key: Option<&Value>| {
        s.get(key.and_then(Value::as_str).unwrap_or("colour16")).map_or(fg, |v| c32(Some(v)))
    };
    let mut lines: Vec<(Pos2, String, Color32)> = Vec::new();
    let mut dots: Vec<(Pos2, Color32)> = Vec::new();
    if on && let Some(text) = g.get("text").and_then(Value::as_str).filter(|t| !t.is_empty()) {
        let tc = slot(g.get("colour"));
        for line in text.split('\n').take(8) {
            lines.push((pos2(x0, y), line.to_owned(), tc));
            y += lh;
        }
        y += 4.0;
    }
    let info = if on { g.get("info").and_then(Value::as_str).unwrap_or("own") } else { "own" };
    let show_info = !(on && (info == "none" || narrow == "text"));
    let has_logo = term.get("logo").and_then(Value::as_str).is_some_and(|l| !l.is_empty())
        && narrow != "hide"
        && narrow != "text";
    let pos = if narrow == "top" {
        "top"
    } else {
        term.get("logo_position").and_then(Value::as_str).unwrap_or("left")
    };
    let mut pic: Option<Rect> = None;
    let mut ix = x0;
    if show_info && has_logo {
        let mut lw = term.get("logo_width").and_then(Value::as_f64).unwrap_or(30.0) as f32 * cw * 0.5;
        if narrow == "top" {
            lw = lw.min(area.width() - 24.0);
        }
        let pad = term.get("logo_padding").and_then(Value::as_f64).unwrap_or(2.0) as f32 * cw;
        let top = y + term.get("logo_padding_top").and_then(Value::as_f64).unwrap_or(0.0) as f32 * lh;
        let size = vec2(lw, lw * 0.8);
        let rect = match pos {
            "right" => Rect::from_min_size(pos2(area.max.x - 12.0 - pad - size.x, top), size),
            _ => Rect::from_min_size(pos2(x0 + pad, top), size),
        };
        if pos == "top" {
            y = rect.max.y + 6.0;
        } else if pos != "right" {
            ix = rect.max.x + pad;
        }
        pic = Some(rect);
    }
    if show_info {
        let items: Vec<(String, String, String)> = if on && info == "luminescent" {
            g.get("lines")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_object)
                        .map(|l| {
                            let get =
                                |k: &str, d: &str| l.get(k).and_then(Value::as_str).unwrap_or(d).to_owned();
                            (get("label", ""), get("colour", "colour16"), get("type", ""))
                        })
                        .collect()
                })
                .unwrap_or_default()
        } else {
            [
                ("kernel", "brightBlue", "kernel"),
                ("shell", "green", "shell"),
                ("mem", "yellow", "memory"),
                ("uptime", "colour16", "uptime"),
            ]
            .iter()
            .map(|(a, b, c)| ((*a).to_owned(), (*b).to_owned(), (*c).to_owned()))
            .collect()
        };
        let sample = |t: &str| match t {
            "os" => "CachyOS x86_64",
            "kernel" => "Linux 6.18",
            "uptime" => "4 hours",
            "shell" => "fish 4.0",
            "packages" => "1394 (pacman)",
            "memory" => "6.2 / 31 GiB",
            "cpu" => "Ryzen 7",
            "gpu" => "Radeon",
            "wm" => "Hyprland",
            "terminal" => "kitty",
            "disk" => "120 / 930 GiB",
            "battery" => "80 %",
            "host" => "Desktop",
            "title" => "blank@cachyos",
            "localip" => "192.168.1.4",
            "datetime" => "12:45",
            _ => "",
        };
        let boxed =
            on && info == "luminescent" && g.get("style").and_then(Value::as_str).unwrap_or("box") == "box";
        let mut iy = if pos == "left" { pic.map_or(y, |r| r.min.y) } else { y };
        let edge = slot(g.get("colour"));
        if boxed {
            lines.push((pos2(ix, iy), format!("╭{}", "─".repeat(18)), edge));
            iy += lh;
        }
        for (name, colour, kind) in items {
            if kind == "colors" {
                for (i, n) in lum_desktop::terminal::NAMES[4..20].iter().step_by(2).enumerate() {
                    let x = ix + if boxed { 2.0 } else { 0.0 } * cw + i as f32 * (cw + 4.0);
                    dots.push((pos2(x + cw / 2.0, iy + lh / 2.0), colour_of(s, n)));
                }
                iy += lh;
                continue;
            }
            let key = format!("{}{:<7}", if boxed { "│ " } else { "" }, name);
            let width = cw * (key.chars().count() as f32 + 2.0);
            lines.push((pos2(ix, iy), key, slot(Some(&Value::String(colour)))));
            lines.push((pos2(ix + width, iy), sample(&kind).to_owned(), fg));
            iy += lh;
        }
        if boxed {
            lines.push((pos2(ix, iy), format!("╰{}", "─".repeat(18)), edge));
            iy += lh;
        }
        y = iy.max(pic.map_or(0.0, |r| r.max.y)) + 6.0;
    }
    let rows_y = y;
    y += 2.0 * 20.0 + 6.0;
    let prompt_y = y;
    y += lh + 10.0;
    let box_rect = Rect::from_min_max(area.min, pos2(area.max.x, y));
    painter.rect_filled(box_rect.shrink(0.5), 12.0, alpha(colour_of(s, "background"), opacity));
    painter.rect_stroke(
        box_rect.shrink(0.5),
        12.0,
        Stroke::new(1.0, colour_of(s, "brightBlack")),
        StrokeKind::Inside,
    );
    let clip = painter.with_clip_rect(box_rect.shrink(4.0));
    if let Some(r) = pic {
        clip.rect_filled(r, 6.0, alpha(colour_of(s, "colour16"), 0.35));
        clip.text(
            r.center(),
            Align2::CENTER_CENTER,
            "picture",
            fonts::font(10.0, Weight::Regular, false),
            fg,
        );
    }
    for (at, text, colour) in lines {
        clip.text(at, Align2::LEFT_TOP, text, font.clone(), colour);
    }
    for (centre, colour) in dots {
        clip.circle_filled(centre, cw / 2.0, colour);
    }
    let bw = (area.width() - 24.0) / 8.0;
    for (row, pre) in ["", "bright"].iter().enumerate() {
        for (i, n) in
            ["black", "red", "green", "yellow", "blue", "purple", "cyan", "white"].iter().enumerate()
        {
            let key = if pre.is_empty() {
                (*n).to_owned()
            } else {
                format!("bright{}{}", n[..1].to_uppercase(), &n[1..])
            };
            let r = Rect::from_min_size(
                pos2(area.min.x + 12.0 + i as f32 * bw, rows_y + row as f32 * 20.0),
                vec2(bw - 4.0, 16.0),
            );
            clip.rect_filled(r, 0.0, colour_of(s, &key));
        }
    }
    clip.text(pos2(area.min.x + 12.0, prompt_y), Align2::LEFT_TOP, "❯", font.clone(), colour_of(s, "green"));
    clip.text(pos2(area.min.x + 28.0, prompt_y), Align2::LEFT_TOP, "ls ~/Pictures", font.clone(), fg);
    let after = painter.layout_no_wrap("ls ~/Pictures".to_owned(), font, fg).size().x;
    let cursor =
        Rect::from_min_size(pos2(area.min.x + 31.0 + after, prompt_y + 1.0), vec2(cw * 0.8, lh - 4.0));
    clip.rect_filled(cursor, 0.0, colour_of(s, "cursorColor"));
    y - area.min.y
}

/// The cursor, cava's bars and cmatrix's letters as the theme sets them. Gives back the height.
pub fn paint_more(
    painter: &Painter,
    at: Pos2,
    w: f32,
    p: &Palette,
    cursor: Option<Color32>,
    cava: Option<(Vec<Color32>, Option<Color32>)>,
    cmatrix: Option<Color32>,
) -> f32 {
    let font = fonts::font(11.0, Weight::Regular, false);
    let mut y = at.y;
    // the cursor: an arrow in its colour
    let area = Rect::from_min_size(pos2(at.x, y), vec2(w, 90.0));
    painter.rect_filled(area, 10.0, p.bg_card);
    let tip = area.min + vec2(30.0, 18.0);
    let arrow =
        [(0.0, 0.0), (0.0, 44.0), (11.0, 34.0), (19.0, 52.0), (26.0, 49.0), (18.0, 31.0), (32.0, 31.0)]
            .map(|(x, y)| tip + vec2(x, y))
            .to_vec();
    let fill = cursor.unwrap_or(Color32::from_gray(20));
    painter.add(Shape::convex_polygon(
        vec![arrow[0], arrow[1], arrow[2], arrow[5], arrow[6]],
        fill,
        Stroke::NONE,
    ));
    painter.add(Shape::convex_polygon(vec![arrow[2], arrow[3], arrow[4], arrow[5]], fill, Stroke::NONE));
    painter.add(Shape::closed_line(arrow, Stroke::new(1.5, Color32::WHITE)));
    let text = if cursor.is_some() { "The cursor in the theme's colour" } else { "The cursor" };
    painter.text(area.min + vec2(80.0, 40.0), Align2::LEFT_CENTER, text, font.clone(), p.text_primary);
    y += 102.0;
    // cava
    if let Some((colours, back)) = cava {
        let area = Rect::from_min_size(pos2(at.x, y), vec2(w, 90.0));
        painter.rect_filled(area, 10.0, back.unwrap_or(Color32::from_gray(16)));
        let n = 24;
        let bw = (w - 24.0) / n as f32;
        for i in 0..n {
            let h = 10.0 + 60.0 * ((i as f32 * 0.7).sin().abs() * 0.7 + (i as f32 * 0.23).cos().abs() * 0.3);
            let r = Rect::from_min_max(
                pos2(area.min.x + 12.0 + i as f32 * bw, area.max.y - 10.0 - h),
                pos2(area.min.x + 12.0 + (i + 1) as f32 * bw - 2.0, area.max.y - 10.0),
            );
            if colours.len() < 2 {
                painter.rect_filled(r, 1.0, colours.first().copied().unwrap_or(p.primary));
            } else {
                // the gradient goes up the bar, one step at a time
                let steps = colours.len();
                let step_h = 60.0 / steps as f32;
                for (k, c) in colours.iter().enumerate() {
                    let lo = r.max.y - k as f32 * step_h;
                    let piece =
                        Rect::from_min_max(pos2(r.min.x, (lo - step_h).max(r.min.y)), pos2(r.max.x, lo));
                    if piece.height() > 0.0 && lo > r.min.y {
                        painter.rect_filled(piece, 0.0, *c);
                    }
                }
            }
        }
        y += 102.0;
    }
    // cmatrix
    if let Some(c) = cmatrix {
        let area = Rect::from_min_size(pos2(at.x, y), vec2(w, 110.0));
        painter.rect_filled(area, 10.0, Color32::from_gray(10));
        let clip = painter.with_clip_rect(area.shrink(4.0));
        let mono = fonts::font(11.0, Weight::Regular, true);
        // cmatrix's half-width katakana are in no bundled font, so letters of other scripts stand in
        let glyphs = ['λ', 'Ξ', '7', 'ж', 'Ψ', '2', '∑', 'Ω', '0', '¥'];
        let cols = (w / 14.0) as usize;
        for col in 0..cols {
            let len = 3 + (col * 7) % 6;
            let start = (col * 13) % 5;
            for k in 0..len {
                let ch = glyphs[(col + k) % glyphs.len()];
                let fade = 1.0 - k as f32 / len as f32;
                let colour = if k + 1 == len { Color32::WHITE } else { alpha(c, 0.35 + 0.65 * (1.0 - fade)) };
                clip.text(
                    pos2(area.min.x + 8.0 + col as f32 * 14.0, area.min.y + 6.0 + (start + k) as f32 * 14.0),
                    Align2::LEFT_TOP,
                    ch.to_string(),
                    mono.clone(),
                    colour,
                );
            }
        }
        y += 122.0;
    }
    y - at.y
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_finds_the_smallest_thing_under_the_pointer() {
        let mut reg = KeyReg::default();
        reg.add(Rect::from_min_size(pos2(0.0, 0.0), vec2(100.0, 100.0)), &["surface"]);
        reg.add(Rect::from_min_size(pos2(10.0, 10.0), vec2(10.0, 10.0)), &["primary", "onPrimary"]);
        assert_eq!(reg.at(pos2(12.0, 12.0)).as_deref(), Some("primary"));
        assert_eq!(reg.at(pos2(50.0, 50.0)).as_deref(), Some("surface"));
        assert_eq!(reg.rects("onPrimary").len(), 1);
        assert!(reg.at(pos2(500.0, 5.0)).is_none());
    }
}
