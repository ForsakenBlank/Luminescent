//! `FloatingPanel`: the frameless, always-on-top, see-through panel Notes, Timers, the Calculator and the other
//! tools live in. A header with the accent tick, a mono caps title, optional buttons and ✕; dragged by the
//! header, resized from the edges, an "EDIT" look, an opacity, and a geometry the module remembers.
//!
//! Each open panel is a window of its own, or a layer of the desktop where there is a layer-shell host (D83);
//! a layer can not be moved by the system, so the panel moves and resizes itself there. Where there are no
//! separate windows (tests, the widget gallery) it is an area inside the current window, drawn the same way.

use std::cell::Cell;

use egui::class::HasClasses;
use egui::viewport::ResizeDirection;
use egui::{
    Align, Area, Color32, Context, CornerRadius, CursorIcon, Id, Key, Layout, Order, Pos2, Rect, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2,
};
use lum_platform::desktop::{APP_ID, marker};

use crate::anim::{self, Ease, Kind, Motion, Style};
use crate::paint;
use crate::panel_places;
use crate::text::{Text, caps};
use crate::theme::{Role, Tokens, Tone};
use crate::widgets::button::IconButton;
use crate::window::{Input, Keyboard, Layer, LayerSpec, Screen};

/// A panel's layer where it is a layer of the desktop (D83): with the bars, under full-screen apps.
pub const LAYER: Layer = Layer::Top;

/// What a panel asks of the layer-shell host: a surface where its window would be (`rect`, desktop coordinates),
/// the mouse on all of it, and the keys once it is clicked, like a window.
pub fn layer_spec(screen: &Screen, rect: Rect) -> LayerSpec {
    LayerSpec::at(screen, rect, LAYER).keyboard(Keyboard::OnDemand).input(Input::Whole)
}

/// The same for a panel opened while the overlay is up: above it, whichever layer the overlay is on.
pub fn layer_spec_above(screen: &Screen, rect: Rect) -> LayerSpec {
    LayerSpec::at(screen, rect, Layer::Overlay).keyboard(Keyboard::OnDemand).input(Input::Whole)
}

/// A drag on a panel that is a layer: a layer surface can not be moved by the system, so the panel follows the
/// mouse itself and the host moves the surface by its margins.
#[derive(Debug, Clone, PartialEq)]
struct Hold {
    /// The panel when the drag started, in desktop coordinates.
    rect: Rect,
    /// The point under the mouse then, in desktop coordinates.
    from: Pos2,
    /// None moves the panel; an edge resizes it.
    edge: Option<ResizeDirection>,
    /// The screen it stays on until the drag ends: a layer surface can not span two, and a new one on the other
    /// screen would lose the mouse halfway through.
    screen: String,
    /// How far the mouse went since the button went down.
    travel: Vec2,
    /// The host sends the mouse's own movement (relative-pointer); from then on only that counts.
    relative: bool,
}

impl Hold {
    /// Adds a pass's mouse movement: `motion` from the relative pointer, `at` the mouse's place on the surface,
    /// whose corner is at `corner` on the desktop. False when there was nothing new.
    ///
    /// The relative movement is the one to trust. While a button is held, Sway keeps measuring the mouse from where
    /// the surface was when the button went down, other desktops from where it is now, and the panel can not tell
    /// which one it is talking to; added to the moved corner, Sway's numbers would carry the panel off twice as
    /// fast. The place on the surface is only used where the desktop has no relative pointer.
    fn step(&mut self, motion: Option<Vec2>, at: Option<Vec2>, corner: Pos2) -> bool {
        match (motion, at) {
            (Some(motion), _) => {
                self.travel += motion;
                self.relative = true;
            }
            (None, Some(at)) if !self.relative => self.travel = corner + at - self.from,
            _ => return false,
        }
        true
    }
}

/// The panel's rect with the mouse at `to` (desktop coordinates). It is worked out from where the drag started
/// rather than added up move by move, so a move the desktop applied a moment late does not leave the panel off.
fn held_to(hold: &Hold, to: Pos2, min: Vec2) -> Rect {
    let delta = to - hold.from;
    match hold.edge {
        None => hold.rect.translate(delta),
        Some(dir) => resized(hold.rect, dir, delta, min),
    }
}

/// Where a panel is and how big, in desktop coordinates. Modules save it in their settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Geometry {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Geometry {
    pub fn rect(&self) -> Rect {
        Rect::from_min_size(pos2(self.x, self.y), vec2(self.w, self.h))
    }

    pub fn from_rect(rect: Rect) -> Geometry {
        Geometry { x: rect.min.x, y: rect.min.y, w: rect.width(), h: rect.height() }
    }
}

/// What happened while the panel was drawn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PanelResponse {
    /// ✕ was clicked (the panel fades out and closes by itself).
    pub closed: bool,
    /// Esc was pressed while it had the keyboard.
    pub escape: bool,
    /// It was moved or resized; save its geometry.
    pub geometry_changed: bool,
    /// The back button left of the title was clicked.
    pub back: bool,
}

/// The edges a panel can be resized from, and the strip each one listens on.
const EDGES: [ResizeDirection; 8] = [
    ResizeDirection::West,
    ResizeDirection::East,
    ResizeDirection::North,
    ResizeDirection::South,
    ResizeDirection::NorthWest,
    ResizeDirection::NorthEast,
    ResizeDirection::SouthWest,
    ResizeDirection::SouthEast,
];

const EDGE: f32 = 7.0;

fn edge_rect(rect: Rect, dir: ResizeDirection) -> Rect {
    let (l, r, t, b) = (rect.min.x, rect.max.x, rect.min.y, rect.max.y);
    let span = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(pos2(x0, y0), pos2(x1, y1));
    match dir {
        ResizeDirection::West => span(l, t + EDGE, l + EDGE, b - EDGE),
        ResizeDirection::East => span(r - EDGE, t + EDGE, r, b - EDGE),
        ResizeDirection::North => span(l + EDGE, t, r - EDGE, t + EDGE),
        ResizeDirection::South => span(l + EDGE, b - EDGE, r - EDGE, b),
        ResizeDirection::NorthWest => span(l, t, l + EDGE, t + EDGE),
        ResizeDirection::NorthEast => span(r - EDGE, t, r, t + EDGE),
        ResizeDirection::SouthWest => span(l, b - EDGE, l + EDGE, b),
        ResizeDirection::SouthEast => span(r - EDGE, b - EDGE, r, b),
    }
}

fn edge_cursor(dir: ResizeDirection) -> CursorIcon {
    match dir {
        ResizeDirection::West | ResizeDirection::East => CursorIcon::ResizeHorizontal,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
    }
}

/// A drag of `delta` on an edge, applied to a rectangle that may not get smaller than `min`.
fn resized(rect: Rect, dir: ResizeDirection, delta: Vec2, min: Vec2) -> Rect {
    let mut r = rect;
    let (west, east, north, south) = match dir {
        ResizeDirection::West => (true, false, false, false),
        ResizeDirection::East => (false, true, false, false),
        ResizeDirection::North => (false, false, true, false),
        ResizeDirection::South => (false, false, false, true),
        ResizeDirection::NorthWest => (true, false, true, false),
        ResizeDirection::NorthEast => (false, true, true, false),
        ResizeDirection::SouthWest => (true, false, false, true),
        ResizeDirection::SouthEast => (false, true, false, true),
    };
    if west {
        r.min.x = (r.min.x + delta.x).min(r.max.x - min.x);
    }
    if east {
        r.max.x = (r.max.x + delta.x).max(r.min.x + min.x);
    }
    if north {
        r.min.y = (r.min.y + delta.y).min(r.max.y - min.y);
    }
    if south {
        r.max.y = (r.max.y + delta.y).max(r.min.y + min.y);
    }
    r
}

const NAMED: &str = "lum-named";
const BARE: &str = "lum-bare";

/// Whether the panel is drawn without its frame right now.
pub fn is_bare(ui: &Ui) -> bool {
    ui.stack().has_class(BARE)
}

/// Room for a page under a header that says its name already.
pub fn named_space() -> UiBuilder {
    UiBuilder::new().with_class(NAMED)
}

/// Whether what is drawn here sits under such a header, so a page leaves its own title out.
pub fn is_named(ui: &Ui) -> bool {
    ui.stack().has_class(NAMED)
}

#[derive(Debug, Clone)]
pub struct FloatingPanel {
    id: Id,
    /// Its name in `panel-places.json`.
    key: String,
    title: String,
    subtitle: String,
    pub geometry: Geometry,
    min_size: Vec2,
    /// How opaque the background is (Settings has a slider per tool).
    pub opacity: f32,
    /// Which kind of window it is for glass (`panels`, `notes`, `dialogs`).
    glass: &'static str,
    resizable: bool,
    /// Only movable and resizable in edit mode (sticky notes).
    drag_needs_edit: bool,
    pub edit_mode: bool,
    /// Take the keyboard when it opens. Panels opened from the overlay do; ones that pop up by themselves
    /// (a timer finishing) do not.
    activate_on_show: bool,
    header_height: f32,
    /// The tooltip of a back arrow left of the title, when the panel has one (Notes, inside a note).
    back: Option<String>,
    /// The colour and length of the line under the header's left end (the theme's accent and 40 px by default).
    accent: Option<(Color32, f32)>,
    /// Without its frame until the mouse is over it.
    bare: bool,
    /// Only ever its contents, and the mouse moves it by any part of them (a pinned screenshot).
    picture: bool,
    open: bool,
    closing: bool,
    /// Opened while the overlay was up, so it is a layer above it until the overlay goes.
    above: bool,
    /// Opened since the last frame: its fades start over.
    fresh: bool,
    /// How many times the border blinks, and when the blinking started (known on the first frame it is drawn).
    flash: Option<(u32, Cell<Option<f64>>)>,
    /// A drag or resize going on while it is a layer of the desktop.
    hold: Option<Hold>,
    /// The size it was made with, which a double-click on the header goes back to.
    default_size: Vec2,
    /// The desktop is moving or resizing the window (SUPER + drag, or a drag on the header that it took over).
    moving: bool,
    /// Where the desktop says the window ended up after a move, once it has answered.
    located: std::sync::Arc<std::sync::Mutex<Option<Rect>>>,
    /// Where it lines up with an edge, for the frame after the desktop said where it was let go.
    snap_to: Option<Rect>,
    /// The mouse was over the window last frame.
    mouse_in: bool,
    opened_at: Option<std::time::Instant>,
}

/// What a frame of the panel needs from outside its own state.
#[derive(Default)]
struct Drawn {
    close: bool,
    back: bool,
    escape: bool,
    drag: Option<Vec2>,
    drag_started: bool,
    resize: Option<(ResizeDirection, Vec2, bool)>,
    /// Where the mouse is from the panel's corner, when it moved this pass.
    pointer: Option<Vec2>,
    /// Where the held button went down, from the panel's corner.
    press: Option<Vec2>,
    /// How far the mouse itself moved this pass, when the layer host reports it.
    motion: Option<Vec2>,
    /// The header was double-clicked: back to the size it was made with.
    reset_size: bool,
    /// "Move to the other screen" from the header's menu: the screen's index.
    to_screen: Option<usize>,
}

impl FloatingPanel {
    pub fn new(key: &str, title: &str, geometry: Geometry) -> FloatingPanel {
        FloatingPanel {
            id: Id::unique(("lum-panel", key)),
            key: key.to_owned(),
            title: title.to_owned(),
            subtitle: String::new(),
            geometry,
            min_size: vec2(200.0, 120.0),
            opacity: 0.85,
            glass: "panels",
            resizable: true,
            drag_needs_edit: false,
            edit_mode: false,
            activate_on_show: true,
            header_height: 38.0,
            back: None,
            accent: None,
            bare: false,
            picture: false,
            open: false,
            closing: false,
            above: false,
            fresh: false,
            flash: None,
            hold: None,
            default_size: vec2(geometry.w, geometry.h),
            moving: false,
            located: Default::default(),
            snap_to: None,
            mouse_in: false,
            opened_at: None,
        }
    }

    /// The kind of window it is for glass (`crate::glass::PARTS`).
    pub fn glass(mut self, kind: &'static str) -> FloatingPanel {
        self.glass = kind;
        self
    }

    pub fn min_size(mut self, size: Vec2) -> FloatingPanel {
        self.min_size = size;
        self
    }

    pub fn resizable(mut self, resizable: bool) -> FloatingPanel {
        self.resizable = resizable;
        self
    }

    pub fn drag_needs_edit_mode(mut self, needs: bool) -> FloatingPanel {
        self.drag_needs_edit = needs;
        self
    }

    pub fn activate_on_show(mut self, activate: bool) -> FloatingPanel {
        self.activate_on_show = activate;
        self
    }

    /// Only its contents, moved with the mouse by any part of them.
    pub fn picture(mut self) -> FloatingPanel {
        self.picture = true;
        self.resizable = false;
        self
    }

    pub fn set_min_size(&mut self, size: Vec2) {
        self.min_size = size;
    }

    pub fn header_height(mut self, height: f32) -> FloatingPanel {
        self.header_height = height;
        self
    }

    /// Shows or hides the back arrow left of the title.
    pub fn set_back(&mut self, tooltip: Option<&str>) {
        self.back = tooltip.map(str::to_owned);
    }

    /// Colours the tick under the header (a note's own colour on its sticky).
    pub fn set_accent(&mut self, accent: Option<(Color32, f32)>) {
        self.accent = accent;
    }

    /// Only its contents, without header and background, while the mouse is somewhere else.
    pub fn set_bare(&mut self, bare: bool) {
        self.bare = bare;
    }

    pub fn id(&self) -> Id {
        self.id
    }

    /// The title, with an optional part after a slash ("NOTES / SHOPPING").
    pub fn set_title(&mut self, title: &str, subtitle: &str) {
        self.title = title.to_owned();
        self.subtitle = subtitle.to_owned();
    }

    /// Blinks the border `times` times to get attention (a timer ran out).
    pub fn flash(&mut self, times: u32) {
        self.flash = Some((times, Cell::new(None)));
    }

    /// `Some(on)` while the border is blinking, `None` once it has finished.
    fn flashing(&self, ctx: &Context) -> Option<bool> {
        const STEP: f64 = 0.25;
        let (times, started) = self.flash.as_ref()?;
        let now = ctx.input(|i| i.time);
        let start = started.get().unwrap_or_else(|| {
            started.set(Some(now));
            now
        });
        let n = ((now - start) / STEP).floor() as u32;
        if n >= times * 2 {
            return None;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(STEP - (now - start) % STEP));
        Some(n.is_multiple_of(2))
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self) {
        // one that was open already sat behind the overlay: asking for it again brings it up
        self.above = crate::window::panels_go_above();
        if !self.open || self.closing {
            self.open = true;
            self.closing = false;
            self.fresh = true;
        }
    }

    /// Fades out (when panel animations are on) and closes, like `fade_hide`.
    pub fn close(&mut self) {
        if self.open {
            self.closing = true;
        }
    }

    pub fn toggle(&mut self) {
        let behind = crate::window::panels_go_above() && !self.above;
        if self.open && !self.closing && !behind { self.close() } else { self.open() }
    }

    fn forget_fades(&self, ctx: &Context) {
        anim::forget(ctx, self.id.with("fade-in"));
        anim::forget(ctx, self.id.with("rise"));
        anim::forget(ctx, self.id.with("fade-out"));
    }

    pub fn can_resize(&self) -> bool {
        self.resizable && (self.edit_mode || !self.drag_needs_edit)
    }

    fn can_move(&self) -> bool {
        self.edit_mode || !self.drag_needs_edit
    }

    /// Draws the panel for this frame (nothing while it is closed).
    pub fn show(&mut self, ctx: &Context, body: impl FnOnce(&mut Ui)) -> PanelResponse {
        self.show_with(ctx, |_| {}, body)
    }

    /// Like [`FloatingPanel::show`], with extra buttons in the header, left of ✕.
    pub fn show_with(
        &mut self,
        ctx: &Context,
        header: impl FnOnce(&mut Ui),
        body: impl FnOnce(&mut Ui),
    ) -> PanelResponse {
        let mut response = PanelResponse::default();
        if !self.open {
            return response;
        }
        let fresh = std::mem::take(&mut self.fresh);
        if fresh {
            self.forget_fades(ctx);
            self.opened_at = Some(std::time::Instant::now());
            let rect = self.geometry.rect();
            let screens = crate::window::screens_in(ctx);
            let place = if self.picture {
                // it stays where it was taken
                rect
            } else {
                panel_places::opening(&self.key, rect, self.drag_needs_edit, &screens)
            };
            if place != rect {
                self.geometry = Geometry::from_rect(place);
                response.geometry_changed = true;
            }
        }
        let was_held = self.hold.is_some();
        let fade_out = if self.closing {
            anim::value_from(ctx, self.id.with("fade-out"), 1.0, 0.0, Kind::Panels, 140.0, Ease::In)
        } else {
            1.0
        };
        if self.closing && fade_out <= 0.0 {
            self.open = false;
            self.closing = false;
            self.forget_fades(ctx);
            return response;
        }
        let (drawn, layer) = if ctx.embed_viewports() {
            (self.show_embedded(ctx, fade_out, header, body), None)
        } else {
            self.show_window(ctx, fade_out, fresh, header, body)
        };
        let Some(mut drawn) = drawn else { return response };
        if panel_places::move_is_asked() && self.has_keyboard(ctx) && panel_places::take_move() {
            drawn.to_screen = self.next_screen(&crate::window::screens_in(ctx)).map(|(i, _)| i);
        }
        if let Some(rect) = self.after_menu(ctx, &drawn, layer.is_some()) {
            self.geometry = Geometry::from_rect(rect);
            response.geometry_changed = true;
        }
        response.escape = drawn.escape;
        response.back = drawn.back;
        if drawn.close {
            response.closed = true;
            self.close();
        }
        if ctx.embed_viewports() {
            let mut rect = self.geometry.rect();
            if let Some(delta) = drawn.drag {
                rect = rect.translate(delta);
            }
            if let Some((dir, delta, _)) = drawn.resize {
                rect = resized(rect, dir, delta, self.min_size);
            }
            if rect != self.geometry.rect() {
                self.geometry = Geometry::from_rect(rect);
                response.geometry_changed = true;
            }
        } else if let Some(screen) = layer {
            response.geometry_changed |= self.follow(ctx, &drawn, screen);
        } else {
            let viewport = self.viewport();
            if drawn.drag_started {
                ctx.send_viewport_cmd_to(viewport, ViewportCommand::StartDrag);
                self.moving = true;
            }
            if let Some((dir, _, true)) = drawn.resize {
                ctx.send_viewport_cmd_to(viewport, ViewportCommand::BeginResize(dir));
                self.moving = true;
            }
            if self.located_now(ctx, viewport) {
                response.geometry_changed = true;
            }
            // where the system really put it (Wayland does not say; there the placer in phase 3 knows)
            if let Some(outer) = ctx.input_for(viewport, |i| i.viewport().outer_rect)
                && Geometry::from_rect(outer) != self.geometry
                && outer.is_positive()
            {
                self.geometry = Geometry::from_rect(outer);
                response.geometry_changed = true;
            }
        }
        let rect = self.geometry.rect();
        panel_places::note_shown(ctx, self.id, rect, &self.window_title());
        if (response.geometry_changed || was_held) && self.hold.is_none() && !self.picture {
            panel_places::moved(&self.key, rect, &crate::window::screens_in(ctx));
        }
        response
    }

    fn has_keyboard(&self, ctx: &Context) -> bool {
        if ctx.embed_viewports() {
            return true;
        }
        ctx.input_for(self.viewport(), |i| i.viewport().focused.unwrap_or(i.focused))
    }

    /// The screen after the one it is on, with its index; `None` when there is only one.
    fn next_screen<'a>(&self, screens: &'a [Screen]) -> Option<(usize, &'a Screen)> {
        if screens.len() < 2 {
            return None;
        }
        let here = self.geometry.rect().center();
        let now = screens.iter().position(|s| s.rect.contains(here)).unwrap_or(0);
        let next = (now + 1) % screens.len();
        Some((next, &screens[next]))
    }

    /// The header's double-click and menu: a new place and size, when one of them was used. A window is told
    /// at once; a layer follows its geometry by itself.
    fn after_menu(&self, ctx: &Context, drawn: &Drawn, layer: bool) -> Option<Rect> {
        let rect = self.geometry.rect();
        let mut wanted = rect;
        if drawn.reset_size {
            wanted = Rect::from_min_size(rect.min, self.default_size.max(self.min_size));
        }
        if let Some(i) = drawn.to_screen {
            let screens = crate::window::screens_in(ctx);
            let from = screens.iter().find(|s| s.rect.contains(rect.center())).map(|s| s.rect);
            if let (Some(from), Some(to)) = (from, screens.get(i).map(|s| s.rect)) {
                // the same place on the other screen, kept inside it
                let at = to.min + (wanted.min - from.min);
                let at = pos2(
                    at.x.min(to.max.x - wanted.width()).max(to.min.x),
                    at.y.min(to.max.y - wanted.height()).max(to.min.y),
                );
                wanted = Rect::from_min_size(at, wanted.size());
            }
        }
        if wanted == rect {
            return None;
        }
        if !layer && !ctx.embed_viewports() {
            let viewport = self.viewport();
            ctx.send_viewport_cmd_to(viewport, ViewportCommand::InnerSize(wanted.size()));
            // the place follows on the next frame: the placer moves the window to the new geometry
            ctx.send_viewport_cmd_to(viewport, ViewportCommand::OuterPosition(wanted.min));
        }
        Some(wanted)
    }

    /// It is drawn as a layer of the desktop (or will be) rather than as a normal window.
    pub fn is_layer(&self) -> bool {
        self.above || !crate::window::panels_as_windows()
    }

    /// Whether a viewport is a window or a layer is settled when it opens, so each is a viewport of its own.
    fn viewport(&self) -> ViewportId {
        if self.above {
            ViewportId::from_hash_of((self.id, "above the overlay", crate::window::overlay_remade()))
        } else {
            ViewportId::from_hash_of(self.id)
        }
    }

    /// The window's title as the desktop sees it.
    fn window_title(&self) -> String {
        format!("Luminescent {}", self.title)
    }

    /// After the desktop moved or resized the window: asks it where the window is once the mouse is let go,
    /// and takes the answer when it comes. True when the geometry changed.
    fn located_now(&mut self, ctx: &Context, viewport: ViewportId) -> bool {
        if let Some(rect) = self.snap_to.take() {
            // a frame after its real place was taken over, so the placer sees a new wish and moves it
            self.geometry = Geometry::from_rect(rect);
            return true;
        }
        let answer = self.located.lock().ok().and_then(|mut l| l.take());
        if let Some(rect) = answer
            && Geometry::from_rect(rect) != self.geometry
        {
            let resized = (rect.size() - self.geometry.rect().size()).abs().max_elem() > 1.0;
            let free = resized || ctx.input_for(viewport, |i| i.modifiers.alt);
            if !free {
                let screens = crate::window::screens_in(ctx);
                self.snap_to =
                    Some(panel_places::snapped(ctx, self.id, rect, &screens)).filter(|r| *r != rect);
                if self.snap_to.is_some() {
                    ctx.request_repaint();
                }
            }
            self.geometry = Geometry::from_rect(rect);
            return true;
        }
        // SUPER + drag is the desktop's own: no event says it happened, but the mouse comes back over the window
        // when it ends. Not while it still opens (it may not have been put in its place yet), and not when two
        // windows have the same title, because the desktop is asked by title.
        let inside = ctx.input_for(viewport, |i| i.pointer.has_pointer());
        let settled = self.opened_at.is_some_and(|at| at.elapsed().as_secs_f32() > 1.5);
        if inside
            && !self.mouse_in
            && settled
            && !panel_places::title_is_shared(ctx, self.id, &self.window_title())
        {
            self.moving = true;
        }
        self.mouse_in = inside;
        let held = ctx.input_for(viewport, |i| i.pointer.any_down());
        if self.moving && !held {
            self.moving = false;
            let slot = self.located.clone();
            let ctx = ctx.clone();
            crate::window::placer(&ctx).locate(
                &self.window_title(),
                Box::new(move |(x, y, w, h)| {
                    if let Ok(mut slot) = slot.lock() {
                        *slot = Some(Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as f32, h as f32)));
                    }
                    ctx.request_repaint();
                }),
            );
        }
        false
    }

    /// Moves or resizes a panel that is a layer of the desktop with the mouse; true when it changed.
    fn follow(&mut self, ctx: &Context, drawn: &Drawn, screen: String) -> bool {
        let holding = drawn.drag.is_some() || drawn.resize.is_some();
        if !holding {
            self.hold = None;
            return false;
        }
        let corner = self.geometry.rect().min;
        match &mut self.hold {
            Some(hold) => {
                if !hold.step(drawn.motion, drawn.pointer, corner) {
                    return false;
                }
            }
            None => {
                let edge = drawn.resize.filter(|r| r.2).map(|r| r.0);
                let (true, Some(press)) = (drawn.drag_started || edge.is_some(), drawn.press) else {
                    return false;
                };
                // the surface has not moved yet, so the mouse's place on it is still exact
                let travel = drawn.pointer.map_or(Vec2::ZERO, |at| at - press);
                let rect = self.geometry.rect();
                self.hold =
                    Some(Hold { rect, from: rect.min + press, edge, screen, travel, relative: false });
            }
        }
        let Some(hold) = &self.hold else { return false };
        let mut rect = held_to(hold, hold.from + hold.travel, self.min_size);
        if hold.edge.is_none() && !ctx.input_for(self.viewport(), |i| i.modifiers.alt) {
            rect = panel_places::snapped(ctx, self.id, rect, &crate::window::screens_in(ctx));
        }
        if rect == self.geometry.rect() {
            return false;
        }
        self.geometry = Geometry::from_rect(rect);
        ctx.request_repaint();
        true
    }

    fn show_embedded(
        &mut self,
        ctx: &Context,
        fade_out: f32,
        header: impl FnOnce(&mut Ui),
        body: impl FnOnce(&mut Ui),
    ) -> Option<Drawn> {
        let geometry = self.geometry;
        let area = Area::new(self.id).order(Order::Foreground).fixed_pos(pos2(geometry.x, geometry.y)).show(
            ctx,
            |ui| {
                let rect = Rect::from_min_size(ui.cursor().min, vec2(geometry.w, geometry.h));
                ui.allocate_rect(rect, Sense::hover());
                self.draw(ui, rect, fade_out, header, body)
            },
        );
        Some(area.inner)
    }

    /// Draws it in a window, or a layer surface; gives back the screen when it is a layer.
    fn show_window(
        &mut self,
        ctx: &Context,
        fade_out: f32,
        fresh: bool,
        header: impl FnOnce(&mut Ui),
        body: impl FnOnce(&mut Ui),
    ) -> (Option<Drawn>, Option<String>) {
        let title = if self.activate_on_show {
            self.title.clone()
        } else {
            format!("{}{}", self.title, marker::NO_ACTIVATE)
        };
        let g = self.geometry;
        let builder = ViewportBuilder::default()
            .with_title(format!("Luminescent {title}"))
            .with_app_id(APP_ID)
            .with_decorations(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(self.activate_on_show)
            .with_position(pos2(g.x, g.y))
            .with_inner_size(vec2(g.w, g.h))
            .with_min_inner_size(self.min_size)
            .with_resizable(self.resizable);
        let mut drawn = None;
        let mut header = Some(header);
        let mut body = Some(body);
        let was_above = self.above;
        self.above &= crate::window::panels_go_above();
        let above = self.above;
        let fresh = fresh || was_above != above;
        if above {
            crate::window::note_panel_above(ctx);
        }
        let viewport = self.viewport();
        let mut layer = None;
        crate::window::layer_with(ctx, viewport, || {
            if crate::window::panels_as_windows() && !above {
                return None;
            }
            let screen = match &self.hold {
                Some(hold) => crate::window::screens().into_iter().find(|s| s.name == hold.screen),
                None => crate::window::layer_screen(g.rect().center()),
            }?;
            layer = Some(screen.name.clone());
            let spec =
                if above { layer_spec_above(&screen, g.rect()) } else { layer_spec(&screen, g.rect()) };
            Some(spec.blur(crate::glass::on(ctx, self.glass)))
        });
        ctx.show_viewport_immediate(viewport, builder, |ui, _class| {
            let rect = ui.max_rect();
            if let (Some(header), Some(body)) = (header.take(), body.take()) {
                drawn = Some(self.draw(ui, rect, fade_out, header, body));
            }
        });
        if layer.is_some() {
            if fresh && self.activate_on_show {
                crate::window::focus_layer(ctx, viewport);
            }
        } else {
            crate::window::shown(
                ctx,
                &format!("Luminescent {title}"),
                Some(pos2(g.x, g.y)),
                self.activate_on_show,
            );
        }
        (drawn, layer)
    }

    /// Where the mouse is, for a drag that may begin.
    fn mouse(&self, ui: &Ui, rect: Rect) -> Drawn {
        let moved = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::PointerMoved(_))));
        Drawn {
            pointer: ui.input(|i| i.pointer.latest_pos()).filter(|_| moved).map(|p| p - rect.min),
            press: ui.input(|i| i.pointer.press_origin()).map(|p| p - rect.min),
            motion: ui.input(|i| i.pointer.motion()),
            ..Drawn::default()
        }
    }

    fn draw(
        &self,
        ui: &mut Ui,
        rect: Rect,
        fade_out: f32,
        header: impl FnOnce(&mut Ui),
        body: impl FnOnce(&mut Ui),
    ) -> Drawn {
        let ctx = ui.ctx().clone();
        let tokens = Tokens::of(&ctx);
        let motion = Motion::of(&ctx);
        let fade_in =
            anim::value_from(&ctx, self.id.with("fade-in"), 0.0, 1.0, Kind::Panels, 160.0, Ease::Out);
        // with the Caelestia style it rises a few pixels into place while it fades in (a window can not move
        // smoothly on Wayland, so the panel moves inside its window)
        let rise = if motion.style == Style::Caelestia {
            anim::value_from(&ctx, self.id.with("rise"), 14.0, 0.0, Kind::Panels, 260.0, Ease::Move)
        } else {
            0.0
        };
        ui.multiply_opacity(fade_in * fade_out);
        let panel = Rect::from_min_max(rect.min + vec2(0.0, rise.max(0.0)), rect.max);
        let held = self.hold.is_some() || self.moving || self.edit_mode;
        if self.bare && !held && !ui.input(|i| i.pointer.hover_pos()).is_some_and(|at| rect.contains(at)) {
            let space = named_space().with_class(BARE).max_rect(panel).layout(Layout::top_down(Align::Min));
            body(&mut ui.new_child(space));
            return Drawn::default();
        }
        if self.picture {
            let drag = ui.interact(rect, self.id.with("drag"), Sense::click_and_drag());
            let mut drawn = self.mouse(ui, rect);
            drawn.drag = drag.dragged().then(|| drag.drag_delta());
            drawn.drag_started = drag.drag_started();
            body(&mut ui.new_child(named_space().max_rect(panel).layout(Layout::top_down(Align::Min))));
            drawn.escape =
                ui.input(|i| i.key_pressed(Key::Escape)) && ui.ctx().memory(|m| m.focused().is_none());
            return drawn;
        }
        let p = &tokens.p;
        let radius = tokens.r();
        let painter = ui.painter().clone();
        let opacity = crate::glass::alpha(&ctx, self.glass, self.opacity);
        paint::fill(&painter, panel, radius, &tokens, Role::BgBase, opacity);
        let border = if self.edit_mode { p.primary } else { p.border };
        let (border, border_width) =
            self.flashing(&ctx).map_or((border, 1.0), |on| (if on { p.primary } else { p.border }, 2.0));

        let header_rect = Rect::from_min_size(panel.min, vec2(panel.width(), self.header_height));
        let top = CornerRadius {
            nw: (radius - 1.0).max(0.0) as u8,
            ne: (radius - 1.0).max(0.0) as u8,
            sw: 0,
            se: 0,
        };
        painter.rect_filled(header_rect.shrink(0.5), top, p.bg_header);
        painter.hline(header_rect.x_range(), header_rect.max.y - 0.5, p.line());
        let (tick, tick_width) = self.accent.unwrap_or((p.primary, 40.0));
        painter.rect_filled(
            Rect::from_min_size(pos2(header_rect.min.x, header_rect.max.y - 1.0), vec2(tick_width, 1.0)),
            0.0,
            tick,
        );

        let mut drawn = self.mouse(ui, rect);
        // dragging by the header comes first, so the header's buttons (added after) sit on top of it
        if self.can_move() {
            let drag = ui.interact(header_rect, self.id.with("drag"), Sense::click_and_drag());
            if drag.dragged() {
                drawn.drag = Some(drag.drag_delta());
            }
            drawn.drag_started = drag.drag_started();
            drawn.reset_size = drag.double_clicked() && self.can_resize();
            let screens = crate::window::screens_in(ui.ctx());
            drag.context_menu(|ui| {
                if self.can_resize()
                    && crate::widgets::menu::item_with_hint(ui, "Reset the size", "Double-click").clicked()
                {
                    drawn.reset_size = true;
                }
                if let Some((next, screen)) = self.next_screen(&screens) {
                    let text = format!("Move to {}", screen.name);
                    if crate::widgets::menu::item(ui, &text).clicked() {
                        drawn.to_screen = Some(next);
                    }
                }
            });
        }
        let mut header_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_max(
                    header_rect.min + vec2(14.0, 0.0),
                    header_rect.max - vec2(6.0, 0.0),
                ))
                .layout(Layout::left_to_right(Align::Center)),
        );
        header_ui.spacing_mut().item_spacing.x = 8.0;
        if let Some(tip) = &self.back
            && header_ui
                .add(IconButton::new("←").size(24.0).font_px(13.0).ghost().tooltip(tip.clone()))
                .clicked()
        {
            drawn.back = true;
        }
        header_ui.add(caps(&self.title));
        if !self.subtitle.is_empty() {
            header_ui.add(
                Text::new(format!("/ {}", self.subtitle.to_uppercase())).px(10.0).mono().tone(Tone::Muted),
            );
        }
        header_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if ui.add(IconButton::close()).clicked() {
                drawn.close = true;
            }
            if self.edit_mode {
                ui.add(caps("● EDIT").px(10.5).spacing(0.12).tone(Tone::Accent));
            }
            header(ui);
        });

        let body_rect = Rect::from_min_max(pos2(panel.min.x, header_rect.max.y), panel.max);
        let mut body_ui =
            ui.new_child(named_space().max_rect(body_rect).layout(Layout::top_down(Align::Min)));
        body_ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
        body(&mut body_ui);
        // after the body: a footer or a bar as wide as the window covered it
        painter.rect_stroke(panel, radius, Stroke::new(border_width, border), StrokeKind::Inside);

        if self.can_resize() {
            for dir in EDGES {
                let r = edge_rect(panel, dir);
                let edge = ui.interact(r, self.id.with(("edge", dir as u8)), Sense::drag());
                if edge.hovered() || edge.dragged() {
                    ctx.set_cursor_icon(edge_cursor(dir));
                }
                if edge.drag_started() || edge.dragged() {
                    drawn.resize = Some((dir, edge.drag_delta(), edge.drag_started()));
                }
            }
        }
        drawn.escape = ui.input(|i| i.key_pressed(Key::Escape)) && ui.ctx().memory(|m| m.focused().is_none());
        drawn
    }
}

/// Where a panel of `size` opens on `screen`: the middle, as Settings → Overlay & Interface → Panels like Notes
/// open says by default.
pub fn centred_on(size: Vec2, screen: Rect) -> Pos2 {
    (screen.center() - size / 2.0).round()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_resize_without_going_under_the_minimum() {
        let r = Rect::from_min_size(pos2(100.0, 100.0), vec2(300.0, 200.0));
        let min = vec2(200.0, 120.0);
        assert_eq!(resized(r, ResizeDirection::East, vec2(50.0, 9.0), min).width(), 350.0);
        let shrunk = resized(r, ResizeDirection::NorthWest, vec2(250.0, 250.0), min);
        assert_eq!((shrunk.width(), shrunk.height()), (200.0, 120.0));
        assert_eq!(shrunk.max, r.max, "the opposite corner stays put");
    }

    #[test]
    fn a_panel_opened_over_the_overlay_is_above_it() {
        let screen = Screen::new("HDMI-A-1", Rect::from_min_size(pos2(1920.0, 0.0), vec2(1280.0, 1024.0)));
        let at = Rect::from_min_size(pos2(2000.0, 300.0), vec2(360.0, 260.0));
        // the overlay itself is on this layer over a full-screen app, and the later one of a layer is on top
        assert_eq!(layer_spec_above(&screen, at).layer, Layer::Overlay);
        assert_eq!(layer_spec_above(&screen, at).place, layer_spec(&screen, at).place);
    }

    #[test]
    fn a_panel_as_a_layer_takes_the_keys_when_clicked() {
        let screen = Screen::new("HDMI-A-1", Rect::from_min_size(pos2(1920.0, 0.0), vec2(1280.0, 1024.0)));
        let notes = Rect::from_min_size(pos2(2000.0, 300.0), vec2(360.0, 260.0));
        let spec = layer_spec(&screen, notes);
        assert_eq!((spec.layer, spec.zone, spec.keyboard), (Layer::Top, -1, Keyboard::OnDemand));
        assert_eq!(spec.input, Input::Whole);
        assert_eq!(
            spec.place,
            crate::window::Place::At(Rect::from_min_size(pos2(80.0, 300.0), vec2(360.0, 260.0)))
        );
    }

    #[test]
    fn a_held_panel_follows_the_mouse_from_where_the_drag_started() {
        let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(300.0, 200.0));
        let mut hold = Hold {
            rect,
            from: pos2(150.0, 110.0),
            edge: None,
            screen: "DP-1".into(),
            travel: Vec2::ZERO,
            relative: false,
        };
        let min = vec2(200.0, 120.0);
        assert_eq!(held_to(&hold, pos2(170.0, 140.0), min), rect.translate(vec2(20.0, 30.0)));
        // the same mouse position gives the same place however many moves came before it
        assert_eq!(held_to(&hold, pos2(150.0, 110.0), min), rect);
        hold.edge = Some(ResizeDirection::West);
        let wider = held_to(&hold, pos2(130.0, 110.0), min);
        assert_eq!((wider.min.x, wider.max), (80.0, rect.max), "the left edge follows, the right stays");
        assert_eq!(held_to(&hold, pos2(400.0, 110.0), min).width(), 200.0, "never under the minimum");
    }

    #[test]
    fn a_held_panel_counts_the_mouse_movement_rather_than_its_place_on_the_moving_surface() {
        let rect = Rect::from_min_size(pos2(100.0, 100.0), vec2(300.0, 200.0));
        let mut hold = Hold {
            rect,
            from: pos2(150.0, 110.0),
            edge: None,
            screen: "DP-1".into(),
            travel: Vec2::ZERO,
            relative: false,
        };
        // Sway: the mouse 20 points right, its place still measured from where the surface was at the press
        assert!(hold.step(Some(vec2(20.0, 0.0)), Some(vec2(70.0, 10.0)), pos2(100.0, 100.0)));
        assert!(hold.step(Some(vec2(20.0, 0.0)), Some(vec2(90.0, 10.0)), pos2(120.0, 100.0)));
        assert_eq!(hold.from + hold.travel, pos2(190.0, 110.0), "40 points, not 20 + 40");
        assert!(
            !hold.step(None, Some(vec2(90.0, 10.0)), pos2(140.0, 100.0)),
            "once relative, places are ignored"
        );
        assert!(!hold.step(None, None, pos2(140.0, 100.0)));

        // a desktop without the relative pointer: the place on the surface where it is now
        let mut hold = Hold { travel: Vec2::ZERO, relative: false, ..hold };
        assert!(hold.step(None, Some(vec2(50.0, 10.0)), pos2(130.0, 100.0)));
        assert_eq!(hold.from + hold.travel, pos2(180.0, 110.0));
    }

    #[test]
    fn opens_fades_and_closes_in_a_window_without_viewports() {
        let ctx = Context::default();
        crate::setup(&ctx, Tokens::dark());
        let mut panel =
            FloatingPanel::new("notes", "Notes", Geometry { x: 40.0, y: 40.0, w: 360.0, h: 260.0 });
        let frame = |panel: &mut FloatingPanel, t: f64| {
            let input = egui::RawInput {
                time: Some(t),
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
                ..Default::default()
            };
            let mut seen = PanelResponse::default();
            let _ = crate::headless_pass(&ctx, input, |ui| {
                seen = panel.show(ui.ctx(), |ui| {
                    ui.label("hello");
                })
            });
            seen
        };
        assert_eq!(frame(&mut panel, 0.0), PanelResponse::default(), "closed: nothing drawn");
        panel.open();
        frame(&mut panel, 0.1);
        assert!(anim::is_moving(&ctx, panel.id().with("fade-in")));
        frame(&mut panel, 1.0);
        assert!(!anim::is_moving(&ctx, panel.id().with("fade-in")));
        panel.close();
        frame(&mut panel, 1.05);
        assert!(panel.is_open(), "still fading out");
        frame(&mut panel, 2.0);
        assert!(!panel.is_open());
    }
}
