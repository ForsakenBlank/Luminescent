//! One screen's doodle overlay: its canvas, the stroke under way, the text box, and how it is drawn and
//! answers the mouse while drawing is on.

use egui::{
    Color32, ColorImage, CursorIcon, FontId, Id, Pos2, Rect, Shape, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, pos2, vec2,
};
use lum_screen::doodle::mark::{self, P};
use lum_screen::doodle::strip::{self, Part};
use lum_screen::doodle::{Canvas, Mark, Settings, ShapeKind, Tool};
use lum_screen::{IRect, Point};

use crate::fonts::Weight;
use crate::theme::{Tokens, alpha, colour};
use crate::tools::hint_bar;
use crate::widgets::{IconShape, key_cap};
use crate::window::{Edge, Screen};

/// What a stroke under way is.
#[derive(Debug, Clone, PartialEq)]
enum Live {
    /// Painted on the canvas as the mouse moves.
    Pen,
    Highlight(Vec<P>),
    Shape(ShapeKind),
}

#[derive(Debug, Clone)]
struct Underway {
    live: Live,
    start: P,
    last: P,
    erase: bool,
    /// The stabilised pen position (stroke smoothing), which trails the mouse a little.
    steady: P,
    /// How much of the way to the mouse the stabilised position goes per sample (1: no stabiliser).
    follow: f32,
    /// The stroke is drawn as a curve through its points.
    curve: bool,
    /// Shift makes it square, or a line in steps of 45 degrees.
    constrains: bool,
}

/// A row of choices open beside the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pop {
    Colours,
    Sizes,
}

/// A text on the drawing that is being dragged: which, from where it was held, and where it is now.
#[derive(Debug, Clone)]
struct Moving {
    mark: Mark,
    held: P,
    by: P,
}

impl Underway {
    /// The mark a shape or highlight makes when it ends at `end`. The pen is on the canvas already.
    fn finished(self, end: P, s: &Settings, fill: bool) -> Option<Mark> {
        match self.live {
            Live::Pen => None,
            Live::Highlight(points) => Some(Mark::Highlight {
                points,
                width: mark::highlight_width(s.effective_size()),
                colour: s.colour,
                opacity: s.highlighter_opacity,
                smooth: !s.pixel_brush,
                curve: self.curve,
            }),
            Live::Shape(kind) => Some(Mark::Shape {
                kind: if kind == ShapeKind::Arrow && s.filled_arrows { ShapeKind::ArrowFilled } else { kind },
                a: self.start,
                b: end,
                width: s.effective_size() as f32 * if self.erase { 3.0 } else { 1.0 },
                colour: s.colour,
                erase: self.erase,
                fill: fill && matches!(kind, ShapeKind::Rect | ShapeKind::Ellipse),
                smooth: !s.pixel_brush,
            }),
        }
    }
}

/// How far behind the mouse the stabiliser lets the pen trail at full smoothing, as the share of the way it
/// does not go per sample. More would feel like drawing through syrup.
const MOST_STABILISING: f32 = 0.8;

/// Samples closer than this to the last point add nothing a curve needs.
const MIN_STEP: f32 = 0.75;

/// The text tool's box: typed into straight on the drawing.
#[derive(Debug, Clone)]
pub struct TextBox {
    at: Pos2,
    pub text: String,
    focused: bool,
    /// The box as it was drawn last, on the canvas.
    rect: Rect,
}

/// What an overlay asks the module to do after a frame.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// A stroke began here: one step in the shared undo history.
    Record,
    /// A finished mark to record and add (a shape, the highlighter, text).
    Add(Mark),
    Tool(Tool),
    ToggleFill,
    Colour(lum_theme::colour::Rgb),
    SizeTo(u32),
    Undo,
    Redo,
    Clear,
    Close,
    Size(i32),
    TextOpened,
    /// The text box closed; the mark when there was text to keep.
    TextClosed(Option<Mark>),
    MaskMenuKey,
    /// The mouse is on this screen, so the tools come here.
    StripHere,
}

/// How the module is set while this frame is drawn.
#[derive(Debug)]
pub struct Look<'a> {
    pub active: bool,
    /// Drawing goes on after this click: the draw key is held, or it is not a hold key.
    pub goes_on: bool,
    /// A picture is being taken: nothing but the drawing (and the blackboard).
    pub clean: bool,
    pub show_bg: bool,
    pub settings: &'a Settings,
    pub tool: Tool,
    pub fill: bool,
    pub spotlight: bool,
    /// Seconds on the app's clock (the size label goes after a second).
    pub now: f64,
    /// The keys to explain at the top of the screen with the tools, and what they do.
    pub hints: Vec<(String, String)>,
    /// Stroke smoothing in use, 0 to 1 (its own setting while Performance mode is on).
    pub smoothing: f32,
    /// What the dot on the strip offers: your swatches, the accent and the colours picked last.
    pub colours: Vec<lum_theme::colour::Rgb>,
    /// The number the Steps tool puts down next.
    pub next_step: u32,
}

pub struct Overlay {
    pub screen: Screen,
    /// The tools show here.
    pub strip: bool,
    /// The screen without its bars (all of it while they are covered), on itself; the strip goes in there.
    pub free: Rect,
    pub canvas: Canvas,
    texture: Option<TextureHandle>,
    stroke: Option<Underway>,
    pub text: Option<TextBox>,
    /// "8 px" next to the mouse after a wheel turn, until this time.
    label: Option<(Pos2, f64)>,
    hover: Option<Part>,
    pop: Option<Pop>,
    moving: Option<Moving>,
    /// Counts the times its surface was made anew to be above the overlay.
    pub raised: u32,
}

impl std::fmt::Debug for Overlay {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Overlay").field("screen", &self.screen.name).field("canvas", &self.canvas).finish()
    }
}

impl Overlay {
    pub fn new(screen: Screen) -> Overlay {
        let size = screen.rect.size();
        // Windows lists screens in real pixels already; elsewhere the canvas is the layout size times the scale
        let (w, h, scale) = if cfg!(windows) {
            ((size.x / screen.scale).round() as u32, (size.y / screen.scale).round() as u32, screen.scale)
        } else {
            (size.x.round() as u32, size.y.round() as u32, screen.scale)
        };
        let canvas = Canvas::new(w, h, scale);
        Overlay {
            screen,
            strip: false,
            free: Rect::from_min_size(Pos2::ZERO, size),
            canvas,
            texture: None,
            stroke: None,
            text: None,
            label: None,
            hover: None,
            pop: None,
            moving: None,
            raised: 0,
        }
    }

    /// Shows the size in the middle of the screen for a second: a key changed it, wherever the mouse is.
    pub fn show_size(&mut self, now: f64) {
        self.label = Some((self.free.center(), now + 1.0));
    }

    pub fn is_drawing(&self) -> bool {
        self.stroke.is_some()
    }

    /// Drawing stopped. A shape or highlight that was being drawn comes back as it is, to be added.
    pub fn stop(&mut self, settings: &Settings, fill: bool) -> Option<Mark> {
        self.hover = None;
        self.pop = None;
        self.moving = None;
        self.label = None;
        let stroke = self.stroke.take()?;
        if matches!(stroke.live, Live::Pen) {
            self.canvas.end();
        }
        let end = stroke.last;
        stroke.finished(end, settings, fill)
    }

    /// Drops the shape or highlight being drawn; `false` when there is none.
    pub fn give_up_shape(&mut self) -> bool {
        let shape = self.stroke.as_ref().is_some_and(|s| !matches!(s.live, Live::Pen));
        if shape {
            self.stroke = None;
        }
        shape
    }

    /// Uploads what changed on the canvas since the last frame.
    fn sync_texture(&mut self, ctx: &egui::Context) -> egui::TextureId {
        let dirty = self.canvas.take_dirty();
        let size = [self.canvas.width() as usize, self.canvas.height() as usize];
        match (&mut self.texture, dirty) {
            (None, _) => {
                let image = ColorImage::from_rgba_premultiplied(size, self.canvas.pixmap().data());
                let name = format!("doodle {}", self.screen.name);
                self.texture.insert(ctx.load_texture(name, image, TextureOptions::LINEAR)).id()
            }
            (Some(texture), Some(area)) => {
                let image = ColorImage::from_rgba_premultiplied(
                    [area.w as usize, area.h as usize],
                    &self.canvas.region(area),
                );
                texture.set_partial([area.x as usize, area.y as usize], image, TextureOptions::LINEAR);
                texture.id()
            }
            (Some(texture), None) => texture.id(),
        }
    }

    fn strip_parts(&self, ui: &Ui, look: &Look<'_>) -> Vec<(Part, IRect)> {
        let tokens = Tokens::of(ui.ctx());
        let galley = ui.painter().layout_no_wrap(
            format!("{} PX", look.settings.effective_size()),
            tokens.font(11.0, Weight::Regular, true),
            Color32::WHITE,
        );
        let f = self.free;
        let free = IRect::new(f.min.x as i32, f.min.y as i32, f.width() as i32, f.height() as i32);
        strip::parts(free, look.settings.strip_edge, galley.size().x.ceil() as i32 + 16)
    }

    fn strip_visible(&self, look: &Look<'_>) -> bool {
        self.strip && look.active && look.settings.show_tools && !look.clean
    }

    /// Draws the overlay into `area` and handles the mouse; what the module must do is added to `acts`.
    /// `edge`: where the bars begin, for what fills the screen.
    pub fn frame(&mut self, ui: &mut Ui, area: Rect, edge: &Edge, look: &Look<'_>, acts: &mut Vec<Act>) {
        let parts = if self.strip_visible(look) { self.strip_parts(ui, look) } else { Vec::new() };
        if look.active {
            self.input(ui, area, look, &parts, acts);
        }
        let texture = self.sync_texture(ui.ctx());
        let painter = ui.painter().clone();
        if look.show_bg {
            edge.fill(
                &painter,
                Color32::from_black_alpha((look.settings.bg_opacity.clamp(0.0, 1.0) * 255.0) as u8),
            );
        } else if look.active && !look.clean {
            // a faint tint so you can see that the screen is taking the mouse
            let a = ((look.settings.passive_opacity * 255.0) as u8).max(1);
            edge.fill(&painter, Color32::from_black_alpha(a));
        }
        if look.active && look.spotlight && !look.clean {
            paint_spotlight(ui, area, look.settings.spotlight_size as f32);
        }
        painter.image(texture, area, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        self.paint_preview(&painter, area, look);
        if self.text.is_some() && !look.clean {
            self.text_box(ui, area, look, acts);
        }
        self.paint_moving(&painter, area, look);
        if !parts.is_empty() {
            self.paint_strip(ui, area, look, &parts);
            self.paint_pop(ui, area, look, &parts);
        } else {
            self.pop = None;
        }
        let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p));
        if pointer.is_some() && look.active && !self.strip {
            acts.push(Act::StripHere);
        }
        if look.clean {
            return;
        }
        // a button's name goes where the keys are
        if self.strip && self.stroke.is_none() && self.hover.is_none() && self.pop.is_none() {
            let keys: Vec<(&str, &str)> = look.hints.iter().map(|(k, d)| (k.as_str(), d.as_str())).collect();
            // under the tools when they are at the top as well
            let under = parts.iter().map(|(_, r)| r.bottom()).max().unwrap_or(0) as f32 + 16.0;
            let at_top = look.settings.strip_edge == strip::Edge::Top && !parts.is_empty();
            let top = if at_top { under } else { self.free.min.y + hint_bar::TOP };
            let mut beside = area;
            if !parts.is_empty() {
                let tools = strip::frame(&parts);
                match look.settings.strip_edge {
                    strip::Edge::Left => beside.min.x += tools.right() as f32,
                    strip::Edge::Right => beside.max.x = area.min.x + tools.x as f32,
                    _ => {}
                }
            }
            hint_bar::show(ui, beside, area.min.y + top, &keys);
        }
        self.paint_label(&painter, area, look);
        if look.active
            && self.hover.is_none()
            && self.text.is_none()
            && let Some(p) = pointer
        {
            let ink = colour(look.settings.colour);
            paint_cursor(&painter, p, look.settings.effective_size() as f32, ink);
            ui.ctx().set_cursor_icon(CursorIcon::None);
        }
        let info = format!("Doodle on {}", self.screen.name);
        ui.interact(area, Id::unique(("lum-doodle", &self.screen.name)), egui::Sense::hover())
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, info.clone()));
    }

    fn input(&mut self, ui: &Ui, area: Rect, look: &Look<'_>, parts: &[(Part, IRect)], acts: &mut Vec<Act>) {
        let every_sample = look.settings.every_sample;
        let drawing = self.stroke.is_some();
        // a stroke that is flung over the edge goes along it
        let within = |p: Pos2| p.clamp(area.min, area.max - vec2(1.0, 1.0));
        let (hover, left, right, released, shift, wheel, moves) = ui.input(|i| {
            // every movement egui heard this pass, in order: one sample a frame turned a quick circle into a
            // polygon of a dozen corners
            let moves: Vec<Pos2> = if every_sample {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::PointerMoved(p) if drawing => Some(within(*p)),
                        egui::Event::PointerMoved(p) if area.contains(*p) => Some(*p),
                        _ => None,
                    })
                    .collect()
            } else {
                Vec::new()
            };
            (
                if drawing {
                    i.pointer.latest_pos().map(within)
                } else {
                    i.pointer.hover_pos().filter(|p| area.contains(*p))
                },
                i.pointer.button_pressed(egui::PointerButton::Primary),
                i.pointer.button_pressed(egui::PointerButton::Secondary),
                i.pointer.any_released(),
                i.modifiers.shift,
                wheel_notches(&i.events),
                moves,
            )
        });
        let local = |p: Pos2| -> P { (p.x - area.min.x, p.y - area.min.y) };
        let point = |p: Pos2| Point::new((p.x - area.min.x) as i32, (p.y - area.min.y) as i32);
        let on_strip = hover.and_then(|p| strip::hit(parts, point(p)));
        if let Some(moving) = &mut self.moving {
            if let Some(p) = hover.map(local) {
                moving.by = (p.0 - moving.held.0, p.1 - moving.held.1);
            }
            if released && let Some(m) = self.moving.take() {
                acts.extend(m.done().map(Act::Add));
            }
            return;
        }
        if let (Some(p), true) = (hover, (left || right) && self.pop.is_some()) {
            let chosen = self.pop_cells(look, parts).iter().position(|r| r.contains(point(p)));
            if let Some(i) = chosen {
                acts.extend(match self.pop.take() {
                    Some(Pop::Colours) => look.colours.get(i).map(|c| Act::Colour(*c)),
                    _ => strip::SIZES.get(i).map(|s| Act::SizeTo(*s)),
                });
                return;
            }
            if on_strip.is_none() {
                // a click beside it only closes it
                self.pop = None;
                return;
            }
        }
        if self.stroke.is_none() {
            self.hover = on_strip.flatten();
            if self.hover.is_some() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
        }
        // the other button while one is down would begin a second stroke in the middle of this one
        if let (Some(p), true) = (hover, (left || right) && self.stroke.is_none()) {
            match on_strip {
                Some(Some(Part::Close)) => acts.push(Act::Close),
                Some(Some(Part::Fill)) => acts.push(Act::ToggleFill),
                Some(Some(Part::Tool(t))) => acts.push(Act::Tool(t)),
                Some(Some(Part::Colour)) => self.toggle_pop(Pop::Colours),
                Some(Some(Part::Size)) => self.toggle_pop(Pop::Sizes),
                Some(Some(Part::Undo)) => acts.push(Act::Undo),
                Some(Some(Part::Redo)) => acts.push(Act::Redo),
                Some(Some(Part::Clear)) => acts.push(Act::Clear),
                Some(_) => {}
                None => self.press(local(p), left, shift, look, acts),
            }
        } else if let (Some(p), Some(stroke)) = (hover, self.stroke.as_mut()) {
            let samples: Vec<P> =
                if moves.is_empty() { vec![local(p)] } else { moves.into_iter().map(local).collect() };
            for raw in samples {
                let cur = if matches!(stroke.live, Live::Shape(_)) {
                    stroke.end_at(raw, shift)
                } else {
                    stroke.steady(raw)
                };
                let far = (cur.0 - stroke.last.0).hypot(cur.1 - stroke.last.1);
                if cur == stroke.last || (stroke.curve && far < MIN_STEP) {
                    continue;
                }
                match &mut stroke.live {
                    Live::Pen => self.canvas.extend(cur),
                    Live::Highlight(points) => points.push(cur),
                    Live::Shape(_) => {}
                }
                stroke.last = cur;
            }
        }
        if released && let Some(mut stroke) = self.stroke.take() {
            let end = hover.map_or(stroke.last, |p| stroke.end_at(local(p), shift));
            // the stabiliser trails the mouse: the stroke still ends where the button came up
            if stroke.follow < 1.0 && end != stroke.last {
                match &mut stroke.live {
                    Live::Pen => self.canvas.extend(end),
                    Live::Highlight(points) => points.push(end),
                    Live::Shape(_) => {}
                }
            }
            if matches!(stroke.live, Live::Pen) {
                self.canvas.end();
            }
            acts.extend(stroke.finished(end, look.settings, look.fill).map(Act::Add));
        }
        if wheel != 0
            && look.settings.wheel_size
            && let Some(p) = hover
        {
            acts.push(Act::Size(wheel));
            let size = look.settings.effective_size() as f32;
            self.label = Some((p - area.min.to_vec2() + vec2(size / 2.0 + 14.0, 10.0), look.now + 1.0));
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(1000));
        }
    }

    fn press(&mut self, at: P, left: bool, shift: bool, look: &Look<'_>, acts: &mut Vec<Act>) {
        if self.text.as_ref().is_some_and(|t| t.rect.contains(pos2(at.0, at.1))) {
            // to put the cursor somewhere else in it
            return;
        }
        if let Some(text) = self.text.take() {
            // a click somewhere else keeps the text being typed
            acts.push(Act::TextClosed(self.text_mark(&text, look)));
            if !look.goes_on {
                // the draw key was let go to type, so that is all this click is for
                return;
            }
        }
        if left && look.tool == Tool::Step {
            let s = look.settings;
            let (number, px) = (look.next_step, s.text_size as f32);
            acts.push(Act::Add(Mark::Step { at, number, px, colour: s.colour }));
            return;
        }
        if left
            && look.tool == Tool::Text
            && let Some(mark) = self.canvas.text_at(at)
        {
            self.moving = Some(Moving { mark, held: at, by: (0.0, 0.0) });
            return;
        }
        if left && look.tool == Tool::Text {
            let at = pos2(at.0, at.1);
            self.text = Some(TextBox { at, text: String::new(), focused: false, rect: Rect::NOTHING });
            acts.push(Act::TextOpened);
            return;
        }
        acts.push(Act::MaskMenuKey);
        let erase = !left;
        let mut tool = look.tool;
        if erase && matches!(tool, Tool::Highlighter | Tool::Text | Tool::Step) {
            // the right button always rubs out
            tool = Tool::Pen;
        }
        let live = match tool {
            Tool::Pen if shift => Live::Shape(ShapeKind::Line),
            Tool::Pen | Tool::Text | Tool::Step => Live::Pen,
            Tool::Highlighter => Live::Highlight(vec![at]),
            Tool::Line => Live::Shape(ShapeKind::Line),
            Tool::Rect => Live::Shape(ShapeKind::Rect),
            Tool::Ellipse => Live::Shape(ShapeKind::Ellipse),
            Tool::Arrow => Live::Shape(ShapeKind::Arrow),
        };
        // smoothing is for the pen, the highlighter and the rubber; the pixel brush and shapes stay exact
        let s = look.settings;
        let smoothing = if s.pixel_brush || matches!(live, Live::Shape(_)) { 0.0 } else { look.smoothing };
        let curve = smoothing > 0.0;
        if live == Live::Pen {
            // the pen paints as it goes; anything else is a step once it is finished
            acts.push(Act::Record);
            let size = s.effective_size() as f32;
            let width = if erase { size * 3.0 } else { size };
            let cell = s.pixel_brush.then_some(s.pixel_size.max(1));
            self.canvas.set_curves(curve);
            self.canvas.begin_pen(at, width, s.colour, erase, !s.pixel_brush, cell);
        }
        let follow = 1.0 - MOST_STABILISING * smoothing;
        // Shift with the pen is a line already, at any angle
        let constrains = tool != Tool::Pen;
        self.stroke =
            Some(Underway { live, start: at, last: at, erase, steady: at, follow, curve, constrains });
    }

    fn text_mark(&self, text: &TextBox, look: &Look<'_>) -> Option<Mark> {
        let typed = text.text.trim();
        (!typed.is_empty()).then(|| Mark::Text {
            id: next_text_id(),
            x: text.at.x + 5.0,
            centre_y: text.at.y,
            text: text.text.trim_end().to_owned(),
            px: look.settings.text_size as f32,
            colour: look.settings.colour,
        })
    }

    /// Closes the text box, keeping the text or not; gives the mark to add when there is one.
    pub fn close_text(&mut self, keep: bool, look: &Look<'_>) -> Option<Option<Mark>> {
        let text = self.text.take()?;
        Some(if keep { self.text_mark(&text, look) } else { None })
    }

    fn text_box(&mut self, ui: &mut Ui, area: Rect, look: &Look<'_>, acts: &mut Vec<Act>) {
        let Some(text) = self.text.as_mut() else { return };
        let s = look.settings;
        let px = s.text_size as f32;
        let font = FontId::new(px, Tokens::of(ui.ctx()).font(px, Weight::SemiBold, false).family);
        let ink = colour(s.colour);
        let shown = if text.text.is_empty() { "Type…" } else { text.text.as_str() };
        let width = ui.painter().layout_no_wrap(shown.to_owned(), font.clone(), ink).size().x + 24.0;
        let line = lum_screen::font::line_height(px);
        let more = text.text.matches('\n').count() as f32 * line;
        let top = text.at.y - (line + 8.0) / 2.0;
        let size = vec2(width.max(80.0), line + 8.0 + more);
        let rect = Rect::from_min_size(area.min + vec2(text.at.x, top), size);
        text.rect = rect.translate(-area.min.to_vec2());
        let painter = ui.painter();
        painter.rect_filled(rect, 4.0, Color32::from_black_alpha(70));
        let outline = crate::paint::rounded_outline(rect, 4.0);
        let mut closed = outline.clone();
        closed.extend(outline.first().copied());
        painter.extend(Shape::dashed_line(&closed, Stroke::new(1.0, ink), 3.0, 3.0));
        // Enter puts it on the drawing, Shift+Enter starts a new line
        let plain_enter = |e: &egui::Event| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift);
        let done = text.focused
            && ui.input_mut(|i| {
                let had = i.events.len();
                i.events.retain(|e| !plain_enter(e));
                i.events.len() < had
            });
        let edit = egui::TextEdit::multiline(&mut text.text)
            .desired_rows(1)
            .return_key(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, egui::Key::Enter))
            .font(font)
            .text_color(ink)
            .hint_text("Type…")
            .frame(egui::Frame::NONE)
            .margin(vec2(4.0, 4.0))
            .desired_width(rect.width());
        let response = ui.put(rect, edit);
        if !text.focused {
            response.request_focus();
            text.focused = true;
        }
        if done || response.lost_focus() {
            let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if let Some(mark) = self.close_text(!escape, look) {
                acts.push(Act::TextClosed(mark));
            }
        }
    }

    fn paint_preview(&self, painter: &egui::Painter, area: Rect, look: &Look<'_>) {
        let Some(stroke) = &self.stroke else { return };
        let s = look.settings;
        let at = |p: P| area.min + vec2(p.0, p.1);
        match &stroke.live {
            Live::Pen => {}
            Live::Highlight(points) => {
                let ink = alpha(colour(s.colour), s.highlighter_opacity.clamp(0.05, 1.0));
                let line: Vec<Pos2> =
                    mark::curve_points(points, stroke.curve).iter().map(|p| at(*p)).collect();
                painter.add(Shape::line(line, Stroke::new(mark::highlight_width(s.effective_size()), ink)));
            }
            Live::Shape(kind) => {
                let width = s.effective_size() as f32 * if stroke.erase { 3.0 } else { 1.0 };
                let ink = if stroke.erase { Color32::from_white_alpha(120) } else { colour(s.colour) };
                let pen = Stroke::new(width, ink);
                let (a, b) = (at(stroke.start), at(stroke.last));
                let fill = if look.fill && matches!(kind, ShapeKind::Rect | ShapeKind::Ellipse) {
                    if stroke.erase { Color32::from_white_alpha(60) } else { colour(s.colour) }
                } else {
                    Color32::TRANSPARENT
                };
                match kind {
                    ShapeKind::Line => {
                        painter.line_segment([a, b], pen);
                    }
                    ShapeKind::Arrow | ShapeKind::ArrowFilled => {
                        painter.line_segment([a, b], pen);
                        for (from, tip) in
                            mark::arrow_head(stroke.start, stroke.last, mark::head_length(width))
                        {
                            painter.line_segment([at(from), at(tip)], pen);
                        }
                    }
                    ShapeKind::Rect => {
                        painter.rect(Rect::from_two_pos(a, b), 0.0, fill, pen, StrokeKind::Middle);
                    }
                    ShapeKind::Ellipse => {
                        let r = Rect::from_two_pos(a, b);
                        painter.add(Shape::ellipse_filled(r.center(), r.size() / 2.0, fill));
                        painter.add(Shape::ellipse_stroke(r.center(), r.size() / 2.0, pen));
                    }
                }
            }
        }
    }

    fn paint_strip(&self, ui: &Ui, area: Rect, look: &Look<'_>, parts: &[(Part, IRect)]) {
        let tokens = Tokens::of(ui.ctx());
        let pal = &tokens.p;
        let painter = ui.painter();
        let to_ui = |r: IRect| {
            Rect::from_min_size(area.min + vec2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
        };
        let frame = to_ui(strip::frame(parts));
        let rad = tokens.r() + 2.0;
        painter.rect(frame, rad, pal.bg_base, Stroke::new(1.0, pal.border), StrokeKind::Inside);
        let small = (tokens.r() - 3.0).max(0.0);
        let mut pointed = None;
        for (part, r) in parts {
            let b = to_ui(*r);
            let hovered = self.hover == Some(*part);
            let chosen = *part == Part::Tool(look.tool);
            if hovered && !chosen {
                painter.rect_filled(b, small, alpha(pal.text_primary, 28.0 / 255.0));
            }
            let label = match part {
                Part::Tool(t) => {
                    if chosen {
                        painter.rect_filled(b, small, pal.primary_muted);
                    }
                    let ink = if chosen { pal.primary_text } else { pal.text_secondary };
                    painter.text(
                        b.center(),
                        egui::Align2::CENTER_CENTER,
                        t.glyph(),
                        FontId::proportional(14.0),
                        ink,
                    );
                    t.tooltip().to_owned()
                }
                Part::Fill => {
                    // a square that is filled while shapes get filled
                    let ink = if look.fill { pal.primary_text } else { pal.text_secondary };
                    let sq = Rect::from_center_size(b.center(), vec2(14.0, 14.0));
                    let fill = if look.fill { ink } else { Color32::TRANSPARENT };
                    painter.rect(sq, 3.0, fill, Stroke::new(1.6, ink), StrokeKind::Middle);
                    "Fill shapes".to_owned()
                }
                Part::Divider => {
                    let c = b.center();
                    let half =
                        if look.settings.strip_edge.is_upright() { vec2(10.0, 0.0) } else { vec2(0.0, 10.0) };
                    painter.line_segment([c - half, c + half], Stroke::new(1.0, pal.border));
                    continue;
                }
                Part::Colour => {
                    painter.circle_filled(b.center(), 8.0, colour(look.settings.colour));
                    if hovered || self.pop == Some(Pop::Colours) {
                        painter.circle_stroke(b.center(), 11.0, Stroke::new(1.2, pal.text_secondary));
                    }
                    "Colour".to_owned()
                }
                Part::Undo | Part::Redo | Part::Clear => {
                    let (icon, name) = match part {
                        Part::Undo => (IconShape::Undo, "Undo"),
                        Part::Redo => (IconShape::Redo, "Redo"),
                        _ => (IconShape::Bin, "Clear everything"),
                    };
                    let ink = if hovered { pal.text_primary } else { pal.text_secondary };
                    icon.paint_line(painter, b.shrink(9.0), ink);
                    name.to_owned()
                }
                Part::Size => {
                    let text = format!("{} PX", look.settings.effective_size());
                    painter.text(
                        b.center(),
                        egui::Align2::CENTER_CENTER,
                        &text,
                        tokens.font(11.0, Weight::Regular, true),
                        pal.text_secondary,
                    );
                    text
                }
                Part::Close => {
                    let ink = if hovered { pal.text_primary } else { pal.text_muted };
                    painter.text(
                        b.center(),
                        egui::Align2::CENTER_CENTER,
                        "✕",
                        FontId::proportional(12.0),
                        ink,
                    );
                    "Stop drawing".to_owned()
                }
            };
            ui.interact(
                b,
                Id::unique(("lum-doodle-strip", &self.screen.name, label.as_str())),
                egui::Sense::hover(),
            )
            .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
            if hovered {
                let keys = look.settings.tool_keys;
                let key = match part {
                    Part::Tool(t) if keys => Some(t.number()),
                    Part::Fill if keys => Some(8),
                    _ => None,
                };
                pointed = Some((b, label, key));
            }
        }
        if let Some((at, label, key)) = pointed {
            self.paint_tooltip(ui, area, look, (at, frame), &label, key);
        }
    }

    /// What the button under the mouse is, on the side of the strip that has room: only screen readers were told.
    fn paint_tooltip(
        &self,
        ui: &Ui,
        area: Rect,
        look: &Look<'_>,
        (button, strip): (Rect, Rect),
        label: &str,
        key: Option<usize>,
    ) {
        let tokens = Tokens::of(ui.ctx());
        let pal = &tokens.p;
        let words = ui.painter().layout_no_wrap(
            label.to_owned(),
            tokens.font(12.0, Weight::Regular, false),
            pal.text_primary,
        );
        let cap = if key.is_some() { 28.0 } else { 0.0 };
        let size = vec2(words.size().x + cap + 20.0, 28.0);
        let c = button.center();
        let at = match look.settings.strip_edge {
            strip::Edge::Top => pos2(c.x - size.x / 2.0, strip.max.y + 6.0),
            strip::Edge::Bottom => pos2(c.x - size.x / 2.0, strip.min.y - 6.0 - size.y),
            strip::Edge::Left => pos2(strip.max.x + 6.0, c.y - size.y / 2.0),
            strip::Edge::Right => pos2(strip.min.x - 6.0 - size.x, c.y - size.y / 2.0),
        };
        let at = at.max(area.min + vec2(4.0, 4.0)).min(area.max - size - vec2(4.0, 4.0));
        let tip = Rect::from_min_size(at, size);
        ui.painter().rect(tip, 7.0, pal.bg_base, Stroke::new(1.0, pal.border), StrokeKind::Inside);
        let y = tip.center().y - words.size().y / 2.0;
        ui.painter().galley(pos2(tip.min.x + 10.0, y), words, pal.text_primary);
        if let Some(key) = key {
            key_cap(ui, pos2(tip.max.x - 28.0, tip.center().y - 9.0), &key.to_string());
        }
    }

    fn paint_label(&mut self, painter: &egui::Painter, area: Rect, look: &Look<'_>) {
        let Some((at, until)) = self.label else { return };
        if look.now >= until {
            self.label = None;
            return;
        }
        let text = format!("{} px", look.settings.effective_size());
        let galley = painter.layout_no_wrap(text, FontId::proportional(13.0), Color32::WHITE);
        let r = Rect::from_min_size(area.min + at.to_vec2(), galley.size() + vec2(12.0, 6.0));
        painter.rect_filled(r, 5.0, Color32::from_black_alpha(170));
        painter.galley(r.min + vec2(6.0, 3.0), galley, Color32::WHITE);
    }
}

/// Dims `area` except for a circle around the mouse; a screen without the mouse is dimmed whole.
fn paint_spotlight(ui: &Ui, area: Rect, radius: f32) {
    let dim = Color32::from_black_alpha(170);
    let painter = ui.painter().with_clip_rect(area);
    match ui.input(|i| i.pointer.hover_pos()).filter(|p| area.contains(*p)) {
        Some(at) => {
            // one ring, thick enough to reach every corner from anywhere on the screen
            let width = area.size().length();
            painter.circle_stroke(at, radius + width / 2.0, Stroke::new(width, dim));
        }
        None => {
            painter.rect_filled(area, 0.0, dim);
        }
    }
}

/// Wheel notches this frame, up positive. A touchpad's small scrolls still count as one.
fn wheel_notches(events: &[egui::Event]) -> i32 {
    let mut lines = 0.0;
    for e in events {
        if let egui::Event::MouseWheel { unit, delta, .. } = e {
            lines += match unit {
                egui::MouseWheelUnit::Line => delta.y,
                egui::MouseWheelUnit::Page => delta.y * 3.0,
                egui::MouseWheelUnit::Point => delta.y / 50.0,
            };
        }
    }
    let steps = lines.trunc() as i32;
    if steps == 0 && lines != 0.0 { lines.signum() as i32 } else { steps }
}

/// The brush as the mouse pointer: a circle of the real size with a small cross in the middle.
fn paint_cursor(painter: &egui::Painter, at: Pos2, diameter: f32, ink: Color32) {
    let r = diameter.max(3.0) / 2.0;
    painter.circle_stroke(at, r, Stroke::new(3.0, Color32::from_black_alpha(160)));
    painter.circle_stroke(at, r, Stroke::new(1.4, ink));
    let cross = Stroke::new(1.0, Color32::from_white_alpha(200));
    painter.line_segment([at - vec2(2.0, 0.0), at + vec2(2.0, 0.0)], cross);
    painter.line_segment([at - vec2(0.0, 2.0), at + vec2(0.0, 2.0)], cross);
}

impl Moving {
    /// The mark that puts the text where it was let go; none when it was only clicked.
    fn done(self) -> Option<Mark> {
        let Mark::Text { id, x, centre_y, .. } = self.mark else { return None };
        let far = self.by.0.hypot(self.by.1) > 3.0;
        far.then_some(Mark::MoveText { id, x: x + self.by.0, centre_y: centre_y + self.by.1 })
    }
}

/// Every text of this run has a number of its own.
fn next_text_id() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl Overlay {
    fn toggle_pop(&mut self, pop: Pop) {
        self.pop = if self.pop == Some(pop) { None } else { Some(pop) };
    }

    /// Where the choices of the open row are.
    fn pop_cells(&self, look: &Look<'_>, parts: &[(Part, IRect)]) -> Vec<IRect> {
        let (part, count) = match self.pop {
            Some(Pop::Colours) => (Part::Colour, look.colours.len()),
            Some(Pop::Sizes) => (Part::Size, strip::SIZES.len()),
            None => return Vec::new(),
        };
        let Some((_, of)) = parts.iter().find(|(p, _)| *p == part) else { return Vec::new() };
        let f = self.free;
        let free = IRect::new(f.min.x as i32, f.min.y as i32, f.width() as i32, f.height() as i32);
        strip::choices(strip::frame(parts), *of, look.settings.strip_edge, count, free)
    }

    fn paint_pop(&self, ui: &Ui, area: Rect, look: &Look<'_>, parts: &[(Part, IRect)]) {
        let cells = self.pop_cells(look, parts);
        let to_ui = |r: &IRect| {
            Rect::from_min_size(area.min + vec2(r.x as f32, r.y as f32), vec2(r.w as f32, r.h as f32))
        };
        let Some(frame) = cells.iter().map(to_ui).reduce(|a, b| a.union(b)) else { return };
        let tokens = Tokens::of(ui.ctx());
        let pal = &tokens.p;
        let painter = ui.painter();
        let edge = Stroke::new(1.0, pal.border);
        painter.rect(frame.expand(4.0), tokens.r(), pal.bg_base, edge, StrokeKind::Inside);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        for (i, cell) in cells.iter().map(to_ui).enumerate() {
            let over = pointer.is_some_and(|p| cell.contains(p));
            let c = cell.center();
            let (name, chosen) = match self.pop {
                Some(Pop::Colours) => {
                    let fill = look.colours[i];
                    painter.circle(c, 9.0, colour(fill), Stroke::new(1.0, pal.border));
                    (format!("Draw in {}", fill.hex()), fill == look.settings.colour)
                }
                _ => {
                    let size = strip::SIZES[i];
                    painter.circle_filled(c, (size as f32 / 2.0).clamp(1.5, 12.0), pal.text_secondary);
                    (format!("{size} pixels wide"), size == look.settings.effective_size())
                }
            };
            if chosen || over {
                let ink = if chosen { pal.primary } else { pal.text_muted };
                painter.circle_stroke(c, 12.5, Stroke::new(1.5, ink));
            }
            ui.interact(cell, Id::unique(("lum-doodle-choice", &self.screen.name, i)), egui::Sense::hover())
                .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
        }
    }

    /// A text on its way to another place: its shape at the mouse, while the drawing keeps the old one.
    fn paint_moving(&self, painter: &egui::Painter, area: Rect, look: &Look<'_>) {
        let Some(Moving { mark: Mark::Text { x, centre_y, text, px, .. }, by, .. }) = &self.moving else {
            return;
        };
        let (a, b) = mark::text_box(x + by.0, centre_y + by.1, text, *px);
        let rect = Rect::from_min_max(area.min + vec2(a.0, a.1), area.min + vec2(b.0, b.1));
        painter.rect_filled(rect, 4.0, Color32::from_black_alpha(90));
        painter.rect_stroke(rect, 4.0, Stroke::new(1.5, colour(look.settings.colour)), StrokeKind::Middle);
    }
}

impl Underway {
    /// Where the shape ends with the mouse at `raw`.
    fn end_at(&self, raw: P, shift: bool) -> P {
        match self.live {
            Live::Shape(kind) if shift && self.constrains => kind.constrained(self.start, raw),
            _ => raw,
        }
    }

    /// Moves the stabilised position towards the mouse sample `raw`, and gives it.
    fn steady(&mut self, raw: P) -> P {
        let k = self.follow.clamp(0.0, 1.0);
        self.steady =
            (self.steady.0 + (raw.0 - self.steady.0) * k, self.steady.1 + (raw.1 - self.steady.1) * k);
        self.steady
    }
}
