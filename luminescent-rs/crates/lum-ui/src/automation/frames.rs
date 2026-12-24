//! Frames: titled, coloured areas behind the nodes. Dragging one by its title takes along what stands in it.

use egui::{Color32, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use lum_automation::doc;
use serde_json::{Value, json};

use crate::fonts::Weight;
use crate::theme::Tokens;

pub const HEAD: f32 = 30.0;
/// Around the nodes a new frame is put round.
const ROOM: f32 = 24.0;
const SMALLEST: f32 = 120.0;
/// The corner that changes the size.
const GRIP: f32 = 18.0;

/// What a frame or a node can be coloured in.
pub const COLOURS: [(&str, &str); 7] = [
    ("Red", "#E5605E"),
    ("Orange", "#E8944A"),
    ("Yellow", "#E3C04B"),
    ("Green", "#5DBB74"),
    ("Blue", "#4CA7F5"),
    ("Purple", "#A277E8"),
    ("Grey", "#8A93A3"),
];

pub fn parse_colour(v: &Value) -> Option<Color32> {
    lum_theme::Rgb::parse(v.as_str()?).map(crate::theme::colour)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub id: String,
    pub rect: Rect,
    pub title: String,
    pub colour: Option<Color32>,
}

impl Frame {
    pub fn of(v: &Value) -> Frame {
        let n = |key: &str| v[key].as_f64().unwrap_or(0.0) as f32;
        let size = vec2(n("w").max(SMALLEST), n("h").max(SMALLEST));
        Frame {
            id: doc::str_of(v, "id").to_owned(),
            rect: Rect::from_min_size(pos2(n("x"), n("y")), size),
            title: doc::str_of(v, "title").to_owned(),
            colour: parse_colour(&v["colour"]),
        }
    }

    pub fn head(&self) -> Rect {
        Rect::from_min_size(self.rect.min, vec2(self.rect.width(), HEAD))
    }

    pub fn grip(&self) -> Rect {
        Rect::from_min_max(self.rect.max - vec2(GRIP, GRIP), self.rect.max)
    }
}

pub fn all(ws: &Value) -> Vec<Frame> {
    ws["frames"].as_array().into_iter().flatten().map(Frame::of).collect()
}

/// The area round some nodes, with room for the title.
pub fn round(nodes: Rect) -> Rect {
    Rect::from_min_max(nodes.min - vec2(ROOM, ROOM + HEAD), nodes.max + vec2(ROOM, ROOM))
}

pub fn put(v: &mut Value, rect: Rect) {
    for (key, n) in [("x", rect.min.x), ("y", rect.min.y), ("w", rect.width()), ("h", rect.height())] {
        v[key] = json!(f64::from(n));
    }
}

pub fn new(rect: Rect, title: &str) -> Value {
    let mut v = json!({"id": doc::new_id(), "x": 0, "y": 0, "w": 0, "h": 0, "title": title, "colour": ""});
    put(&mut v, rect);
    v
}

/// The size a frame gets with its corner at `at`.
pub fn sized(rect: Rect, at: Pos2) -> Rect {
    Rect::from_min_max(rect.min, at.max(rect.min + vec2(SMALLEST, SMALLEST)))
}

pub fn paint(painter: &Painter, tokens: &Tokens, frame: &Frame) {
    let p = &tokens.p;
    let colour = frame.colour.unwrap_or(p.text_muted);
    let r = frame.rect;
    painter.rect_filled(r, tokens.p.chip(12.0), colour.gamma_multiply(0.07));
    let head = egui::CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 };
    painter.rect_filled(frame.head(), head, colour.gamma_multiply(0.18));
    painter.rect_stroke(
        r,
        tokens.p.chip(12.0),
        Stroke::new(1.2, colour.gamma_multiply(0.6)),
        StrokeKind::Inside,
    );
    let font = tokens.font(13.0, Weight::SemiBold, false);
    let title = super::node::elide(painter, &frame.title, &font, r.width() - 28.0);
    let galley = painter.layout_no_wrap(title, font, p.text_primary);
    painter.galley(frame.head().left_center() + vec2(14.0, -galley.size().y / 2.0), galley, p.text_primary);
    for d in [5.0, 10.0] {
        let line = [r.max - vec2(d + 3.0, 4.0), r.max - vec2(4.0, d + 3.0)];
        painter.line_segment(line, Stroke::new(1.2, colour.gamma_multiply(0.8)));
    }
}
