//! Hearing Guard's pictures, painted directly: the level bar, the segment meter, the safe-time curve and the
//! TODAY and WEEK charts. Each only paints into the rect it is given; hover tooltips are the caller's.

use egui::{Align2, Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use lum_audio::dsp::{AUDIBLE_DB, fmt_duration, safe_seconds};
use lum_audio::guard::TodayBars;

use crate::fonts::Weight;
use crate::theme::{Tokens, alpha};

pub const GREEN: Color32 = Color32::from_rgb(0x3F, 0xBF, 0x74);
pub const AMBER: Color32 = Color32::from_rgb(0xE0, 0xAE, 0x3F);
pub const RED: Color32 = Color32::from_rgb(0xE8, 0x64, 0x5E);

/// Green well under the limit, amber within 5 dB of it, red over it.
pub fn level_colour(db: f64, limit: f64) -> Color32 {
    if db < limit - 5.0 {
        GREEN
    } else if db < limit {
        AMBER
    } else {
        RED
    }
}

/// A thin rounded bar filled to `frac`.
pub fn bar(painter: &Painter, rect: Rect, frac: f64, colour: Color32, tokens: &Tokens) {
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, radius, tokens.p.bg_frame);
    let frac = frac.clamp(0.0, 1.0) as f32;
    if frac > 0.0 {
        let w = (rect.width() * frac).max(rect.height());
        painter.rect_filled(Rect::from_min_size(rect.min, vec2(w, rect.height())), radius, colour);
    }
}

const SEGMENTS: usize = 30;
const METER_LO: f64 = 40.0;
const METER_HI: f64 = 100.0;

/// How many of the meter's segments are lit for `db`.
pub fn lit_segments(db: Option<f64>) -> usize {
    db.map_or(0, |db| {
        ((db.clamp(METER_LO, METER_HI) - METER_LO) / (METER_HI - METER_LO) * SEGMENTS as f64).round() as usize
    })
}

/// The live level as 30 segments from 40 to 100 dB: green, then amber, then red; unlit ones faint.
pub fn segment_meter(painter: &Painter, rect: Rect, db: Option<f64>, limit: f64) {
    let lit = lit_segments(db);
    let gap = 2.0;
    let w = (rect.width() - gap * (SEGMENTS - 1) as f32) / SEGMENTS as f32;
    for i in 0..SEGMENTS {
        let mid = METER_LO + (i as f64 + 0.5) / SEGMENTS as f64 * (METER_HI - METER_LO);
        let c = level_colour(mid, limit);
        let c = if i < lit { c } else { alpha(c, 0.18) };
        let r =
            Rect::from_min_size(pos2(rect.min.x + i as f32 * (w + gap), rect.min.y), vec2(w, rect.height()));
        painter.rect_filled(r, 1.0, c);
    }
}

/// Labels spread edge to edge under a bar ("40 70 85 100").
pub fn scale(painter: &Painter, rect: Rect, labels: &[&str], tokens: &Tokens) {
    let font = tokens.font(10.5, Weight::Regular, true);
    let n = labels.len().max(2) - 1;
    for (i, label) in labels.iter().enumerate() {
        let x = rect.min.x + rect.width() * i as f32 / n as f32;
        let align = match i {
            0 => Align2::LEFT_TOP,
            i if i == labels.len() - 1 => Align2::RIGHT_TOP,
            _ => Align2::CENTER_TOP,
        };
        painter.text(pos2(x, rect.min.y), align, *label, font.clone(), tokens.p.text_muted);
    }
}

const SAFE_X0: f64 = 70.0;
const SAFE_X1: f64 = 115.0;
const SAFE_GRID: [(f64, &str); 9] = [
    (24.0 * 3600.0, "24 h"),
    (8.0 * 3600.0, "8 h"),
    (4.0 * 3600.0, "4 h"),
    (2.0 * 3600.0, "2 h"),
    (3600.0, "1 h"),
    (1800.0, "30 m"),
    (900.0, "15 m"),
    (300.0, "5 m"),
    (60.0, "1 m"),
];

fn safe_map(db: f64, secs: f64, r: Rect) -> Pos2 {
    let (y0, y1) = (60f64.log10(), (24.0 * 3600f64).log10());
    let x = r.min.x + ((db - SAFE_X0) / (SAFE_X1 - SAFE_X0)) as f32 * r.width();
    let ly = secs.max(1.0).log10().clamp(y0, y1);
    let y = r.max.y - ((ly - y0) / (y1 - y0)) as f32 * r.height();
    pos2(x, y)
}

/// Allowed listening time against level, with the limit and the current level marked.
pub fn safe_time(painter: &Painter, rect: Rect, current: Option<f64>, limit: f64, tokens: &Tokens) {
    let p = &tokens.p;
    let r = Rect::from_min_max(rect.min + vec2(46.0, 8.0), rect.max - vec2(10.0, 22.0));
    let font = tokens.font(10.5, Weight::Regular, true);
    let grid = Stroke::new(1.0, p.border);
    for (secs, label) in SAFE_GRID {
        let y = safe_map(SAFE_X0, secs, r).y;
        painter.hline(r.x_range(), y, grid);
        painter.text(pos2(r.min.x - 6.0, y), Align2::RIGHT_CENTER, label, font.clone(), p.text_muted);
    }
    for db in (SAFE_X0 as i32..=SAFE_X1 as i32).step_by(5) {
        let x = safe_map(f64::from(db), 60.0, r).x;
        painter.vline(x, r.y_range(), grid);
        painter.text(pos2(x, r.max.y + 4.0), Align2::CENTER_TOP, db.to_string(), font.clone(), p.text_muted);
    }
    let points: Vec<Pos2> = (0..=((SAFE_X1 - SAFE_X0) * 2.0) as usize)
        .map(|i| {
            let db = SAFE_X0 + i as f64 * 0.5;
            safe_map(db, safe_seconds(db), r)
        })
        .collect();
    let (bad, good) = (alpha(RED, 26.0 / 255.0), alpha(GREEN, 20.0 / 255.0));
    let mut mesh = Mesh::default();
    for pair in points.windows(2) {
        for (edge, colour) in [(r.min.y, bad), (r.max.y, good)] {
            let i = mesh.vertices.len() as u32;
            for at in [pair[0], pair[1], pos2(pair[1].x, edge), pos2(pair[0].x, edge)] {
                mesh.colored_vertex(at, colour);
            }
            mesh.add_triangle(i, i + 1, i + 2);
            mesh.add_triangle(i, i + 2, i + 3);
        }
    }
    painter.add(mesh);
    painter.add(Shape::line(points, Stroke::new(2.0, p.primary)));

    let lx = safe_map(limit, 60.0, r).x;
    painter.extend(Shape::dashed_line(
        &[pos2(lx, r.min.y), pos2(lx, r.max.y)],
        Stroke::new(1.0, AMBER),
        4.0,
        3.0,
    ));
    painter.text(
        pos2(lx + 3.0, r.max.y - 16.0),
        Align2::LEFT_TOP,
        format!("limit {limit:.0} dB"),
        font.clone(),
        AMBER,
    );

    if let Some(current) =
        current.map(|c| (c * 2.0).round() / 2.0).filter(|c| (SAFE_X0..=SAFE_X1).contains(c))
    {
        let secs = safe_seconds(current);
        let at = safe_map(current, secs, r);
        let colour = if current < limit { GREEN } else { RED };
        painter.circle_filled(at, 4.5, colour);
        let label = format!("{current:.0} dB → {}/day", fmt_duration(secs));
        let galley = painter.layout_no_wrap(label, font, p.text_primary);
        let w = galley.size().x + 8.0;
        let x = if at.x + 8.0 + w < r.max.x { at.x + 8.0 } else { at.x - 8.0 - w };
        painter.galley(pos2(x, at.y - 18.0), galley, p.text_primary);
    }
}

const TODAY_LO: f64 = 30.0;
const TODAY_HI: f64 = 100.0;
const TODAY_AXIS: f32 = 30.0;

/// Where the TODAY chart's bars go inside its rect.
pub fn today_plot(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + vec2(TODAY_AXIS, 6.0), rect.max - vec2(4.0, 18.0))
}

/// The bar under `x`, if it has a level.
pub fn today_hover(rect: Rect, bars: &TodayBars, x: f32) -> Option<usize> {
    let r = today_plot(rect);
    if !(r.min.x..=r.max.x).contains(&x) {
        return None;
    }
    let n = bars.bars.len().max(1);
    let i = ((x - r.min.x) / r.width().max(1.0) * n as f32) as usize;
    bars.bars.get(i).filter(|b| b.1.is_some()).map(|_| i)
}

fn hhmm(m: u32) -> String {
    format!("{:02}:{:02}", m / 60, m % 60)
}

/// The tooltip of one bar.
pub fn today_tip(bars: &TodayBars, i: usize) -> String {
    let (b0, db, secs) = bars.bars[i];
    format!(
        "{}–{}\n{:.0} dB(A) on average\nlistened {}",
        hhmm(b0),
        hhmm(b0 + bars.bucket),
        db.unwrap_or(0.0),
        fmt_duration(secs)
    )
}

/// Today's level from the first sound of the day to now, as bars: the accent, amber near the limit, red over
/// it, on a dB scale with the limit marked.
pub fn today(
    painter: &Painter,
    rect: Rect,
    bars: &TodayBars,
    limit: f64,
    hover: Option<usize>,
    tokens: &Tokens,
) {
    let p = &tokens.p;
    let r = today_plot(rect);
    let y = |db: f64| {
        r.max.y - ((db.clamp(TODAY_LO, TODAY_HI) - TODAY_LO) / (TODAY_HI - TODAY_LO)) as f32 * r.height()
    };
    let font = tokens.font(10.5, Weight::Regular, true);
    for db in [40.0, 60.0, 80.0, 100.0] {
        let at = y(db);
        painter.extend(Shape::dashed_line(
            &[pos2(r.min.x, at), pos2(r.max.x, at)],
            Stroke::new(1.0, p.border),
            1.0,
            2.0,
        ));
        painter.text(
            pos2(rect.min.x + TODAY_AXIS - 6.0, at),
            Align2::RIGHT_CENTER,
            format!("{db:.0}"),
            font.clone(),
            p.text_muted,
        );
    }
    let n = bars.bars.len().max(1);
    let gap = if n < 40 { 3.0 } else { 1.0 };
    let w = ((r.width() - gap * (n - 1) as f32) / n as f32).max(1.0);
    for (i, (_, db, _)) in bars.bars.iter().enumerate() {
        let Some(db) = *db else { continue };
        let x = r.min.x + i as f32 * (w + gap);
        let top = y(db);
        let colour = if db >= limit {
            RED
        } else if db >= limit - 10.0 {
            AMBER
        } else {
            p.primary
        };
        let lit = hover.is_none_or(|h| h == i);
        let (top_colour, bottom_colour) = if lit {
            (colour, alpha(colour, if hover == Some(i) { 0.6 } else { 0.35 }))
        } else {
            (alpha(colour, 200.0 / 255.0), alpha(colour, 0.35))
        };
        let bar = Rect::from_min_max(pos2(x, top), pos2(x + w, r.max.y));
        // a vertical gradient: two colours per corner pair
        let mut mesh = Mesh::default();
        mesh.colored_vertex(bar.left_top(), top_colour);
        mesh.colored_vertex(bar.right_top(), top_colour);
        mesh.colored_vertex(bar.right_bottom(), bottom_colour);
        mesh.colored_vertex(bar.left_bottom(), bottom_colour);
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(mesh);
    }
    let ly = y(limit);
    painter.extend(Shape::dashed_line(
        &[pos2(r.min.x, ly), pos2(r.max.x, ly)],
        Stroke::new(1.0, AMBER),
        4.0,
        3.0,
    ));
    painter.text(
        pos2(r.max.x - 2.0, ly - 2.0),
        Align2::RIGHT_BOTTOM,
        format!("LIMIT {limit:.0}"),
        font.clone(),
        AMBER,
    );
    let (start, end) = bars.span;
    for (frac, align) in [(0.0, Align2::LEFT_TOP), (0.5, Align2::CENTER_TOP), (1.0, Align2::RIGHT_TOP)] {
        let m = (f64::from(start) + frac * f64::from(end - start)) as u32;
        let text = if frac == 1.0 { "NOW".to_owned() } else { hhmm(m) };
        let x = r.min.x + frac as f32 * r.width();
        painter.text(pos2(x, r.max.y + 3.0), align, text, font.clone(), p.text_muted);
    }
}

/// Where the WEEK chart's bars go.
pub fn week_plot(rect: Rect) -> Rect {
    Rect::from_min_max(rect.min + vec2(0.0, 16.0), rect.max - vec2(0.0, 16.0))
}

pub fn week_hover(rect: Rect, days: usize, x: f32) -> Option<usize> {
    let r = week_plot(rect);
    let i = ((x - r.min.x) / r.width().max(1.0) * days.max(1) as f32).floor();
    (i >= 0.0 && (i as usize) < days).then_some(i as usize)
}

/// `MON`, or `TODAY` for the last day.
pub fn week_label(day: &str, today: bool) -> String {
    if today {
        return "TODAY".into();
    }
    day.parse::<jiff::civil::Date>()
        .map_or_else(|_| day.to_owned(), |d| d.strftime("%a").to_string().to_uppercase())
}

pub fn week_tip(day: &str, avg: Option<f64>, dose: f64) -> String {
    let name = day
        .parse::<jiff::civil::Date>()
        .map_or_else(|_| day.to_owned(), |d| d.strftime("%A %d %B").to_string());
    let heard = match avg {
        Some(a) => format!("\n{a:.0} dB(A) on average while playing"),
        None => "\nnothing heard".to_owned(),
    };
    format!("{name}\n{:.0} % of the day's allowance{heard}", dose * 100.0)
}

/// The last days: a bar per day for the dose (the dashed line is 100 % of a day's allowance) with the
/// average level over it.
pub fn week(
    painter: &Painter,
    rect: Rect,
    days: &[(String, Option<f64>, f64)],
    hover: Option<usize>,
    tokens: &Tokens,
) {
    let p = &tokens.p;
    let r = week_plot(rect);
    painter.hline(r.x_range(), r.max.y + 0.5, Stroke::new(1.0, p.border));
    let top = (days.iter().map(|d| d.2).fold(1.0, f64::max) * 1.1).max(1.25);
    let y100 = r.max.y - (f64::from(r.height()) / top) as f32;
    painter.extend(Shape::dashed_line(
        &[pos2(r.min.x, y100), pos2(r.max.x, y100)],
        Stroke::new(1.0, RED),
        4.0,
        3.0,
    ));
    painter.text(
        pos2(r.max.x, y100 - 1.0),
        Align2::RIGHT_BOTTOM,
        "100 %",
        tokens.font(8.5, Weight::Regular, true),
        RED,
    );
    let n = days.len().max(1);
    // a month of them has no room for a name and a number on each
    let many = n > 14;
    let gap = if many { 3.0 } else { 8.0 };
    let w = (r.width() - gap * (n - 1) as f32) / n as f32;
    let font = tokens.font(10.5, Weight::Regular, true);
    for (i, (day, avg, dose)) in days.iter().enumerate() {
        let x = r.min.x + i as f32 * (w + gap);
        let mut h = 0.0;
        if *dose > 0.0 {
            h = ((dose / top).min(1.0) as f32 * r.height()).max(2.0);
            let colour = if *dose < 0.5 {
                GREEN
            } else if *dose < 1.0 {
                AMBER
            } else {
                RED
            };
            let colour = if hover.is_some_and(|h| h != i) { alpha(colour, 0.55) } else { colour };
            painter.rect_filled(Rect::from_min_size(pos2(x, r.max.y - h), vec2(w, h)), 3.0, colour);
        }
        let label_colour = if hover == Some(i) { p.text_primary } else { p.text_muted };
        let back = days.len() - 1 - i;
        if many && back.is_multiple_of(5) {
            let label = day.rsplit('-').next().unwrap_or_default().trim_start_matches('0');
            painter.text(
                pos2(x + w / 2.0, r.max.y + 3.0),
                Align2::CENTER_TOP,
                label,
                font.clone(),
                label_colour,
            );
        } else if !many {
            let label = week_label(day, back == 0);
            painter.text(
                pos2(x + w / 2.0, r.max.y + 3.0),
                Align2::CENTER_TOP,
                label,
                font.clone(),
                label_colour,
            );
        }
        if let Some(avg) = avg.filter(|_| !many) {
            painter.text(
                pos2(x + w / 2.0, r.max.y - h - 2.0),
                Align2::CENTER_BOTTOM,
                format!("{avg:.0}"),
                font.clone(),
                p.text_secondary,
            );
        }
    }
}

/// The text under the big number: how long is still safe today.
pub fn safe_left(level: Option<f64>, dose: f64) -> Option<String> {
    let level = level.filter(|l| *l >= AUDIBLE_DB)?;
    Some(fmt_duration((1.0 - dose).max(0.0) * safe_seconds(level)))
}
