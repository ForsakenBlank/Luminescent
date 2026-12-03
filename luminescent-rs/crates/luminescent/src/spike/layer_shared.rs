//! `--spike layer-shared` (fix track F2): the layer-shell host inside the real app's shape.
//!
//! `--spike layer` answers what layer surfaces do; this one answers whether they fit D19: every window of ours is
//! an immediate viewport drawn from the main window's pass, so module state stays plain `&mut`. Here the overlay's
//! surfaces are opened with `Context::show_viewport_immediate` like every other window, but the patched eframe
//! (vendor/eframe, `eframe::external`) hands their drawing to a host that runs on winit's own Wayland connection
//! with eframe's GL context and painter, so textures and widget state are shared. One note is edited from both
//! screens to show the state really is one.
//!
//! The first 16 seconds switch click-through every 4 s (with `LUM_SPIKE_DRIVE=1` the spike clicks by itself in the
//! same instant), 19 to 27 s measure the idle cost, then it is yours until it ends.

use std::cell::RefCell;
use std::ffi::c_void;
use std::num::NonZeroU32;
use std::os::fd::AsRawFd;
use std::ptr::NonNull;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::time::{Duration, Instant};

use eframe::external::{ExternalGl, ExternalViewports};
use glutin::display::GetGlDisplay;
use glutin::context::PossiblyCurrentGlContext;
use glutin::display::GlDisplay;
use glutin::surface::{GlSurface, Surface as GlWindow, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle, RawWindowHandle, WaylandWindowHandle};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::backend::{Backend, WaylandError};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_keyboard::{self, WlKeyboard};
use smithay_client_toolkit::reexports::client::protocol::wl_output::{self, WlOutput};
use smithay_client_toolkit::reexports::client::protocol::wl_pointer::{self, WlPointer};
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop};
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
    Anchor, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure,
};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry, delegate_seat,
    registry_handlers,
};

use lum_platform::process;
use lum_ui::Tokens;

use super::layer::{BAR, Choice, Keys, desktop_name};
use crate::shell::{self, Renderer};

const SWITCH_EVERY: f64 = 4.0;
const SWITCHES_UNTIL: f64 = 16.0;
const IDLE_FROM: f64 = 19.0;
const IDLE_TO: f64 = 27.0;

pub fn run(secs: u64) -> Result<(), String> {
    let secs = secs.max(IDLE_TO as u64 + 1);
    let choice = Choice::from_env();
    println!("SPIKE layer-shared: {} {}", desktop_name(), choice.describe());
    println!(
        "  The overlay as layer surfaces drawn by the app's own pass (D19). Watch for 27 s (keep the mouse"
    );
    println!(
        "  still from 17 s), then try SUPER + drag, typing into the note on either screen, and the toolbar."
    );
    let options =
        shell::native_options(Renderer::Glow, super::window("Luminescent layer spike", [360.0, 160.0]))?;
    let result = eframe::run_native(
        "Luminescent spike",
        options,
        Box::new(move |cc| {
            lum_ui::setup(&cc.egui_ctx, Tokens::dark());
            let display = cc.display_handle().map_err(|e| e.to_string())?;
            let RawDisplayHandle::Wayland(wayland) = display.as_raw() else {
                return Err("this check needs a Wayland session".into());
            };
            let host = SharedHost::new(wayland.display.as_ptr(), &cc.egui_ctx, choice)?;
            eframe::external::set_external_viewports(Some(host.clone()));
            Ok(Box::new(App {
                host,
                note: "One note, both screens.".to_owned(),
                secs: secs as f64,
                started: Instant::now(),
                phase: 0,
                report: None,
            }))
        }),
    );
    eframe::external::set_external_viewports(None);
    result.map_err(|e| e.to_string())
}

struct App {
    host: Rc<SharedHost>,
    note: String,
    secs: f64,
    started: Instant,
    phase: usize,
    report: Option<String>,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let t = self.started.elapsed().as_secs_f64();
        self.host.dispatch();
        // the schedule: click-through on and off, then the idle window, then free play
        let marks: Vec<f64> = (1..=(SWITCHES_UNTIL / SWITCH_EVERY) as usize)
            .map(|n| n as f64 * SWITCH_EVERY)
            .chain([IDLE_FROM - 2.0, IDLE_TO + 0.5, self.secs])
            .collect();
        while self.phase < marks.len() && t >= marks[self.phase] {
            let at = marks[self.phase];
            self.phase += 1;
            let mut host = self.host.state.borrow_mut();
            if at <= SWITCHES_UNTIL {
                let through = !host.through;
                host.set_through(through, t);
            } else if at == IDLE_FROM - 2.0 {
                host.set_through(true, t);
                // sampled from a thread, so no pass of ours falls inside the window
                let painted = self.host.painted.clone();
                let started = self.started;
                let (send, measured) = sync_channel(1);
                std::thread::spawn(move || {
                    let at = |secs: f64| started + Duration::from_secs_f64(secs);
                    std::thread::sleep(at(IDLE_FROM).saturating_duration_since(Instant::now()));
                    let before = (process::sample(), painted.load(Ordering::Relaxed));
                    std::thread::sleep(at(IDLE_TO).saturating_duration_since(Instant::now()));
                    let _ = send.send((before, process::sample(), painted.load(Ordering::Relaxed)));
                });
                host.idle_measure = Some(measured);
            } else if at == IDLE_TO + 0.5 {
                host.end_idle();
                host.manual = true;
                println!("  measured; now try it by hand");
            } else {
                self.report = Some(host.report());
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if let Some(next) = marks.get(self.phase) {
            ctx.request_repaint_after(Duration::from_secs_f64((next - t).max(0.0)));
        }
        let (screens, through) = {
            let host = self.host.state.borrow();
            (
                host.surfaces
                    .iter()
                    .map(|s| (s.viewport_id, s.name.clone(), s.bar_rect()))
                    .collect::<Vec<_>>(),
                host.through,
            )
        };
        ui.label(format!(
            "{} layer surfaces, click-through {}",
            screens.len(),
            if through { "on" } else { "off" }
        ));
        let mut toggle = false;
        for (id, name, bar) in screens {
            let builder = egui::ViewportBuilder::default().with_title(format!("Luminescent overlay {name}"));
            let note = &mut self.note;
            ctx.show_viewport_immediate(id, builder, |ui, _| {
                let tokens = Tokens::of(ui.ctx());
                if !through {
                    lum_ui::widgets::dim::scrim(ui.painter(), ui.ctx().content_rect(), &tokens, 0.35);
                }
                egui::Area::new(egui::Id::unique(("lum-spike-bar", &name))).fixed_pos(bar.min).show(
                    ui.ctx(),
                    |ui| {
                        egui::Frame::window(ui.style()).show(ui, |ui| {
                            ui.set_min_size(bar.size() - egui::vec2(16.0, 16.0));
                            ui.horizontal(|ui| {
                                let label = if through { "Click-through: on" } else { "Click-through: off" };
                                if ui.button(label).clicked() {
                                    toggle = true;
                                }
                                ui.label(format!("{name}, {} characters", note.chars().count()));
                            });
                        });
                    },
                );
                if !through {
                    egui::Window::new("Note")
                        .id(egui::Id::unique(("lum-spike-note", &name)))
                        .default_pos(egui::pos2(bar.min.x, bar.max.y + 24.0))
                        .show(ui.ctx(), |ui| {
                            ui.add(egui::TextEdit::multiline(note).desired_rows(6));
                        });
                }
            });
        }
        if toggle {
            let mut host = self.host.state.borrow_mut();
            if host.manual {
                let through = !host.through;
                host.set_through(through, t);
                ctx.request_repaint();
            }
        }
        self.host.flush();
    }

    fn on_exit(&mut self, _gl: Option<&glow::Context>) {
        if let Some(report) = &self.report {
            print!("{report}");
        }
    }
}

/// The host: our own event queue on winit's Wayland connection, and the surfaces.
struct SharedHost {
    conn: Connection,
    queue: Arc<Mutex<EventQueue<State>>>,
    dispatched: SyncSender<()>,
    /// Wakes the UI thread when an event lands on our queue (see `dispatch`).
    waker: Waker,
    state: RefCell<State>,
    painted: Arc<AtomicU64>,
}

/// A waker that asks egui for a pass, which dispatches our queue.
struct Repaint(egui::Context);

impl Wake for Repaint {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

impl SharedHost {
    fn new(display: *mut c_void, ctx: &egui::Context, choice: Choice) -> Result<Rc<SharedHost>, String> {
        // SAFETY: winit's wl_display lives as long as the event loop, which outlives the app and this host.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
        let qh = queue.handle();
        let mut state = State {
            registry: RegistryState::new(&globals),
            seats: SeatState::new(&globals, &qh),
            outputs: OutputState::new(&globals, &qh),
            compositor: CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?,
            layer_shell: LayerShell::bind(&globals, &qh).map_err(|e| format!("no wlr-layer-shell: {e}"))?,
            fractional: globals.bind(&qh, 1..=1, ()).ok(),
            viewporter: globals.bind(&qh, 1..=1, ()).ok(),
            virtual_pointers: globals.bind(&qh, 1..=2, ()).ok(),
            drive: std::env::var("LUM_SPIKE_DRIVE").is_ok_and(|v| v == "1"),
            qh: qh.clone(),
            ctx: ctx.clone(),
            choice,
            surfaces: Vec::new(),
            pointer: None,
            keyboard: None,
            keys: None,
            focus: None,
            through: false,
            manual: false,
            started: Instant::now(),
            clicks: [0; 3],
            typed: 0,
            idle_measure: None,
            idle: None,
        };
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        state.make_surfaces();
        queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
        println!("  {} screen(s) on winit's connection", state.surfaces.len());
        let queue = Arc::new(Mutex::new(queue));
        let (dispatched, waiting) = sync_channel(1);
        spawn_reader(queue.clone(), waiting, ctx.clone());
        let waker = Waker::from(Arc::new(Repaint(ctx.clone())));
        Ok(Rc::new(SharedHost {
            conn,
            queue,
            dispatched,
            waker,
            state: RefCell::new(state),
            painted: Arc::new(AtomicU64::new(0)),
        }))
    }

    /// Handles what the reader thread read for our queue. Polling (rather than `dispatch_pending`) leaves our waker
    /// on the queue, so the next event that arrives for us, and only that, asks for another pass.
    fn dispatch(&self) {
        let mut state = self.state.borrow_mut();
        let Ok(mut queue) = self.queue.lock() else { return };
        if let Poll::Ready(Err(e)) =
            queue.poll_dispatch_pending(&mut TaskContext::from_waker(&self.waker), &mut state)
        {
            eprintln!("  layer host: {e}");
        }
        let _ = self.dispatched.try_send(());
    }

    fn flush(&self) {
        let _ = self.conn.flush();
    }
}

/// winit's loop reads the socket for its own queue and never wakes egui for ours, so a thread joins in the reading
/// (libwayland lets several threads read one display). What it reads for us goes straight on to our queue, whose
/// waker asks for a pass. `read`'s count is no use for that: libwayland counts `wl_display.delete_id` in it, and
/// EGL makes one of those with every frame it swaps, so waking on it repaints for ever. Only when winit's thread
/// read our events first (libwayland then will not let us prepare a read) does this thread wake the UI itself, and
/// it waits until the UI thread has handled them.
fn spawn_reader(queue: Arc<Mutex<EventQueue<State>>>, dispatched: Receiver<()>, ctx: egui::Context) {
    std::thread::Builder::new()
        .name("lum-layer-reader".to_owned())
        .spawn(move || {
            loop {
                let guard = match queue.lock() {
                    Ok(queue) => queue.prepare_read(),
                    Err(_) => return,
                };
                let Some(guard) = guard else {
                    ctx.request_repaint();
                    if dispatched.recv().is_err() {
                        return;
                    }
                    continue;
                };
                let fd = guard.connection_fd().as_raw_fd();
                let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                // SAFETY: one valid pollfd on the stack for the length of the call.
                let n = unsafe { libc::poll(&mut poll, 1, -1) };
                if n > 0 {
                    match guard.read() {
                        // winit's thread can read the same bytes first; that is no reason to stop
                        Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(e) => {
                            eprintln!("  layer host: stopped reading: {e}");
                            return;
                        }
                        Ok(_) => {}
                    }
                }
            }
        })
        .expect("a thread can be started");
}

impl ExternalViewports for SharedHost {
    fn claims(&self, ids: egui::ViewportIdPair, _: &egui::ViewportBuilder) -> bool {
        self.state.borrow().surfaces.iter().any(|s| s.viewport_id == ids.this)
    }

    fn render(
        &self,
        egui_ctx: &egui::Context,
        mut viewport: egui::ImmediateViewport<'_>,
        gl: &mut dyn FnMut(&mut dyn FnMut(ExternalGl<'_>)),
    ) {
        let id = viewport.ids.this;
        let input = {
            let mut state = self.state.borrow_mut();
            let t = state.started.elapsed().as_secs_f64();
            let Some(s) = state.surfaces.iter_mut().find(|s| s.viewport_id == id) else { return };
            let size = egui::vec2(s.size[0].max(1) as f32, s.size[1].max(1) as f32);
            let mut info = egui::ViewportInfo {
                parent: Some(viewport.ids.parent),
                native_pixels_per_point: Some(s.scale as f32),
                focused: Some(true),
                ..Default::default()
            };
            info.inner_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size));
            egui::RawInput {
                viewport_id: id,
                viewports: std::iter::once((id, info)).collect(),
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events: std::mem::take(&mut s.events),
                time: Some(t),
                focused: true,
                ..Default::default()
            }
        };
        // nothing of ours is borrowed here: the pass can open other viewports
        let mut output = egui_ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
        let prims = egui_ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        let mut textures = std::mem::take(&mut output.textures_delta);
        let mut painted = false;
        gl(&mut |g: ExternalGl<'_>| {
            let mut state = self.state.borrow_mut();
            let Some(s) = state.surfaces.iter_mut().find(|s| s.viewport_id == id) else { return };
            painted = s.paint(g, &prims, output.pixels_per_point, &mut textures).unwrap_or_else(|e| {
                eprintln!("  layer host: {e}");
                false
            });
        });
        if painted {
            self.painted.fetch_add(1, Ordering::Relaxed);
        }
        // eframe sends a viewport's repaints to its window, and ours has none: ask the parent, as eframe does for
        // its own immediate viewports
        if let Some(out) = output.viewport_output.get(&id)
            && out.repaint_delay < Duration::from_secs(3600)
        {
            egui_ctx.request_repaint_after_for(out.repaint_delay, viewport.ids.parent);
        }
        self.flush();
    }
}

/// The idle window's start sample with the layer frames painted by then, and the same pair for its end.
type IdleSamples = ((process::Sample, u64), process::Sample, u64);

/// One screen's overlay surface, kept for as long as the screen is there.
struct Surface {
    viewport_id: egui::ViewportId,
    output: WlOutput,
    name: String,
    window: Option<GlWindow<WindowSurface>>,
    viewport: Option<WpViewport>,
    _fractional: Option<WpFractionalScaleV1>,
    layer: LayerSurface,
    size: [u32; 2],
    scale: f64,
    buffer: [u32; 2],
    configured: bool,
    events: Vec<egui::Event>,
    driver: Option<ZwlrVirtualPointerV1>,
}

impl Surface {
    fn bar_rect(&self) -> egui::Rect {
        let w = self.size[0] as f32;
        egui::Rect::from_min_size(egui::pos2(((w - BAR.x) / 2.0).max(0.0), 24.0), BAR)
    }

    /// Draws a pass into this surface with eframe's context and painter. False when it is not configured yet;
    /// the textures still go to the painter, which every viewport shares.
    fn paint(
        &mut self,
        g: ExternalGl<'_>,
        prims: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
        textures: &mut egui::TexturesDelta,
    ) -> Result<bool, String> {
        if !self.configured || self.size[0] == 0 {
            // nothing is drawn, only the texture changes are made, on whatever surface the context is current
            g.painter.paint_and_update_textures([1, 1], pixels_per_point, &[], textures);
            return Ok(false);
        }
        let buffer = [
            (f64::from(self.size[0]) * self.scale).round() as u32,
            (f64::from(self.size[1]) * self.scale).round() as u32,
        ];
        let (w, h) = (
            NonZeroU32::new(buffer[0].max(1)).expect("max(1)"),
            NonZeroU32::new(buffer[1].max(1)).expect("max(1)"),
        );
        if self.window.is_none() {
            let ptr = NonNull::new(self.layer.wl_surface().id().as_ptr().cast::<c_void>())
                .ok_or("no wl_surface")?;
            let attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(
                RawWindowHandle::Wayland(WaylandWindowHandle::new(ptr)),
                w,
                h,
            );
            // SAFETY: the wl_surface outlives the EGL surface (window is dropped first, see the field order).
            let window = unsafe { g.config.display().create_window_surface(g.config, &attrs) }
                .map_err(|e| e.to_string())?;
            self.window = Some(window);
            self.buffer = buffer;
        }
        let window = self.window.as_ref().expect("made above");
        g.context.make_current(window).map_err(|e| e.to_string())?;
        let _ = window.set_swap_interval(g.context, SwapInterval::DontWait);
        if self.buffer != buffer {
            window.resize(g.context, w, h);
            self.buffer = buffer;
        }
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(self.size[0] as i32, self.size[1] as i32);
        }
        g.painter.clear(buffer, [0.0, 0.0, 0.0, 0.0]);
        g.painter.paint_and_update_textures(buffer, pixels_per_point, prims, textures);
        window.swap_buffers(g.context).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

struct State {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    fractional: Option<WpFractionalScaleManagerV1>,
    viewporter: Option<WpViewporter>,
    virtual_pointers: Option<ZwlrVirtualPointerManagerV1>,
    drive: bool,
    qh: QueueHandle<State>,
    ctx: egui::Context,
    choice: Choice,
    surfaces: Vec<Surface>,
    pointer: Option<WlPointer>,
    keyboard: Option<WlKeyboard>,
    keys: Option<Keys>,
    focus: Option<usize>,
    through: bool,
    manual: bool,
    started: Instant,
    /// Normal, on the toolbar, and leaked (reached us outside the toolbar while click-through).
    clicks: [u32; 3],
    typed: usize,
    idle_measure: Option<Receiver<IdleSamples>>,
    idle: Option<(f64, f64, u64, f64, Option<f64>)>,
}

impl State {
    fn make_surfaces(&mut self) {
        let outputs: Vec<WlOutput> = self.outputs.outputs().collect();
        let qh = self.qh.clone();
        for output in outputs {
            let info = self.outputs.info(&output);
            let name = info.as_ref().and_then(|i| i.name.clone()).unwrap_or_else(|| "screen".to_owned());
            let wl_surface = self.compositor.create_surface(&qh);
            let fractional =
                self.fractional.as_ref().map(|f| f.get_fractional_scale(&wl_surface, &qh, wl_surface.id()));
            let viewport = self.viewporter.as_ref().map(|v| v.get_viewport(&wl_surface, &qh, ()));
            let layer = self.layer_shell.create_layer_surface(
                &qh,
                wl_surface,
                self.choice.layer,
                Some("luminescent-overlay"),
                Some(&output),
            );
            layer.set_anchor(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT);
            layer.set_exclusive_zone(self.choice.exclusive_zone);
            layer.set_keyboard_interactivity(self.choice.keyboard(false));
            layer.commit();
            let driver = match (&self.virtual_pointers, self.drive, self.seats.seats().next()) {
                (Some(manager), true, Some(seat)) if manager.version() >= 2 => {
                    Some(manager.create_virtual_pointer_with_output(Some(&seat), Some(&output), &qh, ()))
                }
                _ => None,
            };
            self.surfaces.push(Surface {
                viewport_id: egui::ViewportId::from_hash_of(("lum-layer", &name)),
                scale: f64::from(info.map_or(1, |i| i.scale_factor)),
                output,
                name,
                window: None,
                viewport,
                _fractional: fractional,
                layer,
                size: [0, 0],
                buffer: [0, 0],
                configured: false,
                events: Vec::new(),
                driver,
            });
        }
    }

    fn index_of(&self, surface: &WlSurface) -> Option<usize> {
        self.surfaces.iter().position(|s| s.layer.wl_surface() == surface)
    }

    fn set_through(&mut self, through: bool, t: f64) {
        self.through = through;
        println!("MODE {} at {t:.3} s", if through { "click-through" } else { "normal" });
        let keyboard = self.choice.keyboard(through);
        for s in &self.surfaces {
            let surface = s.layer.wl_surface();
            if through {
                if let Ok(region) = Region::new(&self.compositor) {
                    let bar = s.bar_rect();
                    region.add(bar.min.x as i32, bar.min.y as i32, bar.width() as i32, bar.height() as i32);
                    surface.set_input_region(Some(region.wl_region()));
                }
            } else {
                surface.set_input_region(None);
            }
            s.layer.set_keyboard_interactivity(keyboard);
            surface.commit();
        }
        if self.drive && !self.manual {
            let ms = (t * 1000.0) as u32;
            for s in &self.surfaces {
                let Some(pointer) = &s.driver else { continue };
                let bar = s.bar_rect();
                for at in
                    [egui::pos2(60.0, s.size[1] as f32 - 60.0), egui::pos2(bar.max.x - 30.0, bar.center().y)]
                {
                    pointer.motion_absolute(ms, at.x as u32, at.y as u32, s.size[0], s.size[1]);
                    pointer.frame();
                    pointer.button(ms, 0x110, wl_pointer::ButtonState::Pressed);
                    pointer.frame();
                    pointer.button(ms, 0x110, wl_pointer::ButtonState::Released);
                    pointer.frame();
                }
            }
        }
    }

    fn end_idle(&mut self) {
        let Some(Ok(((before, painted_before), after, painted))) = self.idle_measure.take().map(|r| r.recv())
        else {
            return;
        };
        let secs = IDLE_TO - IDLE_FROM;
        let cpu = after.cpu.saturating_sub(before.cpu).as_secs_f64() / secs * 100.0;
        let wakeups = match (before.context_switches, after.context_switches) {
            (Some(a), Some(b)) => b.saturating_sub(a) as f64 / secs,
            _ => f64::NAN,
        };
        let rss = after.rss_bytes as f64 / 1_048_576.0;
        let private = after.private_bytes.map(|b| b as f64 / 1_048_576.0);
        self.idle = Some((cpu, wakeups, painted - painted_before, rss, private));
    }

    fn report(&self) -> String {
        let (cpu, wakeups, painted, rss, private) = self.idle.unwrap_or((f64::NAN, f64::NAN, 0, 0.0, None));
        let private = private.map_or("n/a".to_owned(), |p| format!("{p:.0} MB"));
        format!(
            "  clicks caught: {} normal, {} on the toolbar, {} leaked through click-through (must be 0)\n\
             \x20 idle with the surfaces up: {cpu:.2} % CPU, {wakeups:.1} wake-ups a second, {painted} layer frames painted\n\
             \x20 memory: {rss:.0} MB RSS, {private} private; typed {} characters into the shared note\n\
             | layer-shared {} | {} | {cpu:.2} % / {wakeups:.1} / {painted} | {rss:.0} MB |\n",
            self.clicks[0],
            self.clicks[1],
            self.clicks[2],
            self.typed,
            self.choice.describe(),
            if self.clicks[2] == 0 { "click-through exact" } else { "LEAKED" },
        )
    }

    fn wake(&self) {
        self.ctx.request_repaint();
    }
}

impl CompositorHandler for State {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        if self.fractional.is_none()
            && let Some(i) = self.index_of(surface)
        {
            self.surfaces[i].scale = f64::from(factor);
            self.surfaces[i].layer.wl_surface().set_buffer_scale(factor);
            self.wake();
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

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}

    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}

    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: &WlOutput) {}
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        self.surfaces.retain(|s| s.output != output);
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.surfaces.retain(|s| &s.layer != layer);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        if let Some(s) = self.surfaces.iter_mut().find(|s| &s.layer == layer) {
            s.size = [configure.new_size.0, configure.new_size.1];
            s.configured = true;
        }
        self.wake();
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seats
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seats.get_pointer(qh, &seat).ok();
        }
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = Some(seat.get_keyboard(qh, ()));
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

impl PointerHandler for State {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        let modifiers = self.keys.as_ref().map(|k| k.modifiers).unwrap_or_default();
        let t = self.started.elapsed().as_secs_f64();
        for event in events {
            let Some(i) = self.index_of(&event.surface) else { continue };
            let pos = egui::pos2(event.position.0 as f32, event.position.1 as f32);
            let egui_event = match event.kind {
                PointerEventKind::Enter { .. } | PointerEventKind::Motion { .. } => {
                    egui::Event::PointerMoved(pos)
                }
                PointerEventKind::Leave { .. } => egui::Event::PointerGone,
                PointerEventKind::Press { button, .. } | PointerEventKind::Release { button, .. } => {
                    let pressed = matches!(event.kind, PointerEventKind::Press { .. });
                    if pressed {
                        let on_bar = self.surfaces[i].bar_rect().contains(pos);
                        let kind = if on_bar {
                            1
                        } else if self.through {
                            2
                        } else {
                            0
                        };
                        self.clicks[kind] += 1;
                        let what = ["caught", "on the toolbar", "LEAKED"][kind];
                        println!(
                            "CLICK {} at {:.0}, {:.0} at {t:.3} s: {what}",
                            self.surfaces[i].name, pos.x, pos.y
                        );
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
            self.surfaces[i].events.push(egui_event);
        }
        self.wake();
    }
}

impl Dispatch<WlKeyboard, ()> for State {
    fn event(
        state: &mut State,
        _: &WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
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
                    println!("KEYBOARD on {}", state.surfaces[i].name);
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
                    && !text.is_empty()
                    && text.chars().all(|c| !c.is_control())
                {
                    state.typed += text.chars().count();
                    s.events.push(egui::Event::Text(text));
                }
                state.wake();
            }
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, smithay_client_toolkit::reexports::client::backend::ObjectId> for State {
    fn event(
        state: &mut State,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &smithay_client_toolkit::reexports::client::backend::ObjectId,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(s) = state.surfaces.iter_mut().find(|s| &s.layer.wl_surface().id() == surface)
        {
            s.scale = f64::from(scale) / 120.0;
            state.wake();
        }
    }
}

delegate_noop!(State: ignore WpFractionalScaleManagerV1);
delegate_noop!(State: ignore WpViewporter);
delegate_noop!(State: ignore WpViewport);
delegate_noop!(State: ignore ZwlrVirtualPointerManagerV1);
delegate_noop!(State: ignore ZwlrVirtualPointerV1);

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(State);
delegate_output!(State);
delegate_seat!(State);
delegate_pointer!(State);
delegate_layer!(State);
delegate_registry!(State);
