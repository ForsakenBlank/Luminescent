//! `--spike layer` (fix track F2): the overlay as wlr-layer-shell surfaces instead of windows.
//!
//! As normal windows our overlays are moved and resized by Hyprland's SUPER + drag binds, and winit leaves an input
//! region change waiting for the next commit, so a doodle canvas kept catching clicks. A layer surface is not a
//! window: window binds, rules and tiling never see it, and here we set the input region ourselves and commit it at
//! once. This host is the smallest thing that answers the spike's questions: smithay-client-toolkit for the
//! surfaces, outputs, pointer and data device, the keyboard through libxkbcommon loaded at run time (as winit
//! does), one EGL context through glutin, and egui drawn with egui_glow. It has no eframe and no winit.
//!
//! It runs on its own: one surface per screen with a dim, a toolbar and a note. For the first 21 seconds it
//! changes by itself and measures (click-through switching every 4 s, five hide-and-show cycles, then the idle
//! cost with nothing changing); after that the toolbar's button switches click-through by hand, so SUPER + drag,
//! typing and file drops can be tried. `LUM_SPIKE_LAYER=top|overlay`, `LUM_SPIKE_ZONE=-1|0` and
//! `LUM_SPIKE_KEYBOARD=on_demand|exclusive` try the other choices. `LUM_SPIKE_DRIVE=1` clicks by itself through the
//! wlr virtual pointer, in the same instant click-through changes, so a compositor with no mouse (a headless Sway)
//! measures too.

use std::ffi::c_void;
use std::num::NonZeroU32;
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glutin::config::{Config, ConfigTemplateBuilder, GlConfig};
use glutin::context::{
    ContextAttributesBuilder, NotCurrentContext, NotCurrentGlContext, PossiblyCurrentContext,
    PossiblyCurrentGlContext,
};
use glutin::display::{Display, DisplayApiPreference, GlDisplay};
use glutin::surface::{GlSurface, Surface as GlWindow, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::{RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::data_device_manager::data_device::{DataDevice, DataDeviceHandler};
use smithay_client_toolkit::data_device_manager::data_offer::{DataOfferHandler, DragOffer};
use smithay_client_toolkit::data_device_manager::data_source::DataSourceHandler;
use smithay_client_toolkit::data_device_manager::{DataDeviceManagerState, WritePipe};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::globals::{GlobalList, registry_queue_init};
use smithay_client_toolkit::reexports::client::protocol::wl_data_device::WlDataDevice;
use smithay_client_toolkit::reexports::client::protocol::wl_data_device_manager::DndAction;
use smithay_client_toolkit::reexports::client::protocol::wl_data_source::WlDataSource;
use smithay_client_toolkit::reexports::client::protocol::wl_keyboard::{self, WlKeyboard};
use smithay_client_toolkit::reexports::client::protocol::wl_output::{self, WlOutput};
use smithay_client_toolkit::reexports::client::protocol::wl_pointer::{self, WlPointer};
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
};
use smithay_client_toolkit::reexports::protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use smithay_client_toolkit::reexports::protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{
    self, WpFractionalScaleV1,
};
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::wp_viewport::WpViewport;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use smithay_client_toolkit::reexports::protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1;
use smithay_client_toolkit::reexports::protocols_wlr::virtual_pointer::v1::client::zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{PointerEvent, PointerEventKind, PointerHandler};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::{
    delegate_compositor, delegate_data_device, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, registry_handlers,
};

use lum_platform::process;
use lum_ui::Tokens;

/// The schedule of the measured part, in seconds from the start.
const THROUGH_FROM: [f64; 2] = [4.0, 12.0];
const MODE_LENGTH: f64 = 4.0;
const HIDE_AT: [f64; 5] = [16.0, 17.0, 18.0, 19.0, 20.0];
const HIDDEN_FOR: f64 = 0.3;
/// Click-through goes on for good here, and the idle cost is measured from IDLE_FROM, once that has settled.
const IDLE_SWITCH: f64 = 22.0;
const IDLE_FROM: f64 = 24.0;
const IDLE_TO: f64 = 32.0;

/// The toolbar that still takes clicks while the rest lets them through, like the doodle's tool strip.
pub(super) const BAR: egui::Vec2 = egui::vec2(420.0, 48.0);

pub fn run(secs: u64) -> Result<(), String> {
    let secs = secs.max(IDLE_TO as u64 + 1) as f64;
    let choice = Choice::from_env();
    println!("SPIKE layer: {} {}", desktop_name(), choice.describe());
    println!(
        "  Watch for 32 s while it measures (keep the mouse still from 22 s), then try by hand until it ends:"
    );
    println!(
        "  SUPER + left drag and SUPER + right drag on the dim and the note (nothing may move or resize),"
    );
    println!(
        "  click outside the toolbar while click-through (it must reach the window below), type into the"
    );
    println!("  note, drop a file from the file manager onto it. The toolbar button switches click-through.");
    let conn = Connection::connect_to_env().map_err(|e| format!("no Wayland display: {e}"))?;
    let (globals, mut queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let mut host = Host::new(&conn, &globals, &qh, choice)?;
    queue.roundtrip(&mut host).map_err(|e| e.to_string())?;
    let started = Instant::now();
    host.started = started;
    host.make_surfaces(&qh);
    if host.drive {
        host.make_drivers();
        queue.roundtrip(&mut host).map_err(|e| e.to_string())?;
    }
    println!("  {} screen(s): {}", host.surfaces.len(), host.screen_list());
    host.run(&conn, &mut queue, &qh, secs)?;
    print!("{}", host.report());
    Ok(())
}

pub(super) fn desktop_name() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "Wayland".to_owned())
}

/// The layer-shell choices the spike can try.
#[derive(Debug, Clone, Copy)]
pub(super) struct Choice {
    pub(super) layer: Layer,
    pub(super) exclusive_zone: i32,
    exclusive_keyboard: bool,
}

impl Choice {
    pub(super) fn from_env() -> Choice {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        Choice {
            layer: if var("LUM_SPIKE_LAYER") == "overlay" { Layer::Overlay } else { Layer::Top },
            exclusive_zone: if var("LUM_SPIKE_ZONE") == "0" { 0 } else { -1 },
            exclusive_keyboard: var("LUM_SPIKE_KEYBOARD") == "exclusive",
        }
    }

    pub(super) fn describe(&self) -> String {
        let layer = if matches!(self.layer, Layer::Overlay) { "overlay" } else { "top" };
        let keyboard = if self.exclusive_keyboard { "exclusive" } else { "on_demand" };
        format!("(layer {layer}, exclusive zone {}, keyboard {keyboard})", self.exclusive_zone)
    }

    pub(super) fn keyboard(&self, through: bool) -> KeyboardInteractivity {
        // Never exclusive while click-through: Hyprland has been seen to send the pointer to an exclusive-keyboard
        // layer surface even with an empty input region (hyprwm/Hyprland discussion 14136)
        match (through, self.exclusive_keyboard) {
            (true, _) => KeyboardInteractivity::None,
            (false, true) => KeyboardInteractivity::Exclusive,
            (false, false) => KeyboardInteractivity::OnDemand,
        }
    }
}

/// The GL side, shared by every surface: one display, one config, one context made current on each in turn.
struct Gl {
    display: Display,
    config: Config,
    context: Option<GlContext>,
    glow: Option<Arc<glow::Context>>,
}

enum GlContext {
    NotCurrent(NotCurrentContext),
    Current(PossiblyCurrentContext),
}

impl Gl {
    fn new(conn: &Connection) -> Result<Gl, String> {
        let wl_display =
            NonNull::new(conn.backend().display_ptr().cast::<c_void>()).ok_or("no wl_display")?;
        let raw = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(wl_display));
        // SAFETY: the connection, so the wl_display, lives as long as the host that owns this display.
        let display = unsafe { Display::new(raw, DisplayApiPreference::Egl) }.map_err(|e| e.to_string())?;
        let template = ConfigTemplateBuilder::new().with_alpha_size(8).with_transparency(true).build();
        // SAFETY: the display was created above and is valid.
        let config = unsafe { display.find_configs(template) }
            .map_err(|e| e.to_string())?
            .filter(|c| c.supports_transparency().unwrap_or(false) || c.alpha_size() == 8)
            .min_by_key(|c| c.num_samples())
            .ok_or("no EGL config with alpha")?;
        // SAFETY: the config came from this display.
        let context =
            unsafe { display.create_context(&config, &ContextAttributesBuilder::new().build(None)) }
                .map_err(|e| e.to_string())?;
        Ok(Gl { display, config, context: Some(GlContext::NotCurrent(context)), glow: None })
    }

    fn window(&self, surface: &WlSurface, size: [u32; 2]) -> Result<GlWindow<WindowSurface>, String> {
        let ptr = NonNull::new(surface.id().as_ptr().cast::<c_void>()).ok_or("no wl_surface")?;
        let raw = RawWindowHandle::Wayland(WaylandWindowHandle::new(ptr));
        let (w, h) = (NonZeroU32::new(size[0].max(1)), NonZeroU32::new(size[1].max(1)));
        let attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(
            raw,
            w.expect("max(1)"),
            h.expect("max(1)"),
        );
        // SAFETY: the wl_surface outlives the EGL surface; Surface drops the EGL surface before the wl_surface.
        unsafe { self.display.create_window_surface(&self.config, &attrs) }.map_err(|e| e.to_string())
    }

    /// Makes the context current on `window`, creating glow the first time.
    fn current(&mut self, window: &GlWindow<WindowSurface>) -> Result<(), String> {
        let context = match self.context.take() {
            Some(GlContext::NotCurrent(c)) => c.make_current(window).map_err(|e| e.to_string())?,
            Some(GlContext::Current(c)) => {
                c.make_current(window).map_err(|e| e.to_string())?;
                c
            }
            None => return Err("the GL context is gone".to_owned()),
        };
        if self.glow.is_none() {
            let display = &self.display;
            // SAFETY: the context is current and the loader returns its functions.
            let gl = unsafe {
                glow::Context::from_loader_function_cstr(|name| display.get_proc_address(name).cast())
            };
            self.glow = Some(Arc::new(gl));
        }
        let _ = window.set_swap_interval(&context, SwapInterval::DontWait);
        self.context = Some(GlContext::Current(context));
        Ok(())
    }

    fn swap(&self, window: &GlWindow<WindowSurface>) -> Result<(), String> {
        match &self.context {
            Some(GlContext::Current(c)) => window.swap_buffers(c).map_err(|e| e.to_string()),
            _ => Err("not current".to_owned()),
        }
    }

    fn resize(&self, window: &GlWindow<WindowSurface>, size: [u32; 2]) {
        if let (Some(GlContext::Current(c)), Some(w), Some(h)) =
            (&self.context, NonZeroU32::new(size[0]), NonZeroU32::new(size[1]))
        {
            window.resize(c, w, h);
        }
    }
}

/// A screen's Wayland objects while its overlay shows. Hiding drops them all and showing makes new ones: a layer
/// surface unmapped by committing no buffer gets configures wlroots sends to "an uninitialized" surface, and painting
/// into one of those is a protocol error.
struct Role {
    // the EGL surface goes before the wl_surface it draws into, so it is the first field
    window: Option<GlWindow<WindowSurface>>,
    viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
    layer: LayerSurface,
}

impl Drop for Role {
    fn drop(&mut self) {
        self.window.take();
        if let Some(v) = self.viewport.take() {
            v.destroy();
        }
        if let Some(f) = self.fractional.take() {
            f.destroy();
        }
    }
}

/// One screen's overlay.
struct Surface {
    output: WlOutput,
    name: String,
    role: Option<Role>,
    /// Layout pixels, as the compositor configured it.
    size: [u32; 2],
    scale: f64,
    mapped: bool,
    buffer: [u32; 2],
    ctx: egui::Context,
    painter: Option<egui_glow::Painter>,
    events: Vec<egui::Event>,
    paint_at: Option<Instant>,
    waiting_for_frame: bool,
    /// When a show was asked for, to time it until the compositor says the frame is on screen.
    show_asked: Option<Instant>,
    swapped_since_show: bool,
    note: String,
    painted: u64,
    driver: Option<ZwlrVirtualPointerV1>,
}

impl Surface {
    fn buffer_size(&self) -> [u32; 2] {
        [
            (f64::from(self.size[0]) * self.scale).round() as u32,
            (f64::from(self.size[1]) * self.scale).round() as u32,
        ]
    }

    fn bar_rect(&self) -> egui::Rect {
        let w = self.size[0] as f32;
        egui::Rect::from_min_size(egui::pos2(((w - BAR.x) / 2.0).max(0.0), 24.0), BAR)
    }

    fn wants_paint(&mut self, now: Instant) {
        self.paint_at = Some(self.paint_at.map_or(now, |at| at.min(now)));
    }
}

/// What a run measured.
#[derive(Default)]
struct Measured {
    clicks_normal: u32,
    clicks_bar: u32,
    /// Clicks that reached us outside the toolbar while click-through: each one is a click the window below lost.
    clicks_leaked: u32,
    first_show: Vec<Duration>,
    reshow: Vec<Duration>,
    keyboard_enter: Vec<String>,
    typed: usize,
    drops: Vec<String>,
    idle: Option<(f64, f64, u64)>,
    rss_mb: f64,
    private_mb: Option<f64>,
}

struct Host {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    data_devices: Option<DataDeviceManagerState>,
    data_device: Option<DataDevice>,
    fractional: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    virtual_pointers: Option<ZwlrVirtualPointerManagerV1>,
    drive: bool,
    seat: Option<WlSeat>,
    gl: Gl,
    choice: Choice,
    surfaces: Vec<Surface>,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    keys: Option<Keys>,
    focus: Option<usize>,
    through: bool,
    manual: bool,
    started: Instant,
    measured: Measured,
    idle_before: Option<(process::Sample, u64)>,
    qh: Option<QueueHandle<Host>>,
}

impl Host {
    fn new(
        conn: &Connection,
        globals: &GlobalList,
        qh: &QueueHandle<Host>,
        choice: Choice,
    ) -> Result<Host, String> {
        let compositor = CompositorState::bind(globals, qh).map_err(|e| format!("no wl_compositor: {e}"))?;
        let layer_shell = LayerShell::bind(globals, qh).map_err(|e| {
            format!("this compositor has no wlr-layer-shell, so it keeps today's windows: {e}")
        })?;
        Ok(Host {
            registry: RegistryState::new(globals),
            seats: SeatState::new(globals, qh),
            outputs: OutputState::new(globals, qh),
            compositor,
            layer_shell,
            data_devices: DataDeviceManagerState::bind(globals, qh).ok(),
            data_device: None,
            fractional: globals.bind(qh, 1..=1, ()).ok(),
            viewporter: globals.bind(qh, 1..=1, ()).ok(),
            virtual_pointers: globals.bind(qh, 1..=2, ()).ok(),
            drive: std::env::var("LUM_SPIKE_DRIVE").is_ok_and(|v| v == "1"),
            seat: None,
            gl: Gl::new(conn)?,
            choice,
            surfaces: Vec::new(),
            pointer: None,
            keyboard: None,
            keys: None,
            focus: None,
            through: false,
            manual: false,
            started: Instant::now(),
            measured: Measured::default(),
            idle_before: None,
            qh: Some(qh.clone()),
        })
    }

    fn screen_list(&self) -> String {
        let list: Vec<String> = self
            .surfaces
            .iter()
            .map(|s| {
                let info = self.outputs.info(&s.output);
                let scale = info.as_ref().map_or(1, |i| i.scale_factor);
                let size = info.and_then(|i| i.logical_size).unwrap_or((0, 0));
                format!("{} {}x{} (scale {scale})", s.name, size.0, size.1)
            })
            .collect();
        list.join(", ")
    }

    fn make_surfaces(&mut self, qh: &QueueHandle<Host>) {
        let outputs: Vec<WlOutput> = self.outputs.outputs().collect();
        for output in outputs {
            let info = self.outputs.info(&output);
            let name = info.as_ref().and_then(|i| i.name.clone()).unwrap_or_else(|| "screen".to_owned());
            let scale = f64::from(info.map_or(1, |i| i.scale_factor));
            let role = self.new_role(qh, &output);
            let ctx = egui::Context::default();
            lum_ui::setup(&ctx, Tokens::dark());
            self.surfaces.push(Surface {
                output,
                name,
                role: Some(role),
                size: [0, 0],
                scale,
                mapped: false,
                buffer: [0, 0],
                ctx,
                painter: None,
                events: Vec::new(),
                paint_at: None,
                waiting_for_frame: false,
                show_asked: Some(Instant::now()),
                swapped_since_show: false,
                note: "Type here.".to_owned(),
                painted: 0,
                driver: None,
            });
        }
    }

    /// A full-screen layer surface on `output`, committed with no buffer so the compositor configures it.
    fn new_role(&self, qh: &QueueHandle<Host>, output: &WlOutput) -> Role {
        let wl_surface = self.compositor.create_surface(qh);
        let fractional =
            self.fractional.as_ref().map(|f| f.get_fractional_scale(&wl_surface, qh, wl_surface.id()));
        let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(&wl_surface, qh, ()));
        let layer = self.layer_shell.create_layer_surface(
            qh,
            wl_surface,
            self.choice.layer,
            Some("luminescent-overlay"),
            Some(output),
        );
        layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
        layer.set_exclusive_zone(self.choice.exclusive_zone);
        layer.set_keyboard_interactivity(self.choice.keyboard(self.through));
        layer.commit();
        Role { window: None, viewport, fractional, layer }
    }

    fn index_of(&self, surface: &WlSurface) -> Option<usize> {
        self.surfaces.iter().position(|s| s.role.as_ref().is_some_and(|r| r.layer.wl_surface() == surface))
    }

    fn secs(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Sets each surface's input region and keyboard and commits at once: the whole point of the host.
    fn set_through(&mut self, through: bool) {
        self.through = through;
        println!("MODE {} at {:.3} s", if through { "click-through" } else { "normal" }, self.secs());
        for i in 0..self.surfaces.len() {
            self.apply_mode(i);
        }
        if self.drive && !self.manual {
            // the clicks go out right behind the commits on the same connection, so they test the very first moment
            for i in 0..self.surfaces.len() {
                self.click(i, egui::pos2(60.0, self.surfaces[i].size[1] as f32 - 60.0));
                let bar = self.surfaces[i].bar_rect();
                self.click(i, egui::pos2(bar.max.x - 30.0, bar.center().y));
            }
            if !self.through && !self.surfaces.is_empty() {
                // into the note's text box on the first screen, for `wtype` to type into
                let bar = self.surfaces[0].bar_rect();
                self.click(0, egui::pos2(bar.min.x + 60.0, bar.max.y + 120.0));
            }
        }
    }

    /// Sets surface `i`'s input region and keyboard for the mode and commits at once.
    fn apply_mode(&mut self, i: usize) {
        let keyboard = self.choice.keyboard(self.through);
        let s = &mut self.surfaces[i];
        let Some(role) = &s.role else { return };
        let surface = role.layer.wl_surface();
        if self.through {
            if let Ok(region) = Region::new(&self.compositor) {
                let bar = s.bar_rect();
                region.add(bar.min.x as i32, bar.min.y as i32, bar.width() as i32, bar.height() as i32);
                surface.set_input_region(Some(region.wl_region()));
            }
        } else {
            surface.set_input_region(None);
        }
        role.layer.set_keyboard_interactivity(keyboard);
        surface.commit();
        s.wants_paint(Instant::now());
    }

    /// Clicks at `at` (layout pixels on surface `i`'s screen) with a virtual pointer, as `LUM_SPIKE_DRIVE=1` asks.
    fn click(&mut self, i: usize, at: egui::Pos2) {
        let s = &self.surfaces[i];
        let Some(pointer) = &s.driver else { return };
        let ms = self.started.elapsed().as_millis() as u32;
        pointer.motion_absolute(ms, at.x as u32, at.y as u32, s.size[0], s.size[1]);
        pointer.frame();
        pointer.button(ms, 0x110, wl_pointer::ButtonState::Pressed);
        pointer.frame();
        pointer.button(ms, 0x110, wl_pointer::ButtonState::Released);
        pointer.frame();
    }

    /// One virtual pointer per screen, made before the first click, because our wl_pointer only comes once the seat
    /// says it has a pointer.
    fn make_drivers(&mut self) {
        let seat = self.seat.clone().or_else(|| self.seats.seats().next());
        let (Some(manager), Some(seat), Some(qh)) = (&self.virtual_pointers, &seat, &self.qh) else {
            println!(
                "  LUM_SPIKE_DRIVE=1: this compositor has no virtual pointer, so nothing clicks by itself"
            );
            return;
        };
        for s in &mut self.surfaces {
            s.driver = Some(if manager.version() >= 2 {
                manager.create_virtual_pointer_with_output(Some(seat), Some(&s.output), qh, ())
            } else {
                manager.create_virtual_pointer(Some(seat), qh, ())
            });
        }
    }

    fn hide(&mut self) {
        for s in &mut self.surfaces {
            s.role = None;
            s.mapped = false;
            s.paint_at = None;
            s.waiting_for_frame = false;
        }
    }

    /// Shows the overlay again: new surfaces, timed until the compositor has the first frame on screen.
    fn show(&mut self, qh: &QueueHandle<Host>) {
        for i in 0..self.surfaces.len() {
            let role = self.new_role(qh, &self.surfaces[i].output);
            let s = &mut self.surfaces[i];
            s.role = Some(role);
            s.show_asked = Some(Instant::now());
            s.swapped_since_show = false;
        }
    }

    fn run(
        &mut self,
        conn: &Connection,
        queue: &mut EventQueue<Host>,
        qh: &QueueHandle<Host>,
        secs: f64,
    ) -> Result<(), String> {
        let mut through_switches: Vec<(f64, bool)> = Vec::new();
        for from in THROUGH_FROM {
            through_switches.push((from, true));
            through_switches.push((from + MODE_LENGTH, false));
        }
        let mut hides: Vec<(f64, bool)> =
            HIDE_AT.iter().flat_map(|&at| [(at, false), (at + HIDDEN_FOR, true)]).collect();
        let mut idle_marks = vec![IDLE_SWITCH, IDLE_FROM, IDLE_TO];
        loop {
            let t = self.secs();
            if t >= secs {
                break;
            }
            while through_switches.first().is_some_and(|(at, _)| *at <= t) {
                let (_, through) = through_switches.remove(0);
                self.set_through(through);
            }
            while hides.first().is_some_and(|(at, _)| *at <= t) {
                let (_, show) = hides.remove(0);
                if show { self.show(qh) } else { self.hide() }
            }
            if idle_marks.first().is_some_and(|at| *at <= t) {
                let at = idle_marks.remove(0);
                if at == IDLE_SWITCH {
                    self.set_through(true);
                } else if at == IDLE_FROM {
                    self.idle_before = Some((process::sample(), self.painted()));
                } else {
                    self.end_idle();
                    self.manual = true;
                    println!("  measured; now try it by hand (the toolbar button switches click-through)");
                }
            }
            let now = Instant::now();
            for i in 0..self.surfaces.len() {
                if self.surfaces[i].paint_at.is_some_and(|at| at <= now)
                    && !self.surfaces[i].waiting_for_frame
                {
                    self.paint(i, qh)?;
                }
            }
            let next_event = [
                through_switches.first().map(|x| x.0),
                hides.first().map(|x| x.0),
                idle_marks.first().copied(),
                Some(secs),
            ]
            .into_iter()
            .flatten()
            .fold(f64::MAX, f64::min);
            let mut wait = Duration::from_secs_f64((next_event - self.secs()).max(0.0));
            for s in &self.surfaces {
                if let Some(at) = s.paint_at.filter(|_| !s.waiting_for_frame) {
                    wait = wait.min(at.saturating_duration_since(Instant::now()));
                }
            }
            conn.flush().map_err(|e| e.to_string())?;
            if let Some(guard) = queue.prepare_read()
                && readable(guard.connection_fd().as_raw_fd(), wait)
            {
                let _ = guard.read();
            }
            queue.dispatch_pending(self).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn painted(&self) -> u64 {
        self.surfaces.iter().map(|s| s.painted).sum()
    }

    fn end_idle(&mut self) {
        let Some((before, painted_before)) = self.idle_before.take() else { return };
        let after = process::sample();
        let secs = IDLE_TO - IDLE_FROM;
        let cpu = after.cpu.saturating_sub(before.cpu).as_secs_f64() / secs * 100.0;
        let wakeups = match (before.context_switches, after.context_switches) {
            (Some(a), Some(b)) => b.saturating_sub(a) as f64 / secs,
            _ => f64::NAN,
        };
        self.measured.idle = Some((cpu, wakeups, self.painted() - painted_before));
        self.measured.rss_mb = after.rss_bytes as f64 / 1_048_576.0;
        self.measured.private_mb = after.private_bytes.map(|b| b as f64 / 1_048_576.0);
    }

    fn paint(&mut self, i: usize, qh: &QueueHandle<Host>) -> Result<(), String> {
        let through = self.through;
        let manual = self.manual;
        let s = &mut self.surfaces[i];
        s.paint_at = None;
        if !s.mapped || s.size[0] == 0 {
            return Ok(());
        }
        let (buffer, bar) = (s.buffer_size(), s.bar_rect());
        let Some(role) = s.role.as_mut() else { return Ok(()) };
        if role.window.is_none() {
            role.window = Some(self.gl.window(role.layer.wl_surface(), buffer)?);
            s.buffer = buffer;
        }
        let window = role.window.as_ref().expect("made above");
        self.gl.current(window)?;
        if s.buffer != buffer {
            self.gl.resize(window, buffer);
            s.buffer = buffer;
        }
        if let Some(viewport) = &role.viewport {
            viewport.set_destination(s.size[0] as i32, s.size[1] as i32);
        }
        if s.painter.is_none() {
            let gl = self.gl.glow.clone().ok_or("no glow")?;
            s.painter = Some(egui_glow::Painter::new(gl, "", None, true).map_err(|e| e.to_string())?);
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(s.size[0] as f32, s.size[1] as f32),
            )),
            events: std::mem::take(&mut s.events),
            time: Some(self.started.elapsed().as_secs_f64()),
            focused: true,
            ..Default::default()
        };
        let mut toggle = false;
        let (name, scale) = (s.name.clone(), s.scale);
        let note = &mut s.note;
        let mut output = s.ctx.run_ui(input, |ui| {
            ui.ctx().set_pixels_per_point(scale as f32);
            let tokens = Tokens::of(ui.ctx());
            let screen = ui.ctx().content_rect();
            if !through {
                lum_ui::widgets::dim::scrim(ui.painter(), screen, &tokens, 0.35);
            }
            egui::Area::new(egui::Id::unique("lum-spike-bar")).fixed_pos(bar.min).show(ui.ctx(), |ui| {
                egui::Frame::window(ui.style()).show(ui, |ui| {
                    ui.set_min_size(bar.size() - egui::vec2(16.0, 16.0));
                    ui.horizontal(|ui| {
                        let label = if through { "Click-through: on" } else { "Click-through: off" };
                        if ui.button(label).clicked() && manual {
                            toggle = true;
                        }
                        ui.label(format!("{name} at {scale}x"));
                    });
                });
            });
            if !through {
                egui::Window::new("Note").default_pos(egui::pos2(bar.min.x, bar.max.y + 24.0)).show(
                    ui.ctx(),
                    |ui| {
                        ui.add(egui::TextEdit::multiline(note).desired_rows(6));
                    },
                );
            }
        });
        let prims = s.ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        let painter = s.painter.as_mut().expect("made above");
        painter.clear(buffer, [0.0, 0.0, 0.0, 0.0]);
        painter.paint_and_update_textures(
            buffer,
            output.pixels_per_point,
            &prims,
            &mut output.textures_delta,
        );
        // the frame callback says when the compositor has shown this frame, which paces the next one
        let surface = role.layer.wl_surface();
        surface.frame(qh, surface.clone());
        s.waiting_for_frame = true;
        self.gl.swap(window)?;
        s.painted += 1;
        s.swapped_since_show = true;
        let delay = output.viewport_output.get(&egui::ViewportId::ROOT).map(|v| v.repaint_delay);
        if let Some(delay) = delay.filter(|d| *d < Duration::from_secs(3600)) {
            s.paint_at = Some(Instant::now() + delay);
        }
        if toggle {
            self.set_through(!through);
        }
        Ok(())
    }

    fn report(&self) -> String {
        let m = &self.measured;
        let ms = |d: &[Duration]| {
            if d.is_empty() {
                return "n/a".to_owned();
            }
            let mut v: Vec<f64> = d.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
            v.sort_by(f64::total_cmp);
            format!("{:.0} ms median, {:.0} ms worst", v[v.len() / 2], v[v.len() - 1])
        };
        let (cpu, wakeups, painted) = m.idle.unwrap_or((f64::NAN, f64::NAN, 0));
        let private = m.private_mb.map_or("n/a".to_owned(), |p| format!("{p:.0} MB"));
        let keyboard =
            if m.keyboard_enter.is_empty() { "never".to_owned() } else { m.keyboard_enter.join(", ") };
        let drops = if m.drops.is_empty() { "none".to_owned() } else { m.drops.join(" | ") };
        format!(
            "  clicks caught: {} normal, {} on the toolbar, {} leaked through click-through (must be 0)\n\
             \x20 first show (configure to frame on screen): {}\n\
             \x20 show again after hiding: {}\n\
             \x20 idle with the surfaces up: {cpu:.2} % CPU, {wakeups:.1} wake-ups a second, {painted} frames painted\n\
             \x20 memory: {:.0} MB RSS, {private} private\n\
             \x20 keyboard went to: {keyboard}; typed {} characters\n\
             \x20 files dropped: {drops}\n\
             | layer {} | {} | {} | {} | {cpu:.2} % / {wakeups:.1} / {painted} | {:.0} MB | {} |\n",
            m.clicks_normal,
            m.clicks_bar,
            m.clicks_leaked,
            ms(&m.first_show),
            ms(&m.reshow),
            m.rss_mb,
            m.typed,
            self.choice.describe(),
            if m.clicks_leaked == 0 { "click-through exact" } else { "LEAKED" },
            ms(&m.first_show),
            ms(&m.reshow),
            m.rss_mb,
            if m.typed > 0 { "typing reached the note" } else { "no typing" },
        )
    }
}

/// Waits until the Wayland socket has something to read or `wait` is over.
fn readable(fd: i32, wait: Duration) -> bool {
    let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    let ms = wait.as_millis().min(i32::MAX as u128) as i32;
    // SAFETY: one valid pollfd on the stack for the length of the call.
    let n = unsafe { libc::poll(&mut poll, 1, ms) };
    n > 0 && poll.revents & libc::POLLIN != 0
}

impl CompositorHandler for Host {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        // the whole-number scale, used when the compositor has no fractional scaling
        if self.fractional.is_none()
            && let Some(i) = self.index_of(surface)
        {
            let s = &mut self.surfaces[i];
            s.scale = f64::from(factor);
            if let Some(role) = &s.role {
                role.layer.wl_surface().set_buffer_scale(factor);
            }
            s.wants_paint(Instant::now());
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        let Some(i) = self.index_of(surface) else { return };
        let s = &mut self.surfaces[i];
        s.waiting_for_frame = false;
        if s.swapped_since_show
            && let Some(asked) = s.show_asked.take()
        {
            let took = asked.elapsed();
            if self.measured.first_show.len() < self.surfaces.len() {
                self.measured.first_show.push(took);
            } else {
                self.measured.reshow.push(took);
            }
        }
    }

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for Host {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.surfaces.retain(|s| s.output != output);
    }
}

impl LayerShellHandler for Host {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces.retain(|s| s.role.as_ref().is_none_or(|r| &r.layer != layer));
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let Some(i) = self.surfaces.iter().position(|s| s.role.as_ref().is_some_and(|r| &r.layer == layer))
        else {
            return;
        };
        let s = &mut self.surfaces[i];
        let resized = s.size != [configure.new_size.0, configure.new_size.1];
        s.size = [configure.new_size.0, configure.new_size.1];
        s.mapped = true;
        s.waiting_for_frame = false;
        s.wants_paint(Instant::now());
        if resized && self.through {
            // the toolbar's place depends on the size, so the input region does too
            self.apply_mode(i);
        }
    }
}

impl SeatHandler for Host {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.seat.get_or_insert(seat);
    }

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        self.seat.get_or_insert_with(|| seat.clone());
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = Some(seat.get_keyboard(qh, ()));
        }
        if self.data_device.is_none()
            && let Some(manager) = &self.data_devices
        {
            self.data_device = Some(manager.get_data_device(qh, &seat));
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            self.pointer.take();
        }
        if capability == Capability::Keyboard {
            self.keyboard.take();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl PointerHandler for Host {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        let modifiers = self.keys.as_ref().map(|k| k.modifiers).unwrap_or_default();
        for event in events {
            let Some(i) = self.index_of(&event.surface) else { continue };
            let pos = egui::pos2(event.position.0 as f32, event.position.1 as f32);
            let through = self.through;
            let t = self.secs();
            let s = &mut self.surfaces[i];
            let egui_event = match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    egui::Event::PointerMoved(pos)
                }
                PointerEventKind::Leave { .. } => egui::Event::PointerGone,
                PointerEventKind::Press { button, .. } | PointerEventKind::Release { button, .. } => {
                    let pressed = matches!(event.kind, PointerEventKind::Press { .. });
                    if pressed {
                        let on_bar = s.bar_rect().contains(pos);
                        let what = match (through, on_bar) {
                            (_, true) => {
                                self.measured.clicks_bar += 1;
                                "on the toolbar"
                            }
                            (false, false) => {
                                self.measured.clicks_normal += 1;
                                "caught"
                            }
                            (true, false) => {
                                self.measured.clicks_leaked += 1;
                                "LEAKED (click-through should have let it go)"
                            }
                        };
                        println!("CLICK {} at {:.0}, {:.0} at {t:.3} s: {what}", s.name, pos.x, pos.y);
                    }
                    let button = match button {
                        0x111 => egui::PointerButton::Secondary,
                        0x112 => egui::PointerButton::Middle,
                        _ => egui::PointerButton::Primary,
                    };
                    egui::Event::PointerButton { pos, button, pressed, modifiers }
                }
                PointerEventKind::Axis { horizontal, vertical, .. } => egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: egui::vec2(-horizontal.absolute as f32, -vertical.absolute as f32),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Unknown,
                    modifiers,
                },
            };
            s.events.push(egui_event);
            s.wants_paint(Instant::now());
        }
    }
}

/// The keyboard: the compositor's keymap compiled by libxkbcommon, loaded at run time as winit loads it, so
/// building needs no xkbcommon headers.
pub(super) struct Keys {
    xkb: &'static xkbcommon_dl::XkbCommon,
    context: *mut xkbcommon_dl::xkb_context,
    keymap: *mut xkbcommon_dl::xkb_keymap,
    state: *mut xkbcommon_dl::xkb_state,
    pub(super) modifiers: egui::Modifiers,
}

impl Keys {
    pub(super) fn from_keymap(fd: OwnedFd, size: u32) -> Option<Keys> {
        let xkb = xkbcommon_dl::xkbcommon_option()?;
        let size = size as usize;
        // SAFETY: a private read-only map of the keymap the compositor sent, unmapped below.
        let map = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                size,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                fd.as_fd().as_raw_fd(),
                0,
            )
        };
        if map == libc::MAP_FAILED {
            return None;
        }
        // SAFETY: the xkbcommon functions are called as documented; the map holds a NUL-terminated keymap string.
        unsafe {
            let context = (xkb.xkb_context_new)(xkbcommon_dl::xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            let keymap = (xkb.xkb_keymap_new_from_string)(
                context,
                map.cast(),
                xkbcommon_dl::xkb_keymap_format::XKB_KEYMAP_FORMAT_TEXT_V1,
                xkbcommon_dl::xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            );
            libc::munmap(map, size);
            if keymap.is_null() {
                (xkb.xkb_context_unref)(context);
                return None;
            }
            let state = (xkb.xkb_state_new)(keymap);
            Some(Keys { xkb, context, keymap, state, modifiers: egui::Modifiers::default() })
        }
    }

    pub(super) fn update(&mut self, depressed: u32, latched: u32, locked: u32, group: u32) {
        // SAFETY: the state is valid while Keys lives.
        unsafe {
            (self.xkb.xkb_state_update_mask)(self.state, depressed, latched, locked, 0, 0, group);
        }
        let active = |name: &[u8]| {
            // SAFETY: the names are NUL-terminated constants of xkbcommon-dl.
            unsafe {
                (self.xkb.xkb_state_mod_name_is_active)(
                    self.state,
                    name.as_ptr().cast(),
                    xkbcommon_dl::xkb_state_component::XKB_STATE_MODS_EFFECTIVE,
                ) > 0
            }
        };
        let ctrl = active(xkbcommon_dl::XKB_MOD_NAME_CTRL);
        self.modifiers = egui::Modifiers {
            alt: active(xkbcommon_dl::XKB_MOD_NAME_ALT),
            ctrl,
            shift: active(xkbcommon_dl::XKB_MOD_NAME_SHIFT),
            mac_cmd: false,
            command: ctrl,
        };
    }

    /// The key and the text a key press makes.
    pub(super) fn press(&self, key: u32) -> (Option<egui::Key>, String) {
        let code = key + 8;
        // SAFETY: the state is valid; the buffer is long enough and xkb writes a NUL-terminated string into it.
        let (sym, text) = unsafe {
            let sym = (self.xkb.xkb_state_key_get_one_sym)(self.state, code);
            let mut buf = [0u8; 16];
            let n = (self.xkb.xkb_state_key_get_utf8)(self.state, code, buf.as_mut_ptr().cast(), buf.len());
            let n = (n.max(0) as usize).min(buf.len() - 1);
            (sym, String::from_utf8_lossy(&buf[..n]).into_owned())
        };
        (key_of(sym), text)
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        // SAFETY: each pointer was made by xkbcommon and is released once.
        unsafe {
            (self.xkb.xkb_state_unref)(self.state);
            (self.xkb.xkb_keymap_unref)(self.keymap);
            (self.xkb.xkb_context_unref)(self.context);
        }
    }
}

/// The egui key for an X keysym, for the keys egui's text boxes and shortcuts use.
fn key_of(sym: u32) -> Option<egui::Key> {
    use egui::Key;
    Some(match sym {
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xff08 => Key::Backspace,
        0xffff => Key::Delete,
        0xff09 => Key::Tab,
        0xff51 => Key::ArrowLeft,
        0xff52 => Key::ArrowUp,
        0xff53 => Key::ArrowRight,
        0xff54 => Key::ArrowDown,
        0xff50 => Key::Home,
        0xff57 => Key::End,
        0xff55 => Key::PageUp,
        0xff56 => Key::PageDown,
        0x20 => Key::Space,
        0x30..=0x39 | 0x41..=0x5a | 0x61..=0x7a => {
            return Key::from_name(&char::from_u32(sym)?.to_ascii_uppercase().to_string());
        }
        _ => return None,
    })
}

impl Dispatch<WlKeyboard, ()> for Host {
    fn event(
        state: &mut Host,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Host>,
    ) {
        match event {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                state.keys = Keys::from_keymap(fd, size);
            }
            wl_keyboard::Event::Enter { surface, .. } => {
                state.focus = state.index_of(&surface);
                if let Some(i) = state.focus {
                    let name = state.surfaces[i].name.clone();
                    println!("KEYBOARD on {name} at {:.3} s", state.secs());
                    state.measured.keyboard_enter.push(name);
                }
            }
            wl_keyboard::Event::Leave { .. } => state.focus = None,
            wl_keyboard::Event::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                if let Some(keys) = &mut state.keys {
                    keys.update(mods_depressed, mods_latched, mods_locked, group);
                }
            }
            wl_keyboard::Event::Key { key, state: key_state, .. } => {
                let (Some(keys), Some(i)) = (&state.keys, state.focus) else { return };
                let pressed = key_state == WEnum::Value(wl_keyboard::KeyState::Pressed);
                let (egui_key, text) = keys.press(key);
                let modifiers = keys.modifiers;
                let s = &mut state.surfaces[i];
                if let Some(k) = egui_key {
                    s.events.push(egui::Event::Key {
                        key: k,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    });
                }
                if pressed
                    && !modifiers.ctrl
                    && !modifiers.alt
                    && text.chars().all(|c| !c.is_control())
                    && !text.is_empty()
                {
                    state.measured.typed += text.chars().count();
                    s.events.push(egui::Event::Text(text));
                }
                s.wants_paint(Instant::now());
            }
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, smithay_client_toolkit::reexports::client::backend::ObjectId> for Host {
    fn event(
        state: &mut Host,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &smithay_client_toolkit::reexports::client::backend::ObjectId,
        _: &Connection,
        _: &QueueHandle<Host>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(s) = state
                .surfaces
                .iter_mut()
                .find(|s| s.role.as_ref().is_some_and(|r| &r.layer.wl_surface().id() == surface))
        {
            // the scale comes in 120ths; the buffer is drawn that much bigger and the viewport shows it at layout size
            s.scale = f64::from(scale) / 120.0;
            s.wants_paint(Instant::now());
        }
    }
}

delegate_noop!(Host: ignore WpFractionalScaleManagerV1);
delegate_noop!(Host: ignore WpViewporter);
delegate_noop!(Host: ignore WpViewport);
delegate_noop!(Host: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(Host: ignore ZwlrVirtualPointerV1);

impl DataDeviceHandler for Host {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        device: &WlDataDevice,
        _: f64,
        _: f64,
        _: &WlSurface,
    ) {
        let Some(offer) = self.drag_offer(device) else { return };
        let uris = offer.with_mime_types(|types| types.iter().any(|t| t == "text/uri-list"));
        offer.set_actions(DndAction::Copy, DndAction::Copy);
        offer.accept_mime_type(offer.serial, uris.then(|| "text/uri-list".to_owned()));
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(&mut self, conn: &Connection, _: &QueueHandle<Self>, device: &WlDataDevice) {
        let Some(offer) = self.drag_offer(device) else { return };
        let Ok(mut pipe) = offer.receive("text/uri-list".to_owned()) else { return };
        let _ = conn.flush();
        // the file manager writes the list and closes its end; a blocking read is fine for a spike
        let mut text = String::new();
        let _ = std::io::Read::read_to_string(&mut pipe, &mut text);
        offer.finish();
        let paths: Vec<&str> = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
        println!("DROP {} file(s): {}", paths.len(), paths.join(", "));
        self.measured.drops.push(paths.join(", "));
    }
}

impl Host {
    fn drag_offer(&self, device: &WlDataDevice) -> Option<DragOffer> {
        self.data_device.as_ref().filter(|d| d.inner() == device).and_then(|d| d.data().drag_offer())
    }
}

impl DataOfferHandler for Host {
    fn source_actions(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}

    fn selected_action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &mut DragOffer, _: DndAction) {}
}

impl DataSourceHandler for Host {
    fn accept_mime(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: Option<String>) {}

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: String,
        _: WritePipe,
    ) {
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

impl ProvidesRegistryState for Host {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(Host);
delegate_output!(Host);
delegate_seat!(Host);
delegate_pointer!(Host);
delegate_layer!(Host);
delegate_data_device!(Host);
delegate_registry!(Host);
