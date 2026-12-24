//! Small icons drawn with the painter, for the glyphs no bundled font has (`⧉ ⌗ ⏲`) and the ones that are
//! better as shapes (the eye of a preview). They take the colour of the text around them.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconShape {
    /// Two sheets, one over the other (copy).
    Copy,
    /// Three by three dots (the keypad).
    Keypad,
    /// A clock face (type a new time).
    Clock,
    /// An eye (preview).
    Eye,
    Dashboard,
    Automation,
    Themes,
    Clipboard,
    /// A cog.
    Settings,
    Notes,
    Timers,
    Calculator,
    /// A calendar page with a tick.
    Today,
    /// Bars of a chart.
    Usage,
    Calendar,
    /// Headphones.
    Hearing,
    /// A pulse line.
    Pulse,
    /// Two music notes.
    Media,
    /// Two sliders.
    Sliders,
    /// A speedometer.
    Gauge,
    Search,
    /// A pencil.
    Edit,
    Close,
    /// Three dots.
    More,
    Battery,
    /// A triangle with an exclamation mark.
    Warning,
    /// A no-entry sign.
    Stop,
    Info,
    /// A tick in a ring.
    Done,
    /// The corners of a QR code.
    Qr,
    /// An arrow that goes round to where it began.
    Undo,
    /// The same the other way.
    Redo,
    /// A waste bin.
    Bin,
    /// A flag (a lap).
    Flag,
    /// A window with a title bar.
    Window,
}

impl IconShape {
    /// The line icons, on a grid of 24 by 24. `M`, `L`, `H`, `V`, `C` and `Z` are SVG's; `O x y r` is a circle, `D`
    /// a filled one, `R x y w h r` a rounded rectangle and `A x y r from to` an arc in degrees.
    fn lines(self) -> &'static str {
        match self {
            IconShape::Copy | IconShape::Keypad | IconShape::Clock | IconShape::Eye => "",
            IconShape::Dashboard => "R 3 3 7.5 9 2 R 13.5 3 7.5 5.5 2 R 13.5 12 7.5 9 2 R 3 15.5 7.5 5.5 2",
            IconShape::Automation => {
                "O 5.5 6 2.5 O 5.5 18 2.5 O 18.5 12 2.5 M 8 6 C 13 6 11 12 16 12 M 8 18 C 13 18 11 12 16 12"
            }
            IconShape::Themes => {
                "M 12 3 C 7 3 3 7 3 12 C 3 17 7 21 12 21 C 13.6 21 14.2 20 14 18.8 C 13.6 17 12.8 16.8 13 15.8 \
                 C 13.2 14.8 14 14.5 15 14.5 L 17 14.5 C 19.6 14.5 21 13 21 11 C 21 6.5 17 3 12 3 Z \
                 D 7.5 12 1.2 D 10 7.6 1.2 D 15 7.6 1.2"
            }
            IconShape::Clipboard => "R 5 4.5 14 16.5 2.5 R 9 2.5 6 4 1.2 M 9 11.5 H 15 M 9 15.5 H 13",
            IconShape::Settings => {
                "O 12 12 3 O 12 12 6.6 M 18.6 12 H 21 M 5.4 12 H 3 M 12 18.6 V 21 M 12 5.4 V 3 \
                 M 16.7 16.7 L 18.4 18.4 M 7.3 7.3 L 5.6 5.6 M 16.7 7.3 L 18.4 5.6 M 7.3 16.7 L 5.6 18.4"
            }
            IconShape::Notes => {
                "M 14 3 H 7 C 5.4 3 4.5 3.9 4.5 5.5 V 18.5 C 4.5 20.1 5.4 21 7 21 H 17 C 18.6 21 19.5 20.1 19.5 18.5 \
                 V 8.5 Z M 8.5 12 H 15.5 M 8.5 16 H 13"
            }
            IconShape::Timers => {
                "O 12 13.5 7.5 M 12 13.5 V 9.3 M 9.5 2.8 H 14.5 M 12 2.8 V 6 M 17.6 7.6 L 19.4 5.8"
            }
            IconShape::Calculator => {
                "R 5 3 14 18 2.5 M 8.5 7.5 H 15.5 D 8.8 12 1 D 12 12 1 D 15.2 12 1 D 8.8 16.5 1 D 12 16.5 1 D 15.2 16.5 1"
            }
            IconShape::Today => {
                "R 3.5 4.5 17 16 2.5 M 8 2.8 V 6.3 M 16 2.8 V 6.3 M 8.2 13.2 L 11 16 L 16 10.6"
            }
            IconShape::Usage => "M 4 20 H 20 M 7 20 V 13 M 12 20 V 5 M 17 20 V 9.5",
            IconShape::Calendar => {
                "R 3.5 4.5 17 16 2.5 M 3.5 9.5 H 20.5 M 8 2.8 V 6.3 M 16 2.8 V 6.3 D 8 14.5 1 D 12 14.5 1 D 16 14.5 1"
            }
            IconShape::Hearing => {
                "M 4 15 V 12 C 4 7.5 7.5 4 12 4 C 16.5 4 20 7.5 20 12 V 15 R 3 14 4.5 6.5 1.8 R 16.5 14 4.5 6.5 1.8"
            }
            IconShape::Pulse => "M 3 12 H 7 L 10 5 L 14 19 L 17 12 H 21",
            IconShape::Media => "O 7 17.5 2.8 O 17 15.5 2.8 M 9.8 17.5 V 6 L 19.8 4 V 15.5",
            IconShape::Sliders => {
                "M 4 7.5 H 13 O 15.2 7.5 2.2 M 17.4 7.5 H 20 M 4 16.5 H 6.6 O 8.8 16.5 2.2 M 11 16.5 H 20"
            }
            IconShape::Gauge => "A 12 14 8.5 170 370 M 12 14 L 16 9.2 D 12 14 1.4",
            IconShape::Search => "O 10.5 10.5 6.5 M 15.3 15.3 L 20.5 20.5",
            IconShape::Edit => {
                "M 4 20 L 5 15.5 L 16 4.5 C 17 3.5 18.5 3.5 19.5 4.5 C 20.5 5.5 20.5 7 19.5 8 L 8.5 19 Z \
                 M 14 6.5 L 17.5 10"
            }
            IconShape::Close => "M 6 6 L 18 18 M 18 6 L 6 18",
            IconShape::More => "D 5.5 12 1.5 D 12 12 1.5 D 18.5 12 1.5",
            IconShape::Battery => "R 2.5 7.5 16 9 2.2 M 21.5 10.5 V 13.5",
            IconShape::Warning => {
                "M 10.6 4.6 L 2.9 17.8 C 2.3 18.9 3 20.2 4.3 20.2 H 19.7 C 21 20.2 21.7 18.9 21.1 17.8 L 13.4 4.6 \
                 C 12.8 3.5 11.2 3.5 10.6 4.6 Z M 12 9.5 V 13.8 D 12 16.8 1.1"
            }
            IconShape::Stop => "O 12 12 9 M 7.5 12 H 16.5",
            IconShape::Info => "O 12 12 9 M 12 11.2 V 16.4 D 12 7.9 1.1",
            IconShape::Qr => {
                "R 3.5 3.5 7 7 1.2 R 13.5 3.5 7 7 1.2 R 3.5 13.5 7 7 1.2 M 14 14 H 17 V 17.2 M 20.5 14 V 17.2 \
                 M 14 20.5 H 17.2 M 20.5 20.5 H 20.4"
            }
            IconShape::Undo => "A 12.5 12.5 7 -150 140 M 5.6 4.4 V 9.2 H 10.4",
            IconShape::Redo => "A 11.5 12.5 7 -320 -30 M 18.4 4.4 V 9.2 H 13.6",
            IconShape::Bin => {
                "M 4 6.5 H 20 M 9 6.5 V 4 H 15 V 6.5 M 6 6.5 L 7 20 H 17 L 18 6.5 M 10 10.5 V 16 M 14 10.5 V 16"
            }
            IconShape::Flag => "M 6 21 V 4 H 18.5 L 15.5 8.5 L 18.5 13 H 6",
            IconShape::Window => "R 3 4.5 18 15 2.5 M 3 9.2 H 21",
            IconShape::Done => "O 12 12 9 M 8 12.3 L 11 15.2 L 16.2 9.4",
        }
    }

    /// The icon of one of the overlay's pages.
    pub fn of_page(key: &str) -> IconShape {
        match key {
            "dashboard" => IconShape::Dashboard,
            "automation" => IconShape::Automation,
            "themes" => IconShape::Themes,
            "clipboard" => IconShape::Clipboard,
            "notes" => IconShape::Notes,
            "timers" => IconShape::Timers,
            "calculator" => IconShape::Calculator,
            "today" => IconShape::Today,
            "stats" => IconShape::Usage,
            "calendar" => IconShape::Calendar,
            "hearing" => IconShape::Hearing,
            "sysmon" => IconShape::Pulse,
            "media" => IconShape::Media,
            "syscontrol" => IconShape::Sliders,
            "performance" => IconShape::Gauge,
            _ => IconShape::Settings,
        }
    }

    /// Draws a line icon so that its whole grid fills `rect`.
    pub fn paint_line(self, painter: &Painter, rect: Rect, colour: Color32) {
        let unit = rect.width().min(rect.height()) / 24.0;
        let from = rect.center() - vec2(12.0, 12.0) * unit;
        let stroke = Stroke::new((unit * 1.7).max(1.1), colour);
        draw_lines(self.lines(), painter, from, unit, stroke);
    }

    /// Draws the icon inside `rect`, about 60 % of its size.
    pub fn paint(self, painter: &Painter, rect: Rect, colour: Color32) {
        let unit = rect.width().min(rect.height()) * 0.6;
        let c = rect.center();
        let stroke = Stroke::new((unit / 11.0).max(1.2), colour);
        let at = |x: f32, y: f32| pos2(c.x + x * unit, c.y + y * unit);
        match self {
            IconShape::Copy => {
                let side = unit * 0.62;
                let back = Rect::from_min_size(at(-0.5, -0.5), vec2(side, side));
                let front = Rect::from_min_size(at(-0.12, -0.12), vec2(side, side));
                // only the part of the back sheet that shows: its top and left edges
                let corner = [back.left_bottom() - vec2(0.0, side * 0.45), back.left_top(), back.right_top()];
                painter.add(Shape::line(
                    vec![corner[0], corner[1], corner[2] + vec2(-side * 0.45, 0.0)],
                    stroke,
                ));
                painter.rect_stroke(front, 2.0, stroke, StrokeKind::Inside);
            }
            IconShape::Keypad => {
                for row in [-0.32, 0.0, 0.32] {
                    for col in [-0.32, 0.0, 0.32] {
                        painter.circle_filled(at(col, row), unit * 0.07, colour);
                    }
                }
            }
            IconShape::Clock => {
                painter.circle_stroke(c, unit * 0.46, stroke);
                painter.line_segment([c, at(0.0, -0.3)], stroke);
                painter.line_segment([c, at(0.2, 0.08)], stroke);
            }
            IconShape::Eye => {
                let outline: Vec<Pos2> = (0..=16)
                    .map(|i| {
                        let t = i as f32 / 16.0;
                        let x = -0.5 + t;
                        at(x, -(0.32 * (1.0 - (2.0 * x).powi(2))))
                    })
                    .chain((0..=16).rev().map(|i| {
                        let t = i as f32 / 16.0;
                        let x = -0.5 + t;
                        at(x, 0.32 * (1.0 - (2.0 * x).powi(2)))
                    }))
                    .collect();
                painter.add(Shape::closed_line(outline, stroke));
                painter.circle_filled(c, unit * 0.13, colour);
            }
            _ => self.paint_line(painter, Rect::from_center_size(c, vec2(unit, unit) * 1.15), colour),
        }
    }
}

fn draw_lines(data: &str, painter: &Painter, from: Pos2, unit: f32, stroke: Stroke) {
    let mut words = data.split_ascii_whitespace().peekable();
    let mut path: Vec<Pos2> = Vec::new();
    let finish = |path: &mut Vec<Pos2>, closed: bool| {
        let points = std::mem::take(path);
        if points.len() > 1 {
            // round ends, as a pen would leave them
            if !closed {
                for end in [points[0], points[points.len() - 1]] {
                    painter.circle_filled(end, stroke.width / 2.0, stroke.color);
                }
            }
            painter.add(if closed {
                Shape::closed_line(points, stroke)
            } else {
                Shape::line(points, stroke)
            });
        }
    };
    let mut at = [0.0_f32; 2];
    let place = |x: f32, y: f32| from + vec2(x, y) * unit;
    while let Some(command) = words.next() {
        let mut n = || words.next().and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0);
        match command {
            "M" => {
                finish(&mut path, false);
                at = [n(), n()];
                path.push(place(at[0], at[1]));
            }
            "L" | "H" | "V" => {
                at = match command {
                    "H" => [n(), at[1]],
                    "V" => [at[0], n()],
                    _ => [n(), n()],
                };
                path.push(place(at[0], at[1]));
            }
            "C" => {
                let p = [at, [n(), n()], [n(), n()], [n(), n()]];
                for i in 1..=8 {
                    let t = i as f32 / 8.0;
                    let u = 1.0 - t;
                    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
                    let on = |k: usize| a * p[0][k] + b * p[1][k] + c * p[2][k] + d * p[3][k];
                    path.push(place(on(0), on(1)));
                }
                at = p[3];
            }
            "Z" => finish(&mut path, true),
            "O" | "D" => {
                finish(&mut path, false);
                let (centre, r) = (place(n(), n()), n() * unit);
                if command == "O" {
                    painter.circle_stroke(centre, r, stroke);
                } else {
                    painter.circle_filled(centre, r, stroke.color);
                }
            }
            "R" => {
                finish(&mut path, false);
                let (corner, size, r) = (place(n(), n()), vec2(n(), n()) * unit, n() * unit);
                let outline = crate::paint::rounded_outline(Rect::from_min_size(corner, size), r);
                painter.add(Shape::closed_line(outline, stroke));
            }
            "A" => {
                finish(&mut path, false);
                let (x, y, r, a, b) = (n(), n(), n(), n(), n());
                path = (0..=20)
                    .map(|i| {
                        let t = (a + (b - a) * i as f32 / 20.0).to_radians();
                        place(x + r * t.cos(), y + r * t.sin())
                    })
                    .collect();
            }
            _ => {}
        }
    }
    finish(&mut path, false);
}
