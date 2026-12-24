//! The screens frozen for the colour picker, the ruler and text grab: every monitor is grabbed once, on a
//! worker thread, and each picture is shown full size on its own monitor in a window of its own, at the
//! monitor's real pixels. The tool paints on top of it and reads the mouse and keys from it.
//!
//! On Hyprland a window can not place itself, so each window is titled per monitor and a cover rule (one
//! prefix per tool, registered when the app starts) opens it full size on its monitor. Windows places it
//! itself, in real pixels. On Wayland desktops with layer-shell each screen is a layer of the desktop instead
//! (D83), which needs no rule and can not be moved by window binds. Where there are no separate windows (tests, the gallery) the screens are drawn into
//! the one window at their desktop rectangles.

use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use egui::{
    Color32, ColorImage, Context, Id, Pos2, Rect, Response, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Ui, ViewportBuilder, ViewportId, pos2, vec2,
};
use lum_platform::capture::{Capture, Frame};
use lum_platform::desktop::{self, APP_ID};
use lum_screen::{IRect, Point};

use crate::fonts::Weight;
use crate::theme::Tokens;
use crate::window::{self, Input, Keyboard, Layer, LayerSpec, Screen};
use crate::{Request, Services};

/// The cover prefixes, one per tool, so two tools never share a window title. The app registers each with the
/// desktop when it starts (`Desktop::start`).
pub const COLOUR_PICKER: &str = "Luminescent colour picker";
pub const RULER: &str = "Luminescent ruler";
pub const TEXT_GRAB: &str = "Luminescent text grab";
pub const PREFIXES: [&str; 3] = [COLOUR_PICKER, RULER, TEXT_GRAB];

/// The frozen screens' layer where they are layers of the desktop (D83): above everything, bars and full-screen
/// games included, because the picture already shows them.
pub const LAYER: Layer = Layer::Overlay;
pub const ZONE: i32 = -1;

/// What a frozen screen asks of the layer-shell host: the whole screen, the mouse everywhere, and all the keys on
/// the screen that has them. Only one surface holds the keyboard exclusively at a time, or the desktop would
/// choose between them.
pub fn layer_spec(screen: &Screen, keys: bool) -> LayerSpec {
    let keyboard = if keys { Keyboard::Exclusive } else { Keyboard::None };
    LayerSpec::cover(screen, LAYER, ZONE).keyboard(keyboard).input(Input::Whole)
}

/// One monitor as it was when the tool started.
#[derive(Debug, Clone)]
pub struct Shot {
    pub screen: Screen,
    pub frame: Frame,
}

/// What a grab brought back.
#[derive(Debug, Clone)]
pub struct Grabbed {
    pub shots: Arc<Vec<Shot>>,
    /// The monitors there is no picture of, and why.
    pub missing: Vec<(String, String)>,
    /// Where the mouse was, in desktop coordinates. Asked here and not by the tool: it is a question to the desktop.
    pub cursor: Option<(i32, i32)>,
}

impl Grabbed {
    /// What to say about monitors that could not be grabbed while others could.
    pub fn complaint(&self) -> Option<String> {
        let said: Vec<String> = self.missing.iter().map(|(name, e)| format!("{name}: {e}")).collect();
        (!said.is_empty()).then(|| format!("Could not grab {}", said.join(", ")))
    }
}

/// A grab that takes longer than this is given up, or the tool's hotkey would do nothing until a restart.
const GIVE_UP: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 8 });

/// Every screen in `screens`, waiting for them here (call it on a worker thread).
pub fn take(capture: Arc<dyn Capture>, screens: Vec<Screen>, give_up: Duration) -> Result<Grabbed, String> {
    let monitors: Vec<_> = screens.iter().map(Screen::monitor).collect();
    let (tx, rx) = std::sync::mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("screen-grab-wait".into())
        .spawn(move || tx.send(capture.grab(&monitors)));
    spawned.map_err(|e| e.to_string())?;
    let frames = rx.recv_timeout(give_up).map_err(|e| match e {
        std::sync::mpsc::RecvTimeoutError::Timeout => "the screen did not answer".to_owned(),
        std::sync::mpsc::RecvTimeoutError::Disconnected => "taking the picture went wrong".to_owned(),
    })?;
    let (mut shots, mut missing) = (Vec::new(), Vec::new());
    for (screen, frame) in screens.into_iter().zip(frames) {
        match frame {
            Ok(frame) if !frame.is_empty() => shots.push(Shot { screen, frame }),
            Ok(_) => {}
            Err(e) => {
                tracing::warn!("could not grab {}: {e}", screen.name);
                missing.push((screen.name, e));
            }
        }
    }
    if shots.is_empty() {
        let first = missing.into_iter().next().map(|(_, e)| e);
        return Err(first.unwrap_or_else(|| "there is no screen to grab".to_owned()));
    }
    Ok(Grabbed { shots: Arc::new(shots), missing, cursor: desktop::cursor() })
}

/// Which tool has the screens frozen, and the picture it shows. Only one can: two of them were two full-screen
/// windows on top of each other, both with the keyboard.
#[derive(Debug, Clone)]
struct Owner {
    tool: &'static str,
    shots: Weak<Vec<Shot>>,
}

fn owner_id() -> Id {
    Id::unique("lum-frozen-owner")
}

/// Closes whatever frozen screens are up.
pub fn close_any(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(owner_id(), Owner { tool: "", shots: Weak::new() }));
    ctx.request_repaint();
}

/// The arrow keys move the mouse a pixel at a time, and holding one down is a question to the desktop on every repeat:
/// a thread asks them, and only the newest of the ones that are waiting.
pub fn move_cursor(x: i32, y: i32) {
    static MOVES: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<(i32, i32)>>> =
        std::sync::OnceLock::new();
    let moves = MOVES.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<(i32, i32)>();
        let spawned = std::thread::Builder::new().name("cursor-move".into()).spawn(move || {
            while let Ok(first) = rx.recv() {
                let (x, y) = rx.try_iter().last().unwrap_or(first);
                desktop::move_cursor(x, y);
            }
        });
        if let Err(e) = spawned {
            tracing::warn!("could not start moving the mouse: {e}");
        }
        Mutex::new(tx)
    });
    if let Ok(moves) = moves.lock() {
        let _ = moves.send((x, y));
    }
}

/// Every screen, grabbed on a worker thread; `done` gets them (or why none could be grabbed) on that thread. While
/// another tool has them frozen its picture is used again: a new one would have that tool on it. With `clear`, the
/// overlay and the palette are asked to go first.
pub fn grab(
    ctx: &Context,
    clear: Option<&Services>,
    done: impl FnOnce(Result<Grabbed, String>) + Send + 'static,
) {
    let frozen = ctx.data(|d| d.get_temp::<Owner>(owner_id())).and_then(|o| o.shots.upgrade());
    let (screens, capture) = (window::screens_in(ctx), window::capture(ctx));
    let wait = clear.is_some() && !crate::overlay::is_clear();
    if let Some(services) = clear.filter(|_| wait) {
        services.send(Request::ClearScreen);
    }
    // called on every way out, also when the thread can not even start
    let done = Arc::new(Mutex::new(Some(done)));
    let answer = {
        let done = done.clone();
        move |got| {
            if let Some(done) = done.lock().ok().and_then(|mut d| d.take()) {
                done(got);
            }
        }
    };
    let on_thread = answer.clone();
    let spawned = std::thread::Builder::new().name("screen-grab".into()).spawn(move || {
        if let Some(shots) = frozen {
            on_thread(Ok(Grabbed { shots, missing: Vec::new(), cursor: desktop::cursor() }));
            return;
        }
        let asked = Instant::now();
        while wait && !crate::overlay::is_clear() && asked.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(5));
        }
        on_thread(take(capture, screens, GIVE_UP));
    });
    if let Err(e) = spawned {
        answer(Err(format!("could not start grabbing the screen: {e}")));
    }
}

/// What a tool knows about the screen it is painting this frame.
#[derive(Debug)]
pub struct ScreenCx<'a> {
    pub index: usize,
    pub shot: &'a Shot,
    /// Where the screen is in the window being drawn (the whole window, or its desktop rectangle in tests).
    pub area: Rect,
    /// The first screen in the list, where hints show before the mouse arrives.
    pub primary: bool,
    /// Every screen that is frozen.
    pub all: &'a [Shot],
    /// This screen gets the keys this frame (the one with the keyboard, or the mouse in tests).
    pub has_keys: bool,
    /// The frozen picture, to draw part of it again (text grab's selection, undimmed).
    pub texture: egui::TextureId,
}

impl ScreenCx<'_> {
    /// Real pixels per layout pixel on this screen.
    pub fn ratio(&self) -> f64 {
        self.shot.frame.ratio(f64::from(self.area.width()))
    }

    /// The screen's size in layout pixels.
    pub fn size(&self) -> (i32, i32) {
        (self.area.width().round() as i32, self.area.height().round() as i32)
    }

    /// A position in the window as a point on the screen.
    pub fn local(&self, p: Pos2) -> Point {
        let v = p - self.area.min;
        Point::new(v.x.floor() as i32, v.y.floor() as i32)
    }

    /// The same, on the edge for a position beyond it: a drag that is flung too far ends there.
    pub fn local_within(&self, p: Pos2) -> Point {
        let (p, (w, h)) = (self.local(p), self.size());
        Point::new(p.x.clamp(0, w - 1), p.y.clamp(0, h - 1))
    }

    /// Where an arrow key takes the pointer: on to the next screen, but not off the desktop.
    pub fn nudged(&self, p: Point, (dx, dy, shift): (i32, i32, bool)) -> Point {
        let to = lum_screen::colour::nudge(p, dx, dy, shift);
        let (x, y) = self.desktop(to);
        let at = pos2(x as f32, y as f32);
        let elsewhere = |s: &Shot| s.screen.name != self.shot.screen.name && s.screen.rect.contains(at);
        if self.all.iter().any(elsewhere) {
            return to;
        }
        let (w, h) = self.size();
        Point::new(to.x.clamp(0, w - 1), to.y.clamp(0, h - 1))
    }

    pub fn to_ui(&self, p: Point) -> Pos2 {
        self.area.min + vec2(p.x as f32, p.y as f32)
    }

    pub fn rect(&self, r: IRect) -> Rect {
        Rect::from_min_size(self.to_ui(Point::new(r.x, r.y)), vec2(r.w as f32, r.h as f32))
    }

    /// The point in desktop coordinates (where the system's mouse pointer is moved to).
    pub fn desktop(&self, p: Point) -> (i32, i32) {
        let origin = self.shot.screen.rect.min;
        let k = self.shot.screen.rect.width() / self.area.width().max(1.0);
        ((origin.x + p.x as f32 * k).round() as i32, (origin.y + p.y as f32 * k).round() as i32)
    }
}

/// The frozen screens of one tool while it is open.
pub struct FrozenScreens {
    tool: &'static str,
    shots: Arc<Vec<Shot>>,
    textures: Vec<Option<TextureHandle>>,
    /// When the hotkey was pressed, to report how long the screens took to come up.
    requested: Instant,
    reported: bool,
    /// The screen that was last given the keyboard.
    focused: Option<usize>,
    /// The screen the mouse was on when they came up. Asked once: it is a question to the desktop, and asking on
    /// every frame made the loupe trail behind the mouse.
    start: usize,
}

impl std::fmt::Debug for FrozenScreens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrozenScreens").field("tool", &self.tool).field("screens", &self.shots.len()).finish()
    }
}

impl FrozenScreens {
    /// `tool` is the cover prefix the app registered for this tool ("Luminescent colour picker"). It has the screens
    /// from now on; a tool that had them sees [`FrozenScreens::superseded`].
    pub fn new(ctx: &Context, tool: &'static str, got: &Grabbed, requested: Instant) -> FrozenScreens {
        let shots = got.shots.clone();
        let owner = Owner { tool, shots: Arc::downgrade(&shots) };
        ctx.data_mut(|d| d.insert_temp(owner_id(), owner));
        let at = got.cursor.map(|(x, y)| pos2(x as f32, y as f32));
        let start = at.and_then(|at| shots.iter().position(|s| s.screen.rect.contains(at))).unwrap_or(0);
        let textures = shots.iter().map(|_| None).collect();
        FrozenScreens { tool, shots, textures, requested, reported: false, focused: None, start }
    }

    /// Another tool has taken the screens, or all of them were asked to go.
    pub fn superseded(&self, ctx: &Context) -> bool {
        ctx.data(|d| d.get_temp::<Owner>(owner_id())).is_some_and(|o| o.tool != self.tool)
    }

    pub fn shots(&self) -> &[Shot] {
        &self.shots
    }

    /// The screen the desktop point is on, with the point on it in layout pixels.
    pub fn at_desktop(&self, x: i32, y: i32) -> Option<(usize, Point)> {
        let at = pos2(x as f32, y as f32);
        let i = self.shots.iter().position(|s| s.screen.rect.contains(at))?;
        let rect = self.shots[i].screen.rect;
        Some((i, Point::new((at.x - rect.min.x) as i32, (at.y - rect.min.y) as i32)))
    }

    fn texture(&mut self, ctx: &Context, i: usize) -> egui::TextureId {
        let tool = self.tool;
        let shot = &self.shots[i];
        self.textures[i]
            .get_or_insert_with(|| {
                let size = [shot.frame.width as usize, shot.frame.height as usize];
                let image = ColorImage::from_rgba_unmultiplied(size, &shot.frame.rgba);
                ctx.load_texture(format!("{tool} {}", shot.screen.name), image, TextureOptions::NEAREST)
            })
            .id()
    }

    /// Draws every screen for this frame and lets the tool paint on each and read its input. Call it every
    /// frame while the tool is open; the windows close when it is no longer called.
    pub fn show(&mut self, ctx: &Context, mut paint: impl FnMut(&mut Ui, &ScreenCx<'_>, &Response)) {
        let embedded = ctx.embed_viewports();
        for i in 0..self.shots.len() {
            let texture = self.texture(ctx, i);
            let screen = self.shots[i].screen.clone();
            let id = Id::unique(("lum-frozen", self.tool, &screen.name));
            if embedded {
                let area = screen.rect;
                let has_keys = ctx.pointer_hover_pos().map_or(i == 0, |p| area.contains(p));
                let shot = &self.shots[i];
                egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(area.min).constrain(false).show(
                    ctx,
                    |ui| {
                        ui.set_clip_rect(area);
                        let response = ui.interact(area, id, Sense::click_and_drag());
                        ui.painter().image(texture, area, full_uv(), Color32::WHITE);
                        let all = &self.shots;
                        let cx = ScreenCx { index: i, shot, area, primary: i == 0, all, has_keys, texture };
                        paint(ui, &cx, &response);
                    },
                );
                continue;
            }
            let title = desktop::cover_title(self.tool, &screen.name);
            let front = self.start == i;
            let builder = ViewportBuilder::default()
                .with_title(title.clone())
                .with_app_id(APP_ID)
                .with_decorations(false)
                .with_always_on_top()
                .with_taskbar(false)
                .with_resizable(false)
                .with_active(front)
                .with_position(screen.rect.min)
                .with_inner_size(screen.rect.size());
            let mut hovered = false;
            let mut focused = false;
            let shot = &self.shots[i];
            let viewport = ViewportId::from_hash_of(("lum-frozen", self.tool, &screen.name));
            let keys = self.focused.unwrap_or(self.start) == i;
            let layered = window::layer(ctx, viewport, layer_spec(&screen, keys));
            ctx.show_viewport_immediate(viewport, builder, |ui, _| {
                let area = Rect::from_min_size(Pos2::ZERO, ui.ctx().content_rect().size());
                hovered = ui.input(|inp| inp.pointer.has_pointer());
                focused = ui.input(|inp| inp.focused);
                let response = ui.interact(area, id, Sense::click_and_drag());
                ui.painter().image(texture, area, full_uv(), Color32::WHITE);
                let all = &self.shots;
                let cx = ScreenCx { index: i, shot, area, primary: i == 0, all, has_keys: focused, texture };
                paint(ui, &cx, &response);
            });
            if layered {
                // the keyboard follows the mouse: the screen it moved onto asks for the keys next pass
                if hovered && !focused && self.focused != Some(i) {
                    self.focused = Some(i);
                    ctx.request_repaint();
                }
                continue;
            }
            let placer = window::placer(ctx);
            window::shown(ctx, &title, None, front && self.focused.is_none());
            let r = screen.rect;
            placer.cover(&title, (r.min.x as i32, r.min.y as i32, r.width() as i32, r.height() as i32));
            // keys go to the screen the mouse is on
            if hovered && !focused && self.focused != Some(i) {
                self.focused = Some(i);
                placer.focus(&title);
            }
        }
        if !self.reported {
            self.reported = true;
            let ms = self.requested.elapsed().as_secs_f64() * 1000.0;
            tracing::info!("{}: frozen screens up {ms:.0} ms after the hotkey", self.tool);
        }
    }
}

fn full_uv() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

/// The pill at the top of a frozen screen: the sparkle, then the parts with dots between them, in mono
/// capitals. `top` is its top edge, centred on `centre_x`; it is as wide as its text or `min_w`.
pub fn paint_hint(ui: &Ui, centre_x: f32, top: f32, min_w: f32, parts: &[String]) -> Rect {
    let tokens = Tokens::of(ui.ctx());
    let p = &tokens.p;
    let font = tokens.font(11.0, Weight::Regular, true);
    let mut job = egui::text::LayoutJob::default();
    for (n, part) in parts.iter().enumerate() {
        if n > 0 {
            job.append("  ·  ", 0.0, egui::TextFormat::simple(font.clone(), p.text_muted));
        }
        job.append(part, 0.0, egui::TextFormat::simple(font.clone(), p.text_secondary));
    }
    let galley = ui.painter().layout_job(job);
    let sparkle = 13.0 + 16.0;
    let w = (galley.size().x + sparkle + 40.0).max(min_w);
    let rect = Rect::from_min_size(pos2(centre_x - w / 2.0, top), vec2(w, 32.0));
    ui.painter().rect(rect, 16.0, p.bg_base, Stroke::new(1.0, p.border), StrokeKind::Inside);
    let x = rect.center().x - (galley.size().x + sparkle) / 2.0;
    crate::paint::sparkle(ui.painter(), pos2(x + 6.5, rect.center().y), 13.0, p.primary);
    ui.painter().galley(pos2(x + sparkle, rect.center().y - galley.size().y / 2.0), galley, p.text_secondary);
    rect
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_screen_covers_everything_and_one_holds_the_keys() {
        let screen = Screen::new("DP-1", Rect::from_min_size(pos2(1920.0, 0.0), vec2(2560.0, 1440.0)));
        let spec = layer_spec(&screen, true);
        assert_eq!((spec.layer, spec.zone, spec.place), (Layer::Overlay, -1, window::Place::Cover));
        assert_eq!((spec.keyboard, &spec.input), (Keyboard::Exclusive, &Input::Whole));
        assert_eq!(layer_spec(&screen, false).keyboard, Keyboard::None, "the screens without the mouse");
    }
}
