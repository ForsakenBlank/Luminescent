//! The frozen screens of the screenshot tool: first the area is chosen (drag, click a window, Space for the screen),
//! then it can be pulled about and drawn on where it is, until one of the buttons beside it takes it away.

use std::sync::Arc;

use egui::{
    Color32, ColorImage, CursorIcon, Key, PointerButton, Pos2, Rect, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, UiBuilder, pos2, vec2,
};
use lum_platform::desktop::Window;
use lum_screen::doodle::{Settings as Pen, Tool, strip};
use lum_screen::shot::{self, Cover, Handle};
use lum_screen::{IRect, Point};
use lum_theme::colour::Rgb;

use super::job::{Hidden, Parts};
use crate::fonts::Weight;
use crate::theme::{Tokens, colour};
use crate::tools::colorpicker::{arrow, plain_loupe};
use crate::tools::doodle::overlay::{Act, Look, Overlay};
use crate::tools::frozen::{FrozenScreens, ScreenCx, Shot};
use crate::tools::hint_bar;
use crate::widgets::{IconButton, IconShape};
use crate::window::Edge;

/// How near a handle the mouse has to be.
const REACH: i32 = 9;
const BUTTON: f32 = 30.0;
const GAP: f32 = 10.0;

/// What the person asked for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Do {
    /// An area was chosen (and not only changed).
    Chosen,
    Copy,
    Save,
    SaveAs,
    Pin,
    /// Record a film of it.
    Film,
    /// Read the text in it.
    Read,
    /// Read the QR codes in it.
    Codes,
    /// Pick a colour from the frozen screens.
    Colour,
    CopyColour(Rgb),
    /// The area of the last time.
    Again,
    Close,
}

/// What the mouse does inside the area, besides pulling it about.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Brush {
    Draw(Tool),
    Hide(Cover),
}

const BRUSHES: [Brush; 10] = [
    Brush::Draw(Tool::Pen),
    Brush::Draw(Tool::Highlighter),
    Brush::Draw(Tool::Line),
    Brush::Draw(Tool::Rect),
    Brush::Draw(Tool::Ellipse),
    Brush::Draw(Tool::Arrow),
    Brush::Draw(Tool::Text),
    Brush::Draw(Tool::Step),
    Brush::Hide(Cover::Blur),
    Brush::Hide(Cover::Pixelate),
];
const KEYS: [Key; 10] = [
    Key::Num1,
    Key::Num2,
    Key::Num3,
    Key::Num4,
    Key::Num5,
    Key::Num6,
    Key::Num7,
    Key::Num8,
    Key::Num9,
    Key::Num0,
];

impl Brush {
    fn button(self) -> IconButton {
        match self {
            // the strip's own signs for these two are small beside the icons
            Brush::Draw(Tool::Rect) => IconButton::shape(IconShape::Halt),
            Brush::Draw(tool) => IconButton::new(tool.glyph()).font_px(16.0),
            Brush::Hide(Cover::Blur) => IconButton::shape(IconShape::Drop),
            Brush::Hide(Cover::Pixelate) => IconButton::shape(IconShape::Grid),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Brush::Draw(Tool::Pen) => "Pen",
            Brush::Draw(tool) => tool.tooltip(),
            Brush::Hide(Cover::Blur) => "Blur",
            Brush::Hide(Cover::Pixelate) => "Pixelate",
        }
    }
}

/// How the settings want it.
#[derive(Debug, Clone, Copy)]
pub struct Set {
    pub dim: f32,
    pub loupe: bool,
    /// A click takes the window under the mouse.
    pub windows: bool,
    /// The corners of a round window are see-through.
    pub corners: bool,
    /// Text Grab and QR codes are switched on.
    pub reads: bool,
    pub codes: bool,
    pub colours: bool,
    /// There can be films of the screen here.
    pub films: bool,
}

/// The chosen area, on one of the screens, in layout pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chosen {
    pub screen: usize,
    pub area: IRect,
    /// How round the corners of the window it was taken from are.
    pub round: f32,
}

#[derive(Debug, Clone, Copy)]
enum Press {
    New { screen: usize, from: Point, to: Point },
    Handle { handle: Handle, from: Point, area: IRect },
    Hide { how: Cover, from: Point, to: Point },
}

/// A covered part and the picture of it, once a thread has made it. Until then it is a grey box, so that what it hides
/// is gone from the screen at once.
struct Patch {
    id: u64,
    hidden: Hidden,
    texture: Option<TextureHandle>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Mark,
    Patch,
}

pub struct Picking {
    pub screens: FrozenScreens,
    pub work: Work,
}

pub struct Work {
    shots: Arc<Vec<Shot>>,
    windows: Vec<Window>,
    round: f32,
    pub chosen: Option<Chosen>,
    press: Option<Press>,
    pub brush: Option<Brush>,
    pub pen: Pen,
    canvas: Option<Overlay>,
    patches: Vec<Patch>,
    undone_patches: Vec<Patch>,
    steps: Vec<Step>,
    undone: Vec<Step>,
    /// Patches a thread should make a picture of: which, and of what.
    pub wanted: Vec<(u64, usize, Hidden)>,
    next_id: u64,
    pub set: Set,
}

impl std::fmt::Debug for Work {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Work")
            .field("chosen", &self.chosen)
            .field("brush", &self.brush)
            .finish_non_exhaustive()
    }
}

impl Work {
    pub fn new(shots: Arc<Vec<Shot>>, windows: Vec<Window>, round: f32, pen: Pen, set: Set) -> Work {
        Work {
            shots,
            windows,
            round,
            chosen: None,
            press: None,
            brush: None,
            pen,
            canvas: None,
            patches: Vec::new(),
            undone_patches: Vec::new(),
            steps: Vec::new(),
            undone: Vec::new(),
            wanted: Vec::new(),
            next_id: 0,
            set,
        }
    }

    /// What the finished picture is made of.
    pub fn parts(&mut self) -> Option<Parts> {
        let chosen = self.chosen?;
        let shot = self.shots.get(chosen.screen)?;
        let ratio = ratio(shot);
        let look = look(&self.pen, None, 0.0, 1);
        if let Some(canvas) = &mut self.canvas
            && let Some(Some(mark)) = canvas.close_text(true, &look)
        {
            // text still in its box belongs to the picture as well
            canvas.canvas.add(mark);
        }
        let drawing = self.canvas.as_ref().filter(|o| o.canvas.has_content()).map(|o| {
            let pixmap = o.canvas.pixmap();
            (pixmap.data().to_vec(), pixmap.width())
        });
        Some(Parts {
            shots: self.shots.clone(),
            screen: chosen.screen,
            area: shot::real(chosen.area, ratio),
            round: if self.set.corners { chosen.round * ratio as f32 } else { 0.0 },
            hidden: self.patches.iter().map(|p| p.hidden).collect(),
            drawing,
        })
    }

    /// The chosen area on the desktop, in layout pixels.
    pub fn on_desktop(&self) -> Option<Rect> {
        let chosen = self.chosen?;
        let at = self.shots.get(chosen.screen)?.screen.rect.min;
        let a = chosen.area;
        Some(Rect::from_min_size(at + vec2(a.x as f32, a.y as f32), vec2(a.w as f32, a.h as f32)))
    }

    pub fn shots(&self) -> Arc<Vec<Shot>> {
        self.shots.clone()
    }

    /// The monitor the area is on.
    pub fn screen_name(&self) -> Option<String> {
        Some(self.shots.get(self.chosen?.screen)?.screen.name.clone())
    }

    /// All of a screen.
    pub fn whole(&self, screen: usize) -> Option<Chosen> {
        let size = self.shots.get(screen)?.screen.rect.size();
        Some(Chosen { screen, area: IRect::new(0, 0, size.x as i32, size.y as i32), round: 0.0 })
    }

    /// The window under a point of a screen, cut to that screen.
    fn window_at(&self, screen: usize, p: Point) -> Option<Chosen> {
        self.windows.iter().filter_map(|w| self.window(w, screen)).find(|c| c.area.contains(p))
    }

    fn window(&self, w: &Window, screen: usize) -> Option<Chosen> {
        let rect = self.shots.get(screen)?.screen.rect;
        let [x, y, wide, high] = w.rect;
        let all = IRect::new(0, 0, rect.width() as i32, rect.height() as i32);
        let area = IRect::new(x - rect.min.x as i32, y - rect.min.y as i32, wide, high);
        let seen = area.clipped(&all);
        // one that fills the screen or hangs off it has no corners to cut
        let round = if seen == area && area != all { self.round } else { 0.0 };
        (!seen.is_empty()).then_some(Chosen { screen, area: seen, round })
    }

    /// The window that has the keyboard, on the screen most of it is on.
    pub fn active_window(&self) -> Option<Chosen> {
        let window = self.windows.iter().find(|w| w.active)?;
        let on = (0..self.shots.len()).filter_map(|i| self.window(window, i));
        on.max_by_key(|c| c.area.w * c.area.h)
    }

    pub fn choose(&mut self, chosen: Option<Chosen>) {
        if self.chosen.map(|c| c.screen) != chosen.map(|c| c.screen) {
            // what is drawn belongs to the screen it was drawn on
            self.canvas = None;
            self.patches.clear();
            self.undone_patches.clear();
            self.steps.clear();
            self.undone.clear();
        }
        if chosen.is_none() {
            self.brush = None;
        }
        self.chosen = chosen;
    }

    fn typing(&self) -> bool {
        self.canvas.as_ref().is_some_and(|o| o.text.is_some())
    }

    fn drawing(&self) -> bool {
        self.canvas.as_ref().is_some_and(Overlay::is_drawing)
    }

    pub fn take_brush(&mut self, brush: Option<Brush>) {
        self.brush = brush;
        let Some(shot) = self.chosen.and_then(|c| self.shots.get(c.screen)) else { return };
        if brush.is_some() && self.canvas.is_none() {
            let mut overlay = Overlay::new(shot.screen.clone());
            let size = shot.screen.rect.size();
            // exactly the picture's pixels, whatever the monitor's scale rounds to
            overlay.canvas =
                lum_screen::doodle::Canvas::new(size.x as u32, size.y as u32, ratio(shot) as f32);
            self.canvas = Some(overlay);
        }
    }

    /// The picture of a covered part came back from its thread.
    pub fn covered(&mut self, ctx: &egui::Context, id: u64, image: ColorImage) {
        if let Some(patch) = self.patches.iter_mut().chain(&mut self.undone_patches).find(|p| p.id == id) {
            patch.texture = Some(ctx.load_texture("screenshot-hidden", image, TextureOptions::NEAREST));
        }
    }

    fn hide(&mut self, screen: usize, area: IRect, how: Cover) {
        let Some(shot) = self.shots.get(screen) else { return };
        let ratio = ratio(shot);
        let strength = ((6.0 + f64::from(self.pen.effective_size()) * 1.5) * ratio).round() as i32;
        let hidden = Hidden { area: shot::real(area, ratio), how, strength };
        self.next_id += 1;
        self.wanted.push((self.next_id, screen, hidden));
        self.patches.push(Patch { id: self.next_id, hidden, texture: None });
        self.did(Step::Patch);
    }

    /// Something new was done: what was undone is gone.
    fn did(&mut self, step: Step) {
        self.steps.push(step);
        self.undone.clear();
        self.undone_patches.clear();
        if let Some(o) = &mut self.canvas {
            o.canvas.forget_undone();
        }
    }

    pub fn undo(&mut self) {
        match self.steps.pop() {
            Some(Step::Mark) => {
                if let Some(o) = &mut self.canvas {
                    o.canvas.undo();
                }
                self.undone.push(Step::Mark);
            }
            Some(Step::Patch) => {
                self.undone_patches.extend(self.patches.pop());
                self.undone.push(Step::Patch);
            }
            None => {}
        }
    }

    pub fn redo(&mut self) {
        match self.undone.pop() {
            Some(Step::Mark) => {
                if let Some(o) = &mut self.canvas {
                    o.canvas.redo();
                }
                self.steps.push(Step::Mark);
            }
            Some(Step::Patch) => {
                self.patches.extend(self.undone_patches.pop());
                self.steps.push(Step::Patch);
            }
            None => {}
        }
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Record => self.did(Step::Mark),
            Act::Add(mark) | Act::TextClosed(Some(mark)) => {
                if let Some(o) = &mut self.canvas {
                    o.canvas.add(mark);
                }
                self.did(Step::Mark);
            }
            Act::Size(steps) => {
                self.pen.change_size(steps);
            }
            // the rest is asked for by the doodle's own tools, which are not shown here
            _ => {}
        }
    }

    /// One screen for this frame: the mouse, the keys and everything on it.
    pub fn screen(&mut self, ui: &mut Ui, cx: &ScreenCx<'_>, out: &mut Vec<Do>) {
        let hover = ui.input(|i| i.pointer.hover_pos()).filter(|p| cx.area.contains(*p));
        let typing = self.typing();
        let bars = self.bars(cx);
        let over_bar =
            !self.drawing() && hover.is_some_and(|p| bars.iter().any(|b| b.expand(4.0).contains(p)));
        if cx.has_keys && !typing {
            self.keys(ui, cx, hover, out);
        }
        self.mouse(ui, cx, hover.filter(|_| !over_bar), out);
        self.paint(ui, cx, hover.filter(|_| !over_bar), typing);
        if let [tools, more] = bars[..] {
            self.tools(ui, tools, out);
            if self.brush.is_some() {
                self.inks(ui, more);
            }
        }
    }

    fn mine(&self, cx: &ScreenCx<'_>) -> Option<Chosen> {
        self.chosen.filter(|c| c.screen == cx.index)
    }

    fn keys(&mut self, ui: &Ui, cx: &ScreenCx<'_>, hover: Option<Pos2>, out: &mut Vec<Do>) {
        let mouse = hover.map(|p| cx.local(p));
        let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        let (command, shift) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |key| ui.input(|i| i.key_pressed(key));
        if pressed(Key::Escape) {
            out.push(Do::Close);
        }
        if !command && (pressed(Key::Space) || pressed(Key::F)) {
            let whole = self.whole(cx.index);
            self.choose(whole);
            out.push(Do::Chosen);
        }
        if !command && pressed(Key::R) {
            out.push(Do::Again);
        }
        if self.chosen.is_none() {
            if let (Some(p), true) = (mouse, !command && pressed(Key::C)) {
                out.push(Do::CopyColour(cx.shot.frame.at(p, cx.ratio())));
            }
            if let (Some(p), Some(step)) = (mouse, arrow(ui)) {
                let (x, y) = cx.desktop(cx.nudged(p, step));
                crate::tools::frozen::move_cursor(x, y);
            }
            return;
        }
        if pressed(Key::Enter) || copy || (command && pressed(Key::C)) {
            out.push(Do::Copy);
        }
        if command && pressed(Key::S) {
            out.push(if shift { Do::SaveAs } else { Do::Save });
        }
        if command && pressed(Key::Z) {
            if shift { self.redo() } else { self.undo() }
        }
        if command && pressed(Key::Y) {
            self.redo();
        }
        if command {
            return;
        }
        if pressed(Key::P) {
            out.push(Do::Pin);
        }
        if pressed(Key::V) {
            self.take_brush(None);
        }
        if let Some(i) = KEYS.iter().position(|k| pressed(*k)) {
            self.take_brush(Some(BRUSHES[i]));
        }
        if let (Some(mut chosen), Some((dx, dy, far))) = (self.mine(cx), arrow(ui)) {
            let by = if far { 10 } else { 1 };
            chosen.area = shot::dragged(chosen.area, Handle::Move, dx * by, dy * by, cx.size());
            chosen.round = 0.0;
            self.chosen = Some(chosen);
        }
    }

    fn mouse(&mut self, ui: &Ui, cx: &ScreenCx<'_>, hover: Option<Pos2>, out: &mut Vec<Do>) {
        let (down, other, released, double, latest) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.secondary_pressed(),
                i.pointer.primary_released(),
                i.pointer.button_double_clicked(PointerButton::Primary),
                i.pointer.latest_pos(),
            )
        });
        let mine = self.mine(cx);
        if let Some(p) = hover.map(|p| cx.local(p)) {
            if down && self.press.is_none() {
                self.press = match (self.brush, mine) {
                    (Some(Brush::Draw(_)), _) => None,
                    (Some(Brush::Hide(how)), Some(c)) if c.area.contains(p) => {
                        Some(Press::Hide { how, from: p, to: p })
                    }
                    (Some(Brush::Hide(_)), _) => None,
                    (None, _) => {
                        let handle = mine.and_then(|c| Some((shot::handle_at(c.area, p, REACH)?, c.area)));
                        Some(match handle {
                            Some((handle, area)) => Press::Handle { handle, from: p, area },
                            None => Press::New { screen: cx.index, from: p, to: p },
                        })
                    }
                };
            }
            if other && self.brush.is_none() {
                if self.chosen.is_some() { self.choose(None) } else { out.push(Do::Close) }
            }
        }
        let to = latest.map(|p| cx.local_within(p));
        match (&mut self.press, to) {
            (Some(Press::New { screen, to, .. }), Some(p)) if *screen == cx.index => *to = p,
            (Some(Press::Hide { to, .. }), Some(p)) if mine.is_some() => *to = p,
            (Some(Press::Handle { handle, from, area }), Some(p)) => {
                if let Some(mut c) = mine {
                    c.area = shot::dragged(*area, *handle, p.x - from.x, p.y - from.y, cx.size());
                    if c.area != *area {
                        c.round = 0.0;
                    }
                    self.chosen = Some(c);
                }
            }
            _ => {}
        }
        if !released {
            return;
        }
        match self.press {
            Some(Press::New { screen, from, to }) if screen == cx.index => {
                self.press = None;
                let area = IRect::spanning(from, to);
                let chosen = if area.w >= shot::LEAST && area.h >= shot::LEAST {
                    Some(Chosen { screen, area, round: 0.0 })
                } else if self.set.windows {
                    self.window_at(screen, to).or_else(|| self.whole(screen))
                } else {
                    None
                };
                if chosen.is_some() {
                    self.choose(chosen);
                    out.push(Do::Chosen);
                }
            }
            Some(Press::Handle { handle, .. }) if mine.is_some() => {
                self.press = None;
                if double && handle == Handle::Move {
                    out.push(Do::Copy);
                }
            }
            Some(Press::Hide { how, from, to }) => {
                if let Some(c) = mine {
                    self.press = None;
                    let area = IRect::spanning(from, to).clipped(&c.area);
                    if area.w >= shot::LEAST && area.h >= shot::LEAST {
                        self.hide(c.screen, area, how);
                    }
                }
            }
            _ => {}
        }
    }

    fn paint(&mut self, ui: &mut Ui, cx: &ScreenCx<'_>, hover: Option<Pos2>, typing: bool) {
        let tokens = Tokens::of(ui.ctx());
        let accent = tokens.p.primary;
        let painter = ui.painter().clone();
        painter.rect_filled(cx.area, 0.0, Color32::from_black_alpha((self.set.dim * 255.0) as u8));
        let lit = |r: Rect| {
            let part = |p: Pos2| {
                pos2((p.x - cx.area.min.x) / cx.area.width(), (p.y - cx.area.min.y) / cx.area.height())
            };
            painter.image(cx.texture, r, Rect::from_min_max(part(r.min), part(r.max)), Color32::WHITE);
        };
        let mouse = hover.map(|p| cx.local(p));
        let new = match self.press {
            Some(Press::New { screen, from, to }) if screen == cx.index => {
                Some(IRect::spanning(from, to)).filter(|a| a.w >= shot::LEAST && a.h >= shot::LEAST)
            }
            _ => None,
        };
        let border = |r: Rect| {
            // a dark line outside the coloured one, so that it is seen on any picture
            painter.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0, Color32::from_black_alpha(140)),
                StrokeKind::Outside,
            );
            painter.rect_stroke(r, 0.0, Stroke::new(1.5, accent), StrokeKind::Inside);
        };
        if let Some(area) = new {
            let r = cx.rect(area);
            lit(r);
            border(r);
            self.size(ui, cx, area);
        } else if let Some(c) = self.mine(cx) {
            let r = cx.rect(c.area);
            lit(r);
            self.contents(ui, cx, r, hover);
            border(r);
            if self.brush.is_none() {
                for (_, at) in shot::handles(c.area) {
                    painter.circle(cx.to_ui(at), 4.5, tokens.p.bg_base, Stroke::new(1.5, accent));
                }
                self.size(ui, cx, c.area);
                if let Some(p) = mouse {
                    ui.ctx().set_cursor_icon(cursor(shot::handle_at(c.area, p, REACH)));
                }
            }
        } else {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
            if let Some(p) = mouse.filter(|_| self.chosen.is_none()) {
                if let Some(under) = self.window_at(cx.index, p).filter(|_| self.set.windows) {
                    let r = cx.rect(under.area);
                    lit(r);
                    border(r);
                    self.size(ui, cx, under.area);
                }
                if self.set.loupe {
                    plain_loupe(ui, cx, p);
                }
            }
        }
        if new.is_some()
            && self.set.loupe
            && let Some(p) = mouse
        {
            plain_loupe(ui, cx, p);
        }
        if cx.hints && self.press.is_none() && !typing && !self.drawing() {
            self.hints(ui, cx);
        }
    }

    /// What is hidden and drawn in the area.
    fn contents(&mut self, ui: &mut Ui, cx: &ScreenCx<'_>, r: Rect, hover: Option<Pos2>) {
        let inside = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
        let ratio = cx.ratio() as f32;
        for patch in &self.patches {
            let a = patch.hidden.area;
            let at = cx.area.min + vec2(a.x as f32, a.y as f32) / ratio;
            let place = Rect::from_min_size(at, vec2(a.w as f32, a.h as f32) / ratio);
            match &patch.texture {
                Some(t) => {
                    let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    inside.image(t.id(), place, all, Color32::WHITE);
                }
                None => {
                    inside.rect_filled(place, 0.0, Color32::from_gray(90));
                }
            }
        }
        let Some(mut canvas) = self.canvas.take() else { return self.hiding(ui, cx) };
        let tool = match self.brush {
            Some(Brush::Draw(tool)) => Some(tool),
            _ => None,
        };
        let on_it = hover.is_some_and(|p| r.contains(p)) || canvas.is_drawing();
        let steps = canvas.canvas.marks().iter().filter_map(|m| match m {
            lum_screen::doodle::Mark::Step { number, .. } => Some(*number),
            _ => None,
        });
        let next = steps.max().map_or(self.pen.step_start, |n| n + 1);
        let now = ui.input(|i| i.time);
        let look = look(&self.pen, tool.filter(|_| on_it), now, next);
        let mut acts = Vec::new();
        let mut room = ui.new_child(UiBuilder::new().max_rect(cx.area));
        room.set_clip_rect(r.intersect(ui.clip_rect()));
        let edge = Edge { free: cx.area, round: 0.0, overlap: 0.0 };
        canvas.frame(&mut room, cx.area, &edge, &look, &mut acts);
        self.canvas = Some(canvas);
        for act in acts {
            self.act(act);
        }
        self.hiding(ui, cx);
    }

    /// The box being dragged with Blur or Pixelate.
    fn hiding(&self, ui: &Ui, cx: &ScreenCx<'_>) {
        if matches!(self.brush, Some(Brush::Hide(_))) {
            ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        }
        let (Some(Press::Hide { from, to, .. }), Some(c)) = (self.press, self.mine(cx)) else { return };
        let r = cx.rect(IRect::spanning(from, to).clipped(&c.area));
        let painter = ui.painter();
        painter.rect_filled(r, 0.0, Color32::from_white_alpha(60));
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::BLACK), StrokeKind::Outside);
        painter.rect_stroke(r, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
    }

    /// "640 × 480" at the corner of an area, in the picture's own pixels.
    fn size(&self, ui: &Ui, cx: &ScreenCx<'_>, area: IRect) {
        let tokens = Tokens::of(ui.ctx());
        let real = shot::real(area, cx.ratio());
        let words = format!("{} × {}", real.w, real.h);
        let galley = ui.painter().layout_no_wrap(
            words,
            tokens.font(12.0, Weight::Medium, true),
            tokens.p.text_primary,
        );
        let size = galley.size() + vec2(14.0, 8.0);
        let r = cx.rect(area);
        let above = r.min.y - size.y - 8.0;
        let at = pos2(
            r.min.x.min(cx.area.max.x - size.x - 4.0),
            if above >= cx.area.min.y + 2.0 { above } else { r.min.y + 8.0 },
        );
        let chip = Rect::from_min_size(at, size);
        ui.painter().rect(chip, tokens.p.chip(6.0), tokens.p.bg_base, tokens.p.line(), StrokeKind::Inside);
        ui.painter().galley(chip.min + vec2(7.0, 4.0), galley, tokens.p.text_primary);
    }

    fn hints(&self, ui: &mut Ui, cx: &ScreenCx<'_>) {
        let top = cx.area.min.y + hint_bar::TOP;
        if self.chosen.is_none() {
            let mut keys = vec![("Drag", "an area")];
            if self.set.windows {
                // where the desktop does not say which windows there are, a click takes the screen
                keys.push(("Click", if self.windows.is_empty() { "this screen" } else { "a window" }));
            }
            keys.extend([("Space", "this screen"), ("R", "same as last time"), ("C", "copies the colour")]);
            keys.push(("Esc", "closes"));
            hint_bar::show(ui, cx.area, top, &keys);
            return;
        }
        // not over the picture itself
        if self.mine(cx).is_some_and(|c| c.area.y as f32 > hint_bar::TOP + 70.0) {
            let keys = [
                ("Enter", "copies"),
                ("Ctrl+S", "saves"),
                ("P", "pins"),
                ("1 to 0", "draw and hide"),
                ("Ctrl+Z", "undo"),
                ("Esc", "closes"),
            ];
            hint_bar::show(ui, cx.area, top, &keys);
        }
    }

    /// Where the tools go: below the area, above it when there is no room, else inside it. The colours and sizes are
    /// the second bar.
    fn bars(&self, cx: &ScreenCx<'_>) -> Vec<Rect> {
        let Some(c) = self.mine(cx) else { return Vec::new() };
        if self.press.is_some() || self.drawing() {
            return Vec::new();
        }
        let buttons = 1 + BRUSHES.len() + 2 + 5 + self.extras().len();
        let wide = |n: usize, gaps: f32| n as f32 * (BUTTON + 2.0) + gaps * GAP + 10.0;
        let size = vec2(wide(buttons, 3.0), BUTTON + 10.0);
        let more = vec2((self.inks_shown().len() + strip::SIZES.len()) as f32 * 26.0 + GAP + 14.0, 36.0);
        let r = cx.rect(c.area);
        let both = size.y + 6.0 + more.y;
        let y = if r.max.y + 12.0 + both < cx.area.max.y {
            r.max.y + 12.0
        } else if r.min.y - 12.0 - both - 30.0 > cx.area.min.y {
            r.min.y - 12.0 - both - 30.0
        } else {
            r.max.y.min(cx.area.max.y) - both - 12.0
        };
        let x =
            |w: f32| (r.center().x - w / 2.0).min(cx.area.max.x - w - 8.0).max(cx.area.min.x + 8.0).round();
        let tools = Rect::from_min_size(pos2(x(size.x), y.round()), size);
        let second = Rect::from_min_size(pos2(x(more.x), (y + size.y + 6.0).round()), more);
        vec![tools, second]
    }

    fn extras(&self) -> Vec<(IconShape, &'static str, Do)> {
        let mut out = Vec::new();
        if self.set.reads {
            out.push((IconShape::Letters, "Read the text in it", Do::Read));
        }
        if self.set.codes {
            out.push((IconShape::Qr, "Read a QR code in it", Do::Codes));
        }
        if self.set.colours {
            out.push((IconShape::Crosshair, "Pick a colour", Do::Colour));
        }
        if self.set.films {
            out.push((IconShape::Film, "Record it", Do::Film));
        }
        out
    }

    fn tools(&mut self, ui: &mut Ui, bar: Rect, out: &mut Vec<Do>) {
        let mut row = framed(ui, bar);
        let mut brush = self.brush;
        let crop = IconButton::new("⛶").size(BUTTON).checked(brush.is_none()).ghost();
        if row.add(crop.tooltip("Move and resize  (V)")).clicked() {
            brush = None;
        }
        for (i, b) in BRUSHES.into_iter().enumerate() {
            let tip = format!("{}  ({})", b.name(), (i + 1) % 10);
            let button = b.button().size(BUTTON).checked(brush == Some(b)).ghost().tooltip(tip);
            if row.add(button).clicked() {
                brush = if brush == Some(b) { None } else { Some(b) };
            }
        }
        if brush != self.brush {
            self.take_brush(brush);
        }
        divider(&mut row);
        let button = |row: &mut Ui, icon: IconShape, tip: &str, on: bool| {
            row.add_enabled(on, IconButton::shape(icon).size(BUTTON).ghost().tooltip(tip)).clicked()
        };
        if button(&mut row, IconShape::Undo, "Undo  (Ctrl+Z)", !self.steps.is_empty()) {
            self.undo();
        }
        if button(&mut row, IconShape::Redo, "Redo  (Ctrl+Y)", !self.undone.is_empty()) {
            self.redo();
        }
        divider(&mut row);
        for (icon, tip, act) in self.extras() {
            if button(&mut row, icon, tip, true) {
                out.push(act);
            }
        }
        divider(&mut row);
        let last = [
            (IconShape::Pin, "Pin it on the screen  (P)", Do::Pin),
            (IconShape::Folder, "Save as…  (Ctrl+Shift+S)", Do::SaveAs),
            (IconShape::Save, "Save  (Ctrl+S)", Do::Save),
            (IconShape::Copy, "Copy  (Enter)", Do::Copy),
            (IconShape::Close, "Close  (Esc)", Do::Close),
        ];
        for (icon, tip, act) in last {
            if button(&mut row, icon, tip, true) {
                out.push(act);
            }
        }
    }

    fn inks_shown(&self) -> Vec<Rgb> {
        let mut out: Vec<Rgb> = self.pen.swatches.iter().copied().take(8).collect();
        if !out.contains(&self.pen.colour) {
            out.insert(0, self.pen.colour);
        }
        out
    }

    /// The colours and sizes of the tool in use.
    fn inks(&mut self, ui: &mut Ui, bar: Rect) {
        let hides = matches!(self.brush, Some(Brush::Hide(_)));
        let mut row = framed(ui, bar);
        let tokens = Tokens::of(row.ctx());
        for ink in self.inks_shown() {
            let (rect, response) = row.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
            let on = ink == self.pen.colour && !hides;
            let ring = if on { Stroke::new(2.0, tokens.p.primary) } else { tokens.p.line() };
            row.painter().circle(rect.center(), if on { 9.0 } else { 8.0 }, colour(ink), ring);
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, ink.hex()));
            if response.on_hover_text(ink.hex()).clicked() {
                self.pen.colour = ink;
            }
        }
        divider(&mut row);
        for size in strip::SIZES {
            let (rect, response) = row.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
            let on = size == self.pen.effective_size();
            let ink = if on { tokens.p.primary } else { tokens.p.text_secondary };
            row.painter().circle_filled(rect.center(), (size as f32 / 4.0 + 1.5).min(11.0), ink);
            let name = format!("Size {size}");
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
            if response.on_hover_text(&name).clicked() {
                let by = size as i32 - self.pen.effective_size() as i32;
                self.pen.change_size(by);
            }
        }
    }
}

/// Real pixels of a frozen screen to one of the layout.
pub fn ratio(shot: &Shot) -> f64 {
    shot.frame.ratio(f64::from(shot.screen.rect.width()))
}

fn look(pen: &Pen, tool: Option<Tool>, now: f64, next_step: u32) -> Look<'_> {
    Look {
        active: tool.is_some(),
        goes_on: true,
        clean: false,
        show_bg: false,
        settings: pen,
        tool: tool.unwrap_or(Tool::Pen),
        fill: false,
        spotlight: false,
        now,
        hints: Vec::new(),
        smoothing: pen.smoothing_now(false),
        colours: Vec::new(),
        next_step,
    }
}

fn cursor(handle: Option<Handle>) -> CursorIcon {
    match handle {
        Some(Handle::Move) => CursorIcon::Move,
        Some(Handle::Edge(0, _)) => CursorIcon::ResizeVertical,
        Some(Handle::Edge(_, 0)) => CursorIcon::ResizeHorizontal,
        Some(Handle::Edge(x, y)) if x == y => CursorIcon::ResizeNwSe,
        Some(Handle::Edge(..)) => CursorIcon::ResizeNeSw,
        None => CursorIcon::Crosshair,
    }
}

/// A bar's background and a row inside it.
fn framed(ui: &mut Ui, bar: Rect) -> Ui {
    let tokens = Tokens::of(ui.ctx());
    let round = tokens.p.pill(bar.height() / 2.0);
    ui.painter().rect(bar, round, tokens.p.bg_base, tokens.p.line(), StrokeKind::Inside);
    let mut row = ui.new_child(
        UiBuilder::new().max_rect(bar.shrink(5.0)).layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    row.spacing_mut().item_spacing.x = 2.0;
    row
}

fn divider(row: &mut Ui) {
    let line = Tokens::of(row.ctx()).p.line();
    let (r, _) = row.allocate_exact_size(vec2(GAP - 2.0, 18.0), egui::Sense::hover());
    row.painter().vline(r.center().x, r.y_range(), line);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::Screen;

    fn work(windows: Vec<Window>) -> Work {
        let shot = |i: usize, name: &str, x: f32, scale: f32| {
            let screen = Screen::new(name, Rect::from_min_size(pos2(x, 0.0), vec2(200.0, 100.0)));
            let screen = screen.with_scale(scale);
            let frame = lum_platform::capture::Fake::frame(i, &screen.monitor());
            Shot { screen, frame }
        };
        let shots = Arc::new(vec![shot(0, "A", 0.0, 1.0), shot(1, "B", 200.0, 1.5)]);
        let set = Set {
            dim: 0.4,
            loupe: false,
            windows: true,
            corners: true,
            reads: true,
            codes: true,
            colours: true,
            films: true,
        };
        Work::new(shots, windows, 10.0, Pen::default(), set)
    }

    fn window(rect: [i32; 4], active: bool) -> Window {
        Window { rect, active, ..Window::default() }
    }

    #[test]
    fn a_click_takes_the_window_on_top_on_the_screen_with_the_mouse() {
        let on_top = window([150, 20, 100, 50], false);
        let w = work(vec![on_top, window([210, 0, 180, 100], true)]);
        let here = w.window_at(1, Point::new(20, 30)).expect("the one on top");
        assert_eq!(here.area, IRect::new(0, 20, 50, 50), "cut to this screen");
        assert_eq!(here.round, 0.0, "half of it is on the other screen");
        let other = w.window_at(1, Point::new(100, 80)).expect("the one below it");
        assert_eq!((other.area, other.round), (IRect::new(10, 0, 180, 100), 10.0));
        assert_eq!(w.window_at(0, Point::new(10, 10)), None);
        assert_eq!(w.active_window().map(|c| (c.screen, c.area)), Some((1, IRect::new(10, 0, 180, 100))));
    }

    #[cfg(not(windows))]
    #[test]
    fn the_picture_has_the_real_pixels_of_a_scaled_screen() {
        let mut w = work(Vec::new());
        w.choose(Some(Chosen { screen: 1, area: IRect::new(11, 7, 20, 10), round: 4.0 }));
        w.take_brush(Some(Brush::Draw(Tool::Pen)));
        let canvas = &w.canvas.as_ref().expect("a canvas").canvas;
        assert_eq!((canvas.width(), canvas.height()), (300, 150));
        let parts = w.parts().expect("chosen");
        assert_eq!((parts.area, parts.round), (IRect::new(17, 11, 30, 15), 6.0));
        assert!(parts.drawing.is_none(), "nothing is drawn");
        let picture = parts.build();
        assert_eq!(picture.get(15, 7), w.shots[1].frame.get(32, 18));
    }

    #[test]
    fn hidden_parts_and_drawings_are_undone_in_order() {
        let mut w = work(Vec::new());
        w.choose(w.whole(0));
        w.take_brush(Some(Brush::Draw(Tool::Pen)));
        w.hide(0, IRect::new(10, 10, 30, 20), Cover::Blur);
        let step =
            lum_screen::doodle::Mark::Step { at: (50.0, 50.0), number: 1, px: 20.0, colour: Rgb::BLACK };
        w.act(Act::Add(step));
        w.hide(0, IRect::new(60, 10, 30, 20), Cover::Pixelate);
        let have = |w: &Work| (w.patches.len(), w.canvas.as_ref().map_or(0, |o| o.canvas.marks().len()));
        assert_eq!(have(&w), (2, 1));
        w.undo();
        w.undo();
        assert_eq!(have(&w), (1, 0));
        w.redo();
        assert_eq!(have(&w), (1, 1));
        w.hide(0, IRect::new(0, 0, 9, 9), Cover::Blur);
        w.redo();
        assert_eq!(have(&w), (2, 1), "what was undone is gone once something new is done");
        w.choose(w.whole(1));
        assert_eq!(have(&w), (0, 0), "another screen, another drawing");
    }
}
