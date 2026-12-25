//! Our windows and the desktop: the placer that puts them where they should be (a Wayland window can not
//! place itself), and the screens they cover.

use egui::{Context, Id, Rect, pos2, vec2};
use lum_platform::capture::Capture;
use lum_platform::desktop;
use lum_platform::window::{Placement, WindowPlacer};
use std::sync::Arc;

fn placer_id() -> Id {
    Id::unique("lum-window-placer")
}

/// Hands the app's placer to every window drawn with this context.
pub fn install_placer(ctx: &Context, placer: Arc<dyn WindowPlacer>) {
    ctx.data_mut(|d| d.insert_temp(placer_id(), placer));
}

pub fn placer(ctx: &Context) -> Arc<dyn WindowPlacer> {
    ctx.data(|d| d.get_temp::<Arc<dyn WindowPlacer>>(placer_id())).unwrap_or_else(lum_platform::window::none)
}

fn capture_id() -> Id {
    Id::unique("lum-screen-capture")
}

/// Hands the tools that freeze the screen something else to take screenshots with (tests use a fake).
pub fn install_capture(ctx: &Context, capture: Arc<dyn Capture>) {
    ctx.data_mut(|d| d.insert_temp(capture_id(), capture));
}

/// What takes the screenshots: the system's own unless something else was installed.
pub fn capture(ctx: &Context) -> Arc<dyn Capture> {
    ctx.data(|d| d.get_temp::<Arc<dyn Capture>>(capture_id())).unwrap_or_else(lum_platform::capture::system)
}

/// The number of the pass under way, the same one for everything drawn in it. egui counts passes per window, and
/// the overlay is a window of its own: a module that drew its page there and then compared `cumulative_pass_nr`
/// with the main window's believed its page was gone, and back again, in every single frame. Performance switched
/// its sampler on and off with it, hundreds of times a second.
pub fn root_pass(ctx: &Context) -> u64 {
    ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT)
}

/// Tells the placer a window was drawn this frame at `at` (desktop coordinates; None when a rule places it).
pub fn shown(ctx: &Context, title: &str, at: Option<egui::Pos2>, focus: bool) {
    let at = at.map(|p| (p.x.round() as i32, p.y.round() as i32));
    placer(ctx).shown(&Placement { title, at, focus });
}

/// Says whether a window of ours lets clicks through, for its `ViewportBuilder::with_mouse_passthrough`, and asks
/// for one more frame when that changed. Wayland applies an input region on the window's next commit, and eframe
/// hands the change to winit only after the window's frame was drawn, so without that frame a doodle canvas kept
/// catching clicks after drawing ended (D26, fix track F2). `key` names the window, the same one each frame.
pub fn click_through(ctx: &Context, key: impl std::hash::Hash + std::fmt::Debug, through: bool) -> bool {
    let id = Id::unique(("lum-click-through", key));
    let before = ctx.data_mut(|d| {
        let before = d.get_temp::<bool>(id);
        d.insert_temp(id, through);
        before
    });
    if before.is_some_and(|b| b != through) {
        ctx.request_repaint();
    }
    through
}

/// Which layer of the desktop a layer surface goes in (wlr-layer-shell). Bars and docks usually sit in `Top` too;
/// `Overlay` is above everything, full-screen apps included.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    Top,
    Overlay,
}

/// When a layer surface gets the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Keyboard {
    /// Never: dims, the HUD, cards, and anything that is click-through.
    None,
    /// When it is clicked, like a window (a note to type into, the doodle's text tool).
    OnDemand,
    /// All the keys while it shows (the open overlay, the frozen-screen pickers). Never while click-through:
    /// Hyprland has been seen to send the pointer to an exclusive-keyboard surface even with an empty input
    /// region (hyprwm/Hyprland discussion 14136).
    Exclusive,
}

/// Where a layer surface takes the mouse.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Nowhere: every click goes to what is below.
    Through,
    /// Everywhere on it.
    Whole,
    /// Only in these rects, in the surface's own points.
    Rects(Vec<Rect>),
}

/// How a layer surface sits on its screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Place {
    /// The whole screen (less the bars' room when the exclusive zone is 0).
    Cover,
    /// This rect, in points from the screen's top-left corner.
    At(Rect),
}

/// What a viewport asks of the layer-shell host, when the desktop has one: drawn as a layer surface of the desktop
/// instead of a window, so window binds (SUPER + drag) can not move it and its input region applies at once
/// (decision D83). Where there is no host the viewport is a window as before, and this is ignored.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerSpec {
    /// The screen's name (`Screen::name`, the output's name on Wayland).
    pub screen: String,
    pub layer: Layer,
    /// 0 leaves the room bars reserve; -1 covers them too.
    pub zone: i32,
    pub keyboard: Keyboard,
    pub input: Input,
    pub place: Place,
    /// Blur what is behind it, where the desktop can (a Hyprland layer rule matches these by namespace).
    pub blur: bool,
    /// Still there but see-through and out of the way, while one of our file dialogs is open below it.
    pub aside: bool,
    /// The part of the surface the desktop's bars leave free, when it is spread under them: clicks beside it are
    /// the bars' own, and menus and questions stay inside it.
    pub room: Option<Rect>,
}

impl LayerSpec {
    /// A surface over the whole of `screen`, click-through and without the keyboard until told otherwise.
    pub fn cover(screen: &Screen, layer: Layer, zone: i32) -> LayerSpec {
        LayerSpec {
            screen: screen.name.clone(),
            layer,
            zone,
            keyboard: Keyboard::None,
            input: Input::Through,
            place: Place::Cover,
            blur: false,
            aside: false,
            room: None,
        }
    }

    /// The surface of something drawn across a whole screen: the overlay, a dim, a canvas. `over`: above
    /// everything, bars included, which it always is where a full-screen window is (those are above the top
    /// layer and have no bars).
    ///
    /// It has the size of the monitor either way. A surface that leaves the bars their room is cut off exactly
    /// where they end, and Caelestia's border ends in a pixel you can half see through: that pixel was never
    /// dimmed and showed as a bright line. What is drawn keeps to [`Edge::of`] instead.
    pub fn spread(screen: &Screen, over: bool) -> LayerSpec {
        if over || fullscreen_on(&screen.name) {
            return LayerSpec::cover(screen, Layer::Overlay, -1);
        }
        let room = screen.work.translate(-screen.rect.min.to_vec2());
        let bars = screen.work != screen.rect;
        LayerSpec { room: bars.then_some(room), ..LayerSpec::cover(screen, Layer::Top, -1) }
    }

    /// A surface at `rect` (desktop coordinates) on `screen`, placed from the screen's corner whatever the bars
    /// reserve, as a window there would be.
    pub fn at(screen: &Screen, rect: Rect, layer: Layer) -> LayerSpec {
        LayerSpec {
            place: Place::At(rect.translate(-screen.rect.min.to_vec2())),
            zone: -1,
            ..LayerSpec::cover(screen, layer, -1)
        }
    }

    pub fn keyboard(mut self, keyboard: Keyboard) -> LayerSpec {
        self.keyboard = keyboard;
        self
    }

    pub fn input(mut self, input: Input) -> LayerSpec {
        self.input = match (input, self.room) {
            (Input::Whole, Some(room)) => Input::Rects(vec![room]),
            (input, _) => input,
        };
        self
    }

    pub fn blur(mut self, blur: bool) -> LayerSpec {
        self.blur = blur;
        self
    }
}

/// Where something drawn across a whole screen meets the desktop's bars, in the coordinates it is drawn in.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    /// The part of the screen the bars leave free (all of it when they are covered).
    pub free: Rect,
    /// How round the border's inner corners are (Caelestia's `border.rounding`), 0 for square.
    pub round: f32,
    /// How far a dim reaches under the border: the border's last pixels are soft, and whatever is behind them
    /// shows through.
    pub overlap: f32,
}

/// Caelestia's screen border as the settings and its shell.json say: its rounding while the dim is to fit it, and
/// how far the dim goes under it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Border {
    pub round: f32,
    pub overlap: f32,
}

static BORDER_ROUND: std::sync::RwLock<Option<f32>> = std::sync::RwLock::new(None);
static BORDER_FIT: std::sync::RwLock<Option<f32>> = std::sync::RwLock::new(None);

/// How round the inner corners of Caelestia's border are, read from its shell.json off the UI thread. `None` when
/// Caelestia is not set up.
pub fn set_border_round(round: Option<f32>) {
    if let Ok(mut r) = BORDER_ROUND.write() {
        *r = round.map(|r| r.max(0.0));
    }
}

pub fn border_round() -> Option<f32> {
    BORDER_ROUND.read().ok().and_then(|r| *r)
}

/// `ui.fit_caelestia_edge` with `ui.edge_overlap`: `None` when the dim is not to follow the border.
pub fn set_border_fit(overlap: Option<f32>) {
    if let Ok(mut o) = BORDER_FIT.write() {
        *o = overlap.map(|o| o.clamp(0.0, 6.0));
    }
}

pub fn border() -> Option<Border> {
    let round = BORDER_ROUND.read().ok().and_then(|r| *r)?;
    let overlap = BORDER_FIT.read().ok().and_then(|o| *o)?;
    Some(Border { round, overlap })
}

impl Edge {
    /// The edge on `screen`, measured from its top-left corner. `over`: the bars are covered.
    pub fn of(screen: &Screen, over: bool) -> Edge {
        if over || fullscreen_on(&screen.name) {
            return Edge::whole(Rect::from_min_size(egui::Pos2::ZERO, screen.rect.size()));
        }
        let free = screen.work.translate(-screen.rect.min.to_vec2());
        // other bars have hard edges, and a dim on top of them would show
        let border = border().unwrap_or(Border { round: 0.0, overlap: 0.0 });
        Edge { free, round: border.round, overlap: border.overlap }
    }

    /// No bars at all: the whole of `rect`.
    pub fn whole(rect: Rect) -> Edge {
        Edge { free: rect, round: 0.0, overlap: 0.0 }
    }

    pub fn translate(self, by: egui::Vec2) -> Edge {
        Edge { free: self.free.translate(by), ..self }
    }

    /// What may be painted at all.
    pub fn reach(&self) -> Rect {
        self.free.expand(self.overlap)
    }

    /// The rounded shape a fill or picture is cut to, or `None` for straight edges.
    pub fn rounded(&self) -> Option<(Rect, f32)> {
        (self.round > 0.5).then(|| (self.reach(), self.round + self.overlap))
    }

    /// Fills the free part.
    pub fn fill(&self, painter: &egui::Painter, colour: egui::Color32) {
        let painter = painter.with_clip_rect(painter.clip_rect().intersect(self.reach()));
        match self.rounded() {
            Some((rect, round)) => painter.rect_filled(rect, round, colour),
            // past the edge and cut off there: egui feathers a fill's outermost pixel, which left a half-dimmed
            // line of wallpaper next to the bars
            None => painter.rect_filled(self.reach().expand(2.0), 0.0, colour),
        };
    }
}

/// The screens that show a full-screen window now.
static FULLSCREEN: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

pub fn set_fullscreen(screens: Vec<String>) {
    if let Ok(mut list) = FULLSCREEN.write() {
        *list = screens;
    }
}

pub fn fullscreen_on(screen: &str) -> bool {
    FULLSCREEN.read().is_ok_and(|list| list.iter().any(|s| s == screen))
}

/// The overlay is open as layers of the desktop, which are above every window. A tool panel opened now has to be
/// a layer above it, or it opens where nobody can reach it.
static OVERLAY_UP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_overlay_up(up: bool) {
    OVERLAY_UP.store(up, std::sync::atomic::Ordering::Relaxed);
}

/// How often the overlay was opened, and how often its surfaces were made again while it was open.
static OVERLAY_OPENS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static OVERLAY_REMADE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The overlay's surfaces are new. Within a layer the newest is on top, so what has to stay in front of the
/// overlay and was there before it is made again: `opened` for an open, or a new surface while it is up.
pub fn overlay_is_new(opened: bool) {
    let count = if opened { &OVERLAY_OPENS } else { &OVERLAY_REMADE };
    count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Changes when the overlay's surfaces were made again while it was open (for what was opened above it).
pub fn overlay_remade() -> u64 {
    OVERLAY_REMADE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Changes with every new overlay surface, an open included (for what is always above it).
pub fn overlay_made() -> (u64, u64) {
    (OVERLAY_OPENS.load(std::sync::atomic::Ordering::Relaxed), overlay_remade())
}

pub fn overlay_up() -> bool {
    OVERLAY_UP.load(std::sync::atomic::Ordering::Relaxed)
}

/// `ui.apps_over_overlay`, for our own tool panels.
static PANELS_ABOVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_panels_above_overlay(on: bool) {
    PANELS_ABOVE.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// A tool panel opened now has to go above the overlay.
pub fn panels_go_above() -> bool {
    overlay_up() && PANELS_ABOVE.load(std::sync::atomic::Ordering::Relaxed)
}

fn above_id() -> Id {
    Id::unique("lum-panel-above-overlay")
}

/// A panel is drawn above the overlay in this pass, so the overlay must not keep all the keys to itself.
pub fn note_panel_above(ctx: &Context) {
    let pass = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
    let before = ctx.data_mut(|d| {
        let before = d.get_temp::<u64>(above_id());
        d.insert_temp(above_id(), pass);
        before
    });
    if before.is_none_or(|b| b + 1 < pass) {
        // the overlay was drawn first in this pass and does not know yet
        ctx.request_repaint();
    }
}

/// Whether [`note_panel_above`] was called in this pass or the one before.
pub fn panel_above(ctx: &Context) -> bool {
    let pass = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
    ctx.data(|d| d.get_temp::<u64>(above_id())).is_some_and(|at| at + 1 >= pass)
}

fn layers_id() -> Id {
    Id::unique("lum-layer-host")
}

fn claims_id() -> Id {
    Id::unique("lum-layer-claims")
}

/// What one viewport was told: drawn as a layer or not, the last root pass it asked in, and what it asked for.
#[derive(Debug, Clone)]
struct Claim {
    layered: bool,
    pass: u64,
    spec: Option<LayerSpec>,
}

#[derive(Debug, Clone, Default)]
struct Claims(std::collections::HashMap<egui::ViewportId, Claim>);

/// Says whether a layer-shell host is there to draw the viewports that ask (the shell sets it when it makes or
/// drops the host). Turning it off forgets every claim, so open windows go back to being windows at once.
pub fn install_layers(ctx: &Context, on: bool) {
    ctx.data_mut(|d| {
        d.insert_temp(layers_id(), on);
        if !on {
            d.remove::<Claims>(claims_id());
        }
    });
}

pub fn layers_on(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(layers_id())).unwrap_or(false)
}

/// Asks for the viewport `id` to be drawn as a layer surface this pass; call it just before
/// `show_viewport_immediate`, every pass it shows. True when the host will draw it, and then window rules, the
/// placer and mouse passthrough do not apply to it.
///
/// The answer stays the same for as long as the viewport keeps showing, so turning the host on takes effect the
/// next time a window opens: eframe would otherwise keep a window it made for it on screen, frozen.
pub fn layer(ctx: &Context, id: egui::ViewportId, spec: LayerSpec) -> bool {
    layer_with(ctx, id, || Some(spec))
}

/// [`layer`] for a kind whose spec costs something to work out (looking the screens up): `spec` is only called
/// when the viewport is to be a layer, and None makes it a window for the rest of its life.
pub fn layer_with(ctx: &Context, id: egui::ViewportId, spec: impl FnOnce() -> Option<LayerSpec>) -> bool {
    let pass = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
    let on = layers_on(ctx);
    let latched = ctx.data_mut(|d| {
        let claims = d.get_temp_mut_or_default::<Claims>(claims_id());
        // a viewport that missed a pass was closed; egui forgets it too
        claims.0.retain(|_, c| c.pass + 1 >= pass);
        claims.0.get(&id).map(|c| c.layered)
    });
    let mut spec = if latched.unwrap_or(on) { spec() } else { None };
    if let Some(spec) = &mut spec
        && spec.input != Input::Through
        && lum_platform::dialogs::any_open()
    {
        spec.aside = true;
        spec.keyboard = Keyboard::None;
        spec.input = Input::Through;
    }
    let layered = spec.is_some();
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Claims>(claims_id()).0.insert(id, Claim { layered, pass, spec });
    });
    layered
}

/// The screen a small layer surface at `at` (desktop coordinates) goes on: the one it is on, or the first.
pub fn layer_screen(at: egui::Pos2) -> Option<Screen> {
    let screens = screens();
    let i = screens.iter().position(|s| s.rect.contains(at)).or((!screens.is_empty()).then_some(0))?;
    screens.into_iter().nth(i)
}

/// What the viewport `id` asked for this pass, if it is to be a layer surface (for the host).
pub fn layer_request(ctx: &Context, id: egui::ViewportId) -> Option<LayerSpec> {
    let pass = ctx.cumulative_pass_nr_for(egui::ViewportId::ROOT);
    ctx.data(|d| {
        let claims = d.get_temp::<Claims>(claims_id())?;
        let claim = claims.0.get(&id)?;
        if claim.pass == pass { claim.spec.clone() } else { None }
    })
}

fn focus_id() -> Id {
    Id::unique("lum-layer-focus")
}

/// Asks the host to give the keyboard to the layer surface of viewport `id`, as `ViewportCommand::Focus` does for
/// a window. A command will not do: egui hands the commands of every immediate viewport to the root pass, which
/// eframe answers, and eframe knows nothing of the host's surfaces.
pub fn focus_layer(ctx: &Context, id: egui::ViewportId) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Vec<egui::ViewportId>>(focus_id()).push(id));
}

/// The layers that asked for the keyboard since the last call (for the host, once a pass).
pub fn take_layer_focus(ctx: &Context) -> Vec<egui::ViewportId> {
    ctx.data_mut(|d| d.remove_temp::<Vec<egui::ViewportId>>(focus_id())).unwrap_or_default()
}

/// One screen, in desktop coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    pub name: String,
    pub rect: Rect,
    /// The part bars and docks leave free (Noctalia, Waybar, the taskbar stay above the overlay).
    pub work: Rect,
    /// Real pixels per layout pixel (1.5 on a monitor scaled to 150 %).
    pub scale: f32,
}

impl Screen {
    pub fn new(name: impl Into<String>, rect: Rect) -> Screen {
        Screen { name: name.into(), rect, work: rect, scale: 1.0 }
    }

    pub fn with_scale(mut self, scale: f32) -> Screen {
        self.scale = scale;
        self
    }

    /// The screen as the platform layer describes a monitor (what screenshots are taken of).
    pub fn monitor(&self) -> desktop::Monitor {
        desktop::Monitor {
            name: self.name.clone(),
            x: self.rect.min.x.round() as i32,
            y: self.rect.min.y.round() as i32,
            width: self.rect.width().round() as u32,
            height: self.rect.height().round() as u32,
            scale: self.scale,
            primary: false,
            top_inset: (self.work.min.y - self.rect.min.y).max(0.0) as u32,
            bottom_inset: (self.rect.max.y - self.work.max.y).max(0.0) as u32,
            left_inset: (self.work.min.x - self.rect.min.x).max(0.0) as u32,
            right_inset: (self.rect.max.x - self.work.max.x).max(0.0) as u32,
        }
    }

    /// How much the bars take at the top and the bottom.
    pub fn insets(&self) -> (f32, f32) {
        ((self.work.min.y - self.rect.min.y).max(0.0), (self.rect.max.y - self.work.max.y).max(0.0))
    }
}

/// A mouse button press as the system numbers it (Linux input codes: 0x110 is the left button, Hyprland's
/// `mouse:272`), with whether SUPER was held. egui knows five buttons and folds the side buttons together, so
/// the keybind recorder reads these instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawButton {
    pub code: u32,
    pub logo: bool,
}

static RAW_BUTTONS: std::sync::Mutex<Vec<RawButton>> = std::sync::Mutex::new(Vec::new());

/// The layer host and the windows note every button press here.
pub fn note_raw_button(code: u32, logo: bool) {
    if let Ok(mut list) = RAW_BUTTONS.lock() {
        // nobody reads them unless a recorder is open: keep only the last few
        if list.len() >= 8 {
            list.remove(0);
        }
        list.push(RawButton { code, logo });
    }
}

/// The presses noted since the last call.
pub fn take_raw_buttons() -> Vec<RawButton> {
    RAW_BUTTONS.lock().map(|mut l| std::mem::take(&mut *l)).unwrap_or_default()
}

/// SUPER is held, as the layer surfaces and as the windows heard it: only the one with the keyboard knows.
static LOGO_LAYER: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LOGO_WINDOW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn note_logo_on_layer(held: bool) {
    LOGO_LAYER.store(held, std::sync::atomic::Ordering::Relaxed);
}

pub fn note_logo_on_window(held: bool) {
    LOGO_WINDOW.store(held, std::sync::atomic::Ordering::Relaxed);
}

/// Whether SUPER is held. egui's modifiers have no place for it on Linux.
pub fn logo_held() -> bool {
    let on = std::sync::atomic::Ordering::Relaxed;
    LOGO_LAYER.load(on) || LOGO_WINDOW.load(on)
}

/// `ui.panels_as_windows`: tool panels are normal windows even where there is a layer-shell host, so the
/// desktop moves them (SUPER + drag works, and they cross to another monitor). A layer surface belongs to one
/// output and has to be moved by the app a frame behind the mouse.
static PANELS_AS_WINDOWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_panels_as_windows(on: bool) {
    PANELS_AS_WINDOWS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn panels_as_windows() -> bool {
    PANELS_AS_WINDOWS.load(std::sync::atomic::Ordering::Relaxed)
}

/// `ui.clear_of_side_bars`: the overlay lays its pages out next to a bar on the left or right, not under it.
static CLEAR_OF_SIDE_BARS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn set_clear_of_side_bars(on: bool) {
    CLEAR_OF_SIDE_BARS.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn clear_of_side_bars() -> bool {
    CLEAR_OF_SIDE_BARS.load(std::sync::atomic::Ordering::Relaxed)
}

/// The screens as they are now, when they are not the ones in `had` any more: a monitor was plugged in or out, or
/// moved. `None` while nothing changed or the screens are not known.
pub fn other_screens(had: &[Screen]) -> Option<Vec<Screen>> {
    let now = screens();
    let same = now.len() == had.len()
        && now.iter().all(|n| had.iter().any(|h| h.name == n.name && h.rect == n.rect));
    (!now.is_empty() && !same).then_some(now)
}

/// The screens the layer-shell host sees, for desktops nothing else lists them on (Sway, river, KDE).
static HOST_SCREENS: std::sync::RwLock<Vec<Screen>> = std::sync::RwLock::new(Vec::new());

/// What the layer-shell host knows of the screens (it sets this as screens come and go, and empties it when it
/// stops). Hyprland's own list wins where there is one, because it knows what the bars reserve.
pub fn set_host_screens(list: Vec<Screen>) {
    if let Ok(mut screens) = HOST_SCREENS.write() {
        *screens = list;
    }
    // an output came or went: what the bars reserve may have changed with it
    refresh_screens_soon();
}

/// What the system listed last (Hyprland's monitors). Asking means a round trip over Hyprland's socket, which
/// the UI thread must never wait for: panels looked their screen up on every frame of a drag, so each mouse move
/// waited on the compositor that was busy moving the surface. The list is filled once and then refreshed off the
/// UI thread when monitors come and go or the config is reloaded.
static SYSTEM_SCREENS: std::sync::RwLock<Option<Vec<Screen>>> = std::sync::RwLock::new(None);

/// How many times the system was asked for its screens (tests read it).
pub static SCREEN_QUERIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Every screen, the primary one first. Empty when the system can not say. Reads the cache: only the very first
/// call, before anything filled it, asks the system.
pub fn screens() -> Vec<Screen> {
    let cached = SYSTEM_SCREENS.read().ok().and_then(|s| s.clone());
    let listed = match cached {
        Some(list) => list,
        None => refresh_screens(),
    };
    if listed.is_empty() { HOST_SCREENS.read().map(|s| s.clone()).unwrap_or_default() } else { listed }
}

/// Asks the system for its screens now and keeps the answer. Blocks on the compositor: call it off the UI
/// thread (see [`refresh_screens_soon`]), or once at the start.
pub fn refresh_screens() -> Vec<Screen> {
    let list = query_screens();
    if let Ok(mut cache) = SYSTEM_SCREENS.write() {
        *cache = Some(list.clone());
    }
    list
}

/// [`refresh_screens`] on a thread of its own.
pub fn refresh_screens_soon() {
    refresh_screens_after(std::time::Duration::ZERO, || {});
}

/// [`refresh_screens_soon`] after `wait` (a bar that just came has not taken its room yet), calling `changed` when
/// the list is different now.
pub fn refresh_screens_after(wait: std::time::Duration, changed: impl FnOnce() + Send + 'static) {
    let spawned = std::thread::Builder::new().name("lum-screens".into()).spawn(move || {
        std::thread::sleep(wait);
        let before = SYSTEM_SCREENS.read().ok().and_then(|s| s.clone());
        if before.as_ref() != Some(&refresh_screens()) {
            changed();
        }
    });
    if let Err(e) = spawned {
        tracing::warn!("could not ask for the screens: {e}");
    }
}

/// What the bars leave free on this screen as the system said last, `None` when it does not list it like that.
pub fn work_now(screen: &Screen) -> Option<Rect> {
    let list = SYSTEM_SCREENS.read().ok()?;
    list.as_ref()?.iter().find(|s| s.name == screen.name && s.rect == screen.rect).map(|s| s.work)
}

fn query_screens() -> Vec<Screen> {
    SCREEN_QUERIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    desktop::monitors()
        .into_iter()
        .map(|m| {
            let rect =
                Rect::from_min_size(pos2(m.x as f32, m.y as f32), vec2(m.width as f32, m.height as f32));
            let mut work = rect;
            work.min.y += m.top_inset as f32;
            work.max.y -= m.bottom_inset as f32;
            work.min.x += m.left_inset as f32;
            work.max.x -= m.right_inset as f32;
            Screen { name: m.name, rect, work: if work.is_positive() { work } else { rect }, scale: m.scale }
        })
        .collect()
}

fn screens_id() -> Id {
    Id::unique("lum-test-screens")
}

/// Pretends these are the screens (tests: two monitors with different scales inside one window).
pub fn install_screens(ctx: &Context, screens: Vec<Screen>) {
    ctx.data_mut(|d| d.insert_temp(screens_id(), Arc::new(screens)));
}

/// Whether a test said which screens there are.
pub(crate) fn screens_are_given(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<Arc<Vec<Screen>>>(screens_id())).is_some()
}

/// The screens the tools that cover whole screens use: the system's, or the ones a test installed. Never empty.
pub fn screens_in(ctx: &Context) -> Vec<Screen> {
    if let Some(test) = ctx.data(|d| d.get_temp::<Arc<Vec<Screen>>>(screens_id())) {
        return test.as_ref().clone();
    }
    let list = screens();
    if list.is_empty() { vec![fallback_screen(ctx)] } else { list }
}

/// The screen the mouse is on, if the system says where it is.
pub fn cursor_screen(screens: &[Screen]) -> Option<usize> {
    let (x, y) = desktop::cursor()?;
    let at = pos2(x as f32, y as f32);
    screens.iter().position(|s| s.rect.contains(at))
}

/// The screen to use when the system lists none (X11 without Hyprland): the one the main window is on, as big as
/// the system says it is. Where there are no windows of our own (tests), the whole window.
pub fn fallback_screen(ctx: &Context) -> Screen {
    if ctx.embed_viewports() {
        return Screen::new("screen", ctx.content_rect());
    }
    let size = ctx
        .input(|i| i.viewport().monitor_size)
        .filter(|s| s.x > 1.0 && s.y > 1.0)
        .unwrap_or(vec2(1280.0, 800.0));
    Screen::new("screen", Rect::from_min_size(pos2(0.0, 0.0), size))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The owner's right-hand screen: Caelestia with a bar of 60 px on the left and 10 px borders, at x 1920.
    fn caelestia_screen(name: &str) -> Screen {
        let rect = Rect::from_min_size(pos2(1920.0, 0.0), vec2(1920.0, 1080.0));
        let mut screen = Screen::new(name, rect);
        screen.work = Rect::from_min_max(rect.min + vec2(60.0, 10.0), rect.max - vec2(10.0, 10.0));
        screen
    }

    #[test]
    fn a_surface_under_the_bars_is_the_whole_monitor_and_leaves_them_their_clicks() {
        let screen = caelestia_screen("HDMI-A-2");
        let free = Rect::from_min_max(pos2(60.0, 10.0), pos2(1910.0, 1070.0));
        let spec = LayerSpec::spread(&screen, false).input(Input::Whole);
        assert_eq!((spec.layer, spec.zone, spec.place), (Layer::Top, -1, Place::Cover));
        assert_eq!((spec.room, &spec.input), (Some(free), &Input::Rects(vec![free])));
        assert_eq!(LayerSpec::spread(&screen, false).input, Input::Through);
        let over = LayerSpec::spread(&screen, true).input(Input::Whole);
        assert_eq!((over.layer, over.room, over.input), (Layer::Overlay, None, Input::Whole));
        let monitor = screen.monitor();
        assert_eq!((monitor.left_inset, monitor.top_inset, monitor.right_inset), (60, 10, 10));
    }

    #[test]
    fn a_dim_reaches_under_caelestias_soft_border_but_not_onto_other_bars() {
        let screen = caelestia_screen("HDMI-A-2");
        let free = Rect::from_min_max(pos2(60.0, 10.0), pos2(1910.0, 1070.0));
        set_border_round(None);
        set_border_fit(Some(2.0));
        let waybar = Edge::of(&screen, false);
        assert_eq!((waybar.reach(), waybar.rounded()), (free, None), "a bar with a hard edge");
        set_border_round(Some(25.0));
        let caelestia = Edge::of(&screen, false);
        assert_eq!(caelestia.rounded(), Some((free.expand(2.0), 27.0)));
        assert_eq!(Edge::of(&screen, true).reach().size(), screen.rect.size(), "covering the bars");
        set_border_fit(None);
        assert_eq!(Edge::of(&screen, false).reach(), free, "switched off");
        set_border_round(None);
    }

    #[test]
    fn a_full_screen_window_is_covered_whole_and_only_on_its_own_screen() {
        set_fullscreen(vec!["TEST-GAME".into()]);
        let game = LayerSpec::spread(&caelestia_screen("TEST-GAME"), false);
        assert_eq!((game.layer, game.room), (Layer::Overlay, None), "the top layer is under it");
        assert_eq!(Edge::of(&caelestia_screen("TEST-GAME"), false).free.min, pos2(0.0, 0.0));
        let other = LayerSpec::spread(&caelestia_screen("TEST-OTHER"), false);
        assert!(other.layer == Layer::Top && other.room.is_some(), "the bars there keep their room");
        set_fullscreen(Vec::new());
        assert!(!fullscreen_on("TEST-GAME"));
    }

    #[test]
    fn a_change_of_click_through_draws_once_more() {
        let ctx = Context::default();
        let asked = Arc::new(AtomicUsize::new(0));
        let counter = asked.clone();
        ctx.set_request_repaint_callback(move |_| {
            counter.fetch_add(1, Ordering::Relaxed);
        });
        let pass = |through: bool| {
            let before = asked.load(Ordering::Relaxed);
            crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
                click_through(ui.ctx(), "canvas", through);
            });
            asked.load(Ordering::Relaxed) > before
        };
        // egui itself asks for a few frames at the start
        assert!((0..5).any(|_| !pass(false)), "the same value never asks for more");
        assert!(pass(true), "drawing ended: the empty input region needs another commit");
        assert!((0..5).any(|_| !pass(true)), "and then settles");
        assert!(pass(false));
    }

    fn one_screen() -> Screen {
        let rect = Rect::from_min_size(pos2(1280.0, 0.0), vec2(1024.0, 768.0));
        let mut screen = Screen::new("HEADLESS-2", rect);
        screen.work.min.y += 30.0;
        screen
    }

    #[test]
    fn a_viewport_keeps_its_kind_while_it_shows() {
        let ctx = Context::default();
        let id = egui::ViewportId::from_hash_of("canvas");
        let spec = LayerSpec::cover(&one_screen(), Layer::Top, 0);
        let pass = |show: bool| {
            let mut got = None;
            crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
                if show {
                    got = Some((layer(ui.ctx(), id, spec.clone()), layer_request(ui.ctx(), id)));
                }
            });
            got
        };
        assert_eq!(pass(true), Some((false, None)), "no host: a window");
        install_layers(&ctx, true);
        assert_eq!(pass(true), Some((false, None)), "a window already open stays a window");
        pass(false);
        assert_eq!(pass(true), Some((true, Some(spec.clone()))), "opened again: a layer");
        assert_eq!(pass(true), Some((true, Some(spec.clone()))));
        install_layers(&ctx, false);
        assert_eq!(pass(true), Some((false, None)), "the host went: a window at once");
    }

    #[test]
    fn a_layer_asks_for_the_keyboard_once() {
        let ctx = Context::default();
        let id = egui::ViewportId::from_hash_of("palette");
        focus_layer(&ctx, id);
        assert_eq!(take_layer_focus(&ctx), vec![id]);
        assert!(take_layer_focus(&ctx).is_empty(), "the host hears it in one pass only");
    }

    #[test]
    fn a_spec_is_only_worked_out_for_a_layer() {
        let ctx = Context::default();
        let id = egui::ViewportId::from_hash_of("toast");
        let asked = std::cell::Cell::new(0);
        let pass = |spec: Option<LayerSpec>| {
            let mut got = false;
            crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
                got = layer_with(ui.ctx(), id, || {
                    asked.set(asked.get() + 1);
                    spec.clone()
                });
            });
            got
        };
        assert!(!pass(None));
        assert_eq!(asked.get(), 0, "no host: nothing looked up");
        install_layers(&ctx, true);
        assert!(!pass(Some(LayerSpec::cover(&one_screen(), Layer::Top, -1))), "still the window it was");
        let other = egui::ViewportId::from_hash_of("card");
        crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
            assert!(!layer_with(ui.ctx(), other, || None), "no screen for it: a window");
        });
    }

    #[test]
    fn a_request_is_only_for_the_pass_that_made_it() {
        let ctx = Context::default();
        install_layers(&ctx, true);
        let id = egui::ViewportId::from_hash_of("hud");
        crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
            assert!(layer(ui.ctx(), id, LayerSpec::cover(&one_screen(), Layer::Top, -1)));
        });
        crate::headless_pass(&ctx, egui::RawInput::default(), |ui| {
            assert_eq!(layer_request(ui.ctx(), id), None, "not asked again, so not claimed");
        });
    }

    #[test]
    fn a_small_surface_is_placed_from_its_screens_corner() {
        let screen = one_screen();
        let hud = Rect::from_min_size(pos2(1292.0, 12.0), vec2(200.0, 80.0));
        let spec = LayerSpec::at(&screen, hud, Layer::Top);
        assert_eq!(spec.place, Place::At(Rect::from_min_size(pos2(12.0, 12.0), vec2(200.0, 80.0))));
        assert_eq!(spec.zone, -1);
    }
}
