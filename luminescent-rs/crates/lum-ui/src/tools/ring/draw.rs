//! How the ring looks.

use egui::epaint::Vertex;
use egui::{Align2, Color32, Mesh, Pos2, Rect, Shape, Stroke, Ui, Vec2, vec2};

use super::{Item, Open, Options, Style, direction};
use crate::dashboard::icons::Icons;
use crate::fonts::Weight;
use crate::theme::{Tokens, alpha};
use crate::widgets::IconShape;

/// The icon of a choice, or the app's own once it was found.
pub fn icon(ui: &Ui, item: &Item, at: Pos2, side: f32, ink: Color32, icons: &mut Icons) {
    let rect = Rect::from_center_size(at, Vec2::splat(side));
    let own = item.id.strip_prefix("app:").and_then(|target| icons.get(ui.ctx(), target));
    if let Some(texture) = own {
        let all = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), rect, all, Color32::WHITE);
        return;
    }
    let shape = match item.kind.as_str() {
        "ring" => IconShape::More,
        "key" => IconShape::Keyboard,
        _ => crate::palette::icon_of(&item.entry()),
    };
    shape.paint_line(ui.painter(), rect, ink);
}

/// A piece of a ring from `inner` to `outer`, between two turns (in parts of a whole one, from the top).
fn piece(centre: Pos2, (inner, outer): (f32, f32), (from, to): (f32, f32), fill: Color32) -> Shape {
    let steps = ((to - from) * 96.0).ceil().max(1.0) as u32;
    let mut mesh = Mesh::default();
    for step in 0..=steps {
        let turn = (from + (to - from) * step as f32 / steps as f32) * std::f32::consts::TAU;
        let way = vec2(turn.sin(), -turn.cos());
        for r in [inner, outer] {
            mesh.vertices.push(Vertex { pos: centre + way * r, uv: egui::epaint::WHITE_UV, color: fill });
        }
        if step > 0 {
            let n = step * 2;
            mesh.add_triangle(n - 2, n - 1, n);
            mesh.add_triangle(n - 1, n, n + 1);
        }
    }
    Shape::mesh(mesh)
}

pub(super) fn ring(ui: &Ui, open: &Open, options: &Options, origin: Vec2, icons: &mut Icons) {
    let items = open.items(&options.items);
    let tokens = Tokens::of(ui.ctx());
    let centre = open.centre + origin;
    circle(ui, items, open.picked, centre, options, &tokens, icons);
    let p = &tokens.p;
    // what it is, in the middle; without a choice nothing is said there
    if let Some(item) = open.picked.and_then(|i| items.get(i)) {
        label(ui, centre, &item.label, options.size * 1.05, options.style, &tokens);
    } else if options.style != Style::Minimal {
        ui.painter().circle_filled(centre, 3.0, p.text_muted);
    }
    if open.mouse.distance(open.from) > 4.0 && options.style != Style::Minimal {
        let way = open.picked.map_or(Vec2::ZERO, |i| direction(i, items.len()));
        let at = centre + way * options.size * 0.42;
        if way != Vec2::ZERO {
            ui.painter().circle_filled(at, 3.0, p.primary);
        }
    }
}

fn label(ui: &Ui, at: Pos2, text: &str, wide: f32, style: Style, tokens: &Tokens) {
    let font = tokens.font(12.5, Weight::Medium, false);
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, tokens.p.text_primary, wide * 0.8);
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 3;
    let galley = ui.painter().layout_job(job);
    let size = galley.size();
    if style != Style::Pie {
        let back = Rect::from_center_size(at, size + vec2(18.0, 10.0));
        ui.painter().rect_filled(back, tokens.rs().min(10.0), alpha(tokens.p.bg_card, 0.94));
    }
    ui.painter().galley(at - vec2(0.0, size.y / 2.0), galley, tokens.p.text_primary);
}

/// The choices round `centre`, also in the editor.
pub(super) fn circle(
    ui: &Ui,
    items: &[Item],
    picked: Option<usize>,
    centre: Pos2,
    options: &Options,
    tokens: &Tokens,
    icons: &mut Icons,
) {
    let (p, size, n) = (&tokens.p, options.size, items.len());
    let painter = ui.painter();
    let (inner, outer) = (size - 38.0, size + 38.0);
    if options.style == Style::Pie {
        // a soft edge under it, so it stands off from what is below on any wallpaper
        painter.circle_filled(centre, outer + 3.0, alpha(Color32::BLACK, 0.22));
        painter.add(piece(centre, (inner, outer), (0.0, 1.0), alpha(p.bg_card, 0.97)));
        painter.circle_filled(centre, inner, alpha(p.bg_base, 0.92));
        if let Some(i) = picked {
            let (part, half) = (1.0 / n as f32, 0.5 / n as f32);
            let turn = i as f32 * part;
            painter.add(piece(centre, (inner, outer), (turn - half, turn + half), p.primary));
        }
        for r in [inner, outer] {
            painter.circle_stroke(centre, r, Stroke::new(1.0, p.border));
        }
        for i in 0..n {
            if n > 1 {
                let turn = std::f32::consts::TAU * (i as f32 + 0.5) / n as f32;
                let way = vec2(turn.sin(), -turn.cos());
                painter
                    .line_segment([centre + way * inner, centre + way * outer], Stroke::new(1.0, p.border));
            }
        }
    }
    for (i, item) in items.iter().enumerate() {
        let on = picked == Some(i);
        let at = centre + direction(i, n) * size;
        let ink = match (options.style, on) {
            (Style::Pie | Style::Bubbles, true) => p.on_primary,
            (Style::Minimal, true) => p.primary,
            _ => p.text_primary,
        };
        match options.style {
            Style::Bubbles => {
                let r = if on { 30.0 } else { 26.0 };
                painter.circle_filled(at, r + 3.0, alpha(Color32::BLACK, 0.18));
                painter.circle(at, r, if on { p.primary } else { p.bg_card }, Stroke::new(1.0, p.border));
            }
            Style::Minimal => {
                painter.circle_filled(at, 19.0, alpha(p.bg_base, 0.72));
                if on {
                    painter.circle_stroke(at, 19.0, Stroke::new(2.0, p.primary));
                }
            }
            Style::Pie => {}
        }
        let words = options.labels && options.style == Style::Pie && n <= 8;
        let up = if words { 7.0 } else { 0.0 };
        icon(ui, item, at - vec2(0.0, up), if on { 24.0 } else { 21.0 }, ink, icons);
        if words {
            let font = tokens.font(10.0, Weight::Regular, false);
            // as wide as its piece is there
            let room = (std::f32::consts::TAU * size / n as f32 - 12.0).min(68.0);
            let mut job = egui::text::LayoutJob::simple_singleline(item.label.clone(), font, ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let galley = painter.layout_job(job);
            let top = at + vec2(-galley.size().x / 2.0, 9.0);
            painter.galley(top, galley, ink);
        }
    }
    if items.is_empty() {
        let font = tokens.font(12.0, Weight::Regular, false);
        painter.text(centre, Align2::CENTER_CENTER, "Empty", font, p.text_muted);
    }
}
