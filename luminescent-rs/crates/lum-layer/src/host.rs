//! The host: an event queue of our own on winit's Wayland connection, the surfaces, the mouse and the keyboard.

use std::cell::RefCell;
use std::ffi::c_void;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::task::{Context as TaskContext, Poll, Wake, Waker};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::external::{ExternalGl, ExternalViewports};
use egui::{ViewportId, ViewportIdPair};
use lum_ui::window::{self, Input, Keyboard, LayerSpec, Screen};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::reexports::client::backend::{Backend, ObjectId, WaylandError};
use smithay_client_toolkit::reexports::client::globals::registry_queue_init;
use smithay_client_toolkit::reexports::client::protocol::wl_keyboard::{self, WlKeyboard};
use smithay_client_toolkit::reexports::client::protocol::wl_output::{self, WlOutput};
use smithay_client_toolkit::reexports::client::protocol::wl_pointer::{self, WlPointer};
use smithay_client_toolkit::reexports::client::protocol::wl_seat::WlSeat;
use smithay_client_toolkit::reexports::client::protocol::wl_surface::WlSurface;
use smithay_client_toolkit::reexports::client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop,
};
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::WpCursorShapeDeviceV1;
use smithay_client_toolkit::reexports::protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1::WpCursorShapeManagerV1;
use smithay_client_toolkit::reexports::protocols::wp::fractional_scale::v1::client::wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1;
use smithay_client_toolkit::reexports::protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::{
    self, WpFractionalScaleV1,
};
use smithay_client_toolkit::reexports::protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_manager_v1::ZwpRelativePointerManagerV1;
use smithay_client_toolkit::reexports::protocols::wp::relative_pointer::zv1::client::zwp_relative_pointer_v1::{
    self, ZwpRelativePointerV1,
};
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::wp_viewport::WpViewport;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure};
use smithay_client_toolkit::{delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_seat, registry_handlers};

use crate::choose::Unused;
use crate::keys::{self, Clip, Keys};
use crate::pointer::{self, Scroll};
use crate::repeat::Repeat;
use crate::surface::Surface;

/// How long `window::focus_layer` holds the keyboard exclusively before going back to "when clicked".
const FOCUS_KICK: Duration = Duration::from_millis(150);

/// The layer-shell host. Make it on the UI thread with winit's `wl_display`, install it with
/// `eframe::external::set_external_viewports`, and call [`Host::begin_pass`] and [`Host::end_pass`] around the
/// root pass that shows every window.
pub struct Host {
    conn: Connection,
    queue: Arc<Mutex<EventQueue<State>>>,
    /// Tells the reader thread the UI thread handled what it read (see `spawn_reader`); None once stopping.
    dispatched: Option<SyncSender<()>>,
    /// Asks the reader thread to stop.
    stop: OwnedFd,
    reader: Option<JoinHandle<()>>,
    /// Wakes the UI thread when an event lands on our queue.
    waker: Waker,
    state: RefCell<State>,
    pastes: Receiver<(ViewportId, String)>,
}

/// A waker that asks egui for a pass, which dispatches our queue.
struct Repaint(egui::Context);

impl Wake for Repaint {
    fn wake(self: Arc<Self>) {
        self.0.request_repaint();
    }
}

impl Host {
    /// Joins winit's Wayland connection. Fails when the desktop has no wlr-layer-shell.
    ///
    /// # Safety
    ///
    /// `display` is winit's `wl_display`, which must outlive the host: drop the host before eframe's event loop.
    pub unsafe fn new(display: *mut c_void, ctx: &egui::Context) -> Result<Rc<Host>, Unused> {
        // SAFETY: the caller promises the display outlives the host, and the reader thread is joined on drop.
        let backend = unsafe { Backend::from_foreign_display(display.cast()) };
        let conn = Connection::from_backend(backend);
        let failed = |e: &dyn std::fmt::Display| Unused::Failed(e.to_string());
        let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| failed(&e))?;
        let qh = queue.handle();
        let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| Unused::NoLayerShell)?;
        let (paste_to, pastes) = channel();
        let mut state = State {
            registry: RegistryState::new(&globals),
            seats: SeatState::new(&globals, &qh),
            outputs: OutputState::new(&globals, &qh),
            globals: Globals {
                compositor: CompositorState::bind(&globals, &qh).map_err(|e| failed(&e))?,
                layer_shell,
                fractional: globals.bind(&qh, 1..=1, ()).ok(),
                viewporter: globals.bind(&qh, 1..=1, ()).ok(),
            },
            cursor_shapes: globals.bind(&qh, 1..=1, ()).ok(),
            relative_pointers: globals.bind(&qh, 1..=1, ()).ok(),
            qh: qh.clone(),
            ctx: ctx.clone(),
            surfaces: Vec::new(),
            pointer: None,
            keyboard: None,
            keys: None,
            key_focus: None,
            repeat: Repeat::default(),
            paste_to,
            outputs_changed: true,
            closed: Vec::new(),
        };
        queue.roundtrip(&mut state).map_err(|e| failed(&e))?;
        let queue = Arc::new(Mutex::new(queue));
        let (dispatched, waiting) = sync_channel(1);
        // SAFETY: a plain eventfd; a valid descriptor is owned below.
        let stop = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if stop < 0 {
            return Err(failed(&std::io::Error::last_os_error()));
        }
        // SAFETY: eventfd returned a new descriptor that nothing else owns.
        let stop = unsafe { OwnedFd::from_raw_fd(stop) };
        let reader =
            spawn_reader(queue.clone(), waiting, stop.as_raw_fd(), ctx.clone()).map_err(|e| failed(&e))?;
        tracing::info!(
            "the overlay is drawn as layers of the desktop ({} screens)",
            state.outputs.outputs().count()
        );
        Ok(Rc::new(Host {
            conn,
            queue,
            dispatched: Some(dispatched),
            stop,
            reader: Some(reader),
            waker: Waker::from(Arc::new(Repaint(ctx.clone()))),
            state: RefCell::new(state),
            pastes,
        }))
    }

    /// Handles what came in since the last pass: the mouse, keys, configures, screens. Polling (rather than
    /// `dispatch_pending`) leaves our waker on the queue, so the next event of ours, and only that, asks for a pass.
    pub fn begin_pass(&self, ctx: &egui::Context) {
        let mut state = self.state.borrow_mut();
        if let Ok(mut queue) = self.queue.lock()
            && let Poll::Ready(Err(e)) =
                queue.poll_dispatch_pending(&mut TaskContext::from_waker(&self.waker), &mut state)
        {
            tracing::warn!("layer host: {e}");
        }
        if let Some(dispatched) = &self.dispatched {
            let _ = dispatched.try_send(());
        }
        while let Ok((id, text)) = self.pastes.try_recv() {
            if let Some(s) = state.surfaces.iter_mut().find(|s| s.id == id) {
                s.events.push(egui::Event::Paste(text));
            }
        }
        if std::mem::take(&mut state.outputs_changed) {
            window::set_host_screens(state.screens());
            // the kinds look the screens up again when they next open
            ctx.request_repaint();
        }
    }

    /// Destroys the surfaces of viewports that did not show this pass (closing destroys: a surface hidden by
    /// attaching no buffer races wlroots' configure and ends the connection), and books the next key repeat.
    pub fn end_pass(&self, ctx: &egui::Context) {
        let mut state = self.state.borrow_mut();
        state.surfaces.retain(|s| s.rendered);
        for id in window::take_layer_focus(ctx) {
            state.focus(id);
        }
        if !state.surfaces.iter().any(|s| Some(s.id) == state.key_focus) {
            state.repeat.stop();
        }
        let now = Instant::now();
        for s in &mut state.surfaces {
            s.rendered = false;
            let unmapped = s.unmapped;
            s.unmapped = !s.has_frame();
            if let Some(until) = s.kicked {
                if unmapped {
                    // the kick counts from the first frame: drawn in software, that can take longer than the kick
                    s.kicked = Some(now + FOCUS_KICK);
                    ctx.request_repaint_after(FOCUS_KICK);
                } else if until <= now {
                    s.end_kick();
                } else {
                    ctx.request_repaint_after(until - now);
                }
            }
        }
        if let Some(next) = state.repeat.next() {
            ctx.request_repaint_after(next.saturating_duration_since(now));
        }
        drop(state);
        let _ = self.conn.flush();
    }

    fn copy(text: String) {
        std::thread::spawn(move || {
            if let Err(e) = lum_platform::clipboard::set_text(&text) {
                tracing::warn!("could not copy: {e}");
            }
        });
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        // the reader must be gone before winit closes the display it reads
        self.dispatched.take();
        let one: u64 = 1;
        // SAFETY: writes eight bytes from a valid u64 to our own eventfd.
        unsafe { libc::write(self.stop.as_raw_fd(), (&raw const one).cast(), 8) };
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
        self.state.borrow_mut().surfaces.clear();
        let _ = self.conn.flush();
        window::set_host_screens(Vec::new());
    }
}

/// winit's loop reads the socket for its own queue and never wakes egui for ours, so a thread joins in the reading
/// (libwayland lets several threads read one display). What it reads for us goes straight on to our queue, whose
/// waker asks for a pass. `read`'s count is no use for that: libwayland counts `wl_display.delete_id` in it, and
/// EGL makes one of those with every frame it swaps, so waking on it repaints for ever. Only when winit's thread
/// read our events first (libwayland then will not let us prepare a read) does this thread wake the UI itself, and
/// it waits until the UI thread has handled them.
fn spawn_reader(
    queue: Arc<Mutex<EventQueue<State>>>,
    dispatched: Receiver<()>,
    stop: i32,
    ctx: egui::Context,
) -> std::io::Result<JoinHandle<()>> {
    std::thread::Builder::new().name("lum-layer-reader".to_owned()).spawn(move || {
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
            let mut polls = [
                libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 },
                libc::pollfd { fd: stop, events: libc::POLLIN, revents: 0 },
            ];
            // SAFETY: two valid pollfds on the stack for the length of the call.
            let n = unsafe { libc::poll(polls.as_mut_ptr(), 2, -1) };
            if polls[1].revents != 0 {
                return;
            }
            if n > 0 {
                match guard.read() {
                    // winit's thread can read the same bytes first; that is no reason to stop
                    Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => {
                        tracing::warn!("layer host: stopped reading: {e}");
                        return;
                    }
                    Ok(_) => {}
                }
            }
        }
    })
}

impl ExternalViewports for Host {
    fn claims(&self, ids: ViewportIdPair, _: &egui::ViewportBuilder) -> bool {
        window::layer_request(&self.state.borrow().ctx, ids.this).is_some()
    }

    fn render(
        &self,
        egui_ctx: &egui::Context,
        mut viewport: egui::ImmediateViewport<'_>,
        gl: &mut dyn FnMut(&mut dyn FnMut(ExternalGl<'_>)),
    ) {
        let ViewportIdPair { this: id, parent } = viewport.ids;
        let Some(spec) = window::layer_request(egui_ctx, id) else { return };
        let zoom = egui_ctx.zoom_factor();
        let (time, max_texture_side) = egui_ctx.input_for(parent, |i| (i.time, i.max_texture_side));
        let input = {
            let mut state = self.state.borrow_mut();
            let i = state.surface_for(id, &spec, zoom);
            let focused = state.key_focus == Some(id);
            if focused {
                state.type_repeats(i);
            }
            let monitor = state.surfaces[i]
                .output
                .as_ref()
                .and_then(|o| state.outputs.info(o))
                .and_then(|info| info.logical_size.map(|(w, h)| egui::vec2(w as f32, h as f32) / zoom));
            let s = &mut state.surfaces[i];
            s.rendered = true;
            let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, s.points(zoom));
            let info = egui::ViewportInfo {
                parent: Some(parent),
                title: viewport.builder.title.clone(),
                events: if std::mem::take(&mut s.close) {
                    vec![egui::ViewportEvent::Close]
                } else {
                    Vec::new()
                },
                native_pixels_per_point: Some(s.scale as f32),
                monitor_size: monitor,
                inner_rect: Some(rect),
                outer_rect: Some(rect),
                minimized: Some(false),
                maximized: Some(false),
                fullscreen: Some(false),
                focused: Some(focused),
                occluded: Some(false),
            };
            // menus and questions keep clear of the bars a surface is spread under
            let room = s.spec.room.unwrap_or(rect).intersect(rect);
            let bars = egui::epaint::MarginF32 {
                left: room.min.x - rect.min.x,
                right: rect.max.x - room.max.x,
                top: room.min.y - rect.min.y,
                bottom: rect.max.y - room.max.y,
            };
            egui::RawInput {
                viewport_id: id,
                safe_area_insets: Some(egui::SafeAreaInsets(bars)),
                viewports: std::iter::once((id, info)).collect(),
                screen_rect: Some(rect),
                max_texture_side: Some(max_texture_side),
                events: std::mem::take(&mut s.events),
                time: Some(time),
                focused,
                ..Default::default()
            }
        };
        // nothing of ours is borrowed here: the pass can open other viewports
        let mut output = egui_ctx.run_ui(input, |ui| (viewport.viewport_ui_cb)(ui));
        let prims = egui_ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        let mut textures = std::mem::take(&mut output.textures_delta);
        gl(&mut |g: ExternalGl<'_>| {
            let mut state = self.state.borrow_mut();
            let Some(s) = state.surfaces.iter_mut().find(|s| s.id == id) else { return };
            if let Err(e) = s.paint(g, &prims, output.pixels_per_point, &mut textures) {
                tracing::warn!("layer host: {e}");
            }
        });
        let mut state = self.state.borrow_mut();
        state.set_cursor(id, output.platform_output.cursor_icon);
        for command in output.platform_output.commands {
            if let egui::OutputCommand::CopyText(text) = command {
                Host::copy(text);
            }
        }
        // no commands to read here: egui hands every immediate viewport's commands to the root pass (the kinds ask
        // for the keyboard with `window::focus_layer`, and close by no longer showing)
        if let Some(out) = output.viewport_output.get(&id) {
            // eframe sends a viewport's repaints to its window, and ours has none: ask the parent, as eframe does
            // for its own immediate viewports
            if out.repaint_delay < Duration::from_secs(3600) {
                egui_ctx.request_repaint_after_for(out.repaint_delay, parent);
            }
        }
        drop(state);
        let _ = self.conn.flush();
    }
}

/// The globals every surface is made with.
pub struct Globals {
    pub compositor: CompositorState,
    pub layer_shell: LayerShell,
    pub fractional: Option<WpFractionalScaleManagerV1>,
    pub viewporter: Option<WpViewporter>,
}

/// The mouse, as `wl_pointer` reports it.
struct Pointer {
    wl: WlPointer,
    shape: Option<WpCursorShapeDeviceV1>,
    relative: Option<ZwpRelativePointerV1>,
    /// The surface under it, and the serial of its enter (setting the cursor needs it).
    over: Option<(ViewportId, u32)>,
    /// What the cursor shows now; None after an enter, so the next pass sets it.
    cursor: Option<egui::CursorIcon>,
    /// Where it is on that surface, in points (a button press says nothing about where).
    pos: egui::Pos2,
    scroll: Scroll,
}

pub struct State {
    registry: RegistryState,
    seats: SeatState,
    outputs: OutputState,
    globals: Globals,
    cursor_shapes: Option<WpCursorShapeManagerV1>,
    relative_pointers: Option<ZwpRelativePointerManagerV1>,
    qh: QueueHandle<State>,
    ctx: egui::Context,
    surfaces: Vec<Surface>,
    pointer: Option<Pointer>,
    keyboard: Option<WlKeyboard>,
    keys: Option<Keys>,
    key_focus: Option<ViewportId>,
    repeat: Repeat,
    paste_to: Sender<(ViewportId, String)>,
    /// A screen came, went or changed since the last pass.
    outputs_changed: bool,
    /// Viewports whose surface the compositor closed: their next pass hears it as a close.
    closed: Vec<ViewportId>,
}

impl State {
    /// The surface for viewport `id`, made or changed to be what `spec` asks; its index.
    fn surface_for(&mut self, id: ViewportId, spec: &LayerSpec, zoom: f32) -> usize {
        let output = self.output_named(&spec.screen);
        if let Some(i) = self.surfaces.iter().position(|s| s.id == id) {
            if !self.surfaces[i].needs_new(spec, output.as_ref()) {
                self.surfaces[i].update(spec, zoom, &self.globals.compositor);
                return i;
            }
            self.surfaces.remove(i);
            self.forget(id);
        }
        let scale =
            output.as_ref().and_then(|o| self.outputs.info(o)).map_or(1.0, |i| f64::from(i.scale_factor));
        let mut surface = Surface::new(&self.globals, &self.qh, id, output, spec.clone(), zoom, scale);
        if let Some(at) = self.closed.iter().position(|c| *c == id) {
            self.closed.remove(at);
            surface.close = true;
        }
        self.surfaces.push(surface);
        self.surfaces.len() - 1
    }

    /// The output with this name. None lets the compositor choose (its focused screen), which is also what a
    /// desktop without output names gets.
    fn output_named(&self, name: &str) -> Option<WlOutput> {
        self.outputs.outputs().find(|o| self.outputs.info(o).and_then(|i| i.name).as_deref() == Some(name))
    }

    /// A surface went: what pointed at it points at nothing.
    fn forget(&mut self, id: ViewportId) {
        if self.key_focus == Some(id) {
            self.key_focus = None;
            self.repeat.stop();
        }
        if let Some(p) = &mut self.pointer
            && p.over.is_some_and(|(over, _)| over == id)
        {
            p.over = None;
        }
    }

    fn index_of(&self, surface: &WlSurface) -> Option<usize> {
        let id = surface.id();
        self.surfaces.iter().position(|s| s.is(&id))
    }

    /// Every screen as the compositor describes it, for desktops whose screens nothing else lists.
    fn screens(&self) -> Vec<Screen> {
        self.outputs
            .outputs()
            .filter_map(|o| self.outputs.info(&o))
            .filter_map(|info| {
                let name = info.name.clone()?;
                let (x, y) = info.logical_position.unwrap_or(info.location);
                let mode = info.modes.iter().find(|m| m.current).map(|m| m.dimensions);
                let (w, h) =
                    info.logical_size.or(mode.map(|(w, h)| (w / info.scale_factor, h / info.scale_factor)))?;
                let scale = mode.map_or(info.scale_factor as f32, |(mw, _)| mw as f32 / w.max(1) as f32);
                let rect =
                    egui::Rect::from_min_size(egui::pos2(x as f32, y as f32), egui::vec2(w as f32, h as f32));
                Some(Screen::new(name, rect).with_scale(scale))
            })
            .collect()
    }

    /// Types the held key again if it is due, as a window's toolkit does.
    fn type_repeats(&mut self, i: usize) {
        let (Some(keys), Some(key)) = (&self.keys, self.repeat.due(Instant::now())) else { return };
        let (egui_key, text) = keys.press(key);
        let modifiers = keys.modifiers;
        let s = &mut self.surfaces[i];
        if let Some(k) = egui_key {
            s.events.push(egui::Event::Key {
                key: k,
                physical_key: None,
                pressed: true,
                repeat: true,
                modifiers,
            });
        }
        if keys::typed(&text, modifiers) {
            s.events.push(egui::Event::Text(text));
        }
    }

    /// Shows egui's cursor while the mouse is over this viewport's surface.
    fn set_cursor(&mut self, id: ViewportId, icon: egui::CursorIcon) {
        let Some(p) = &mut self.pointer else { return };
        let Some((over, serial)) = p.over else { return };
        if over != id || p.cursor == Some(icon) {
            return;
        }
        p.cursor = Some(icon);
        match pointer::shape_of(icon) {
            None => p.wl.set_cursor(serial, None, 0, 0),
            Some(shape) => {
                if let Some(device) = &p.shape {
                    device.set_shape(serial, shape);
                }
            }
        }
    }

    /// `window::focus_layer`: a layer surface can not take the keyboard by itself, so one that takes it when
    /// clicked holds it exclusively for a moment, which gives it the focus, then goes back to "when clicked".
    fn focus(&mut self, id: ViewportId) {
        let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id) else { return };
        if s.spec.keyboard == Keyboard::OnDemand && s.spec.input != Input::Through {
            s.kick(Instant::now() + FOCUS_KICK);
            self.ctx.request_repaint_after(FOCUS_KICK);
        }
    }

    fn zoom(&self) -> f32 {
        self.ctx.zoom_factor()
    }

    fn push_pointer(&mut self, event: egui::Event) {
        let Some((id, _)) = self.pointer.as_ref().and_then(|p| p.over) else { return };
        if let Some(s) = self.surfaces.iter_mut().find(|s| s.id == id) {
            s.events.push(event);
        }
    }

    fn flush_scroll(&mut self) {
        let Some(p) = &mut self.pointer else { return };
        let scroll = std::mem::take(&mut p.scroll);
        let modifiers = self.keys.as_ref().map(|k| k.modifiers).unwrap_or_default();
        if let Some(event) = scroll.event(self.zoom(), modifiers) {
            self.push_pointer(event);
        }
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
        if self.globals.fractional.is_none()
            && let Some(i) = self.index_of(surface)
        {
            self.surfaces[i].scale = f64::from(factor);
            self.surfaces[i].layer.wl_surface().set_buffer_scale(factor);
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

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed = true;
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlOutput) {
        self.outputs_changed = true;
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, output: WlOutput) {
        let gone: Vec<ViewportId> =
            self.surfaces.iter().filter(|s| s.output.as_ref() == Some(&output)).map(|s| s.id).collect();
        self.surfaces.retain(|s| s.output.as_ref() != Some(&output));
        for id in gone {
            self.forget(id);
        }
        self.outputs_changed = true;
    }
}

impl LayerShellHandler for State {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        // the compositor took it away (its screen went, say): its viewport hears it as a close, and gets a new
        // surface if it keeps showing
        let Some(i) = self.surfaces.iter().position(|s| &s.layer == layer) else { return };
        let id = self.surfaces.remove(i).id;
        self.forget(id);
        self.closed.push(id);
        self.ctx.request_repaint();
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
            let wl = seat.get_pointer(qh, ());
            let shape = self.cursor_shapes.as_ref().map(|m| m.get_pointer(&wl, qh, ()));
            let relative = self.relative_pointers.as_ref().map(|m| m.get_relative_pointer(&wl, qh, ()));
            self.pointer = Some(Pointer {
                wl,
                shape,
                relative,
                over: None,
                cursor: None,
                pos: egui::Pos2::ZERO,
                scroll: Scroll::default(),
            });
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
        if capability == Capability::Pointer
            && let Some(p) = self.pointer.take()
        {
            if let Some(shape) = p.shape {
                shape.destroy();
            }
            if let Some(relative) = p.relative {
                relative.destroy();
            }
            if p.wl.version() >= 3 {
                p.wl.release();
            }
        }
        if capability == Capability::Keyboard
            && let Some(k) = self.keyboard.take()
        {
            if k.version() >= 3 {
                k.release();
            }
            self.key_focus = None;
            self.repeat.stop();
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl Dispatch<WlPointer, ()> for State {
    fn event(
        state: &mut State,
        wl: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let zoom = state.zoom();
        let at = |x: f64, y: f64| egui::pos2(x as f32 / zoom, y as f32 / zoom);
        let modifiers = state.keys.as_ref().map(|k| k.modifiers).unwrap_or_default();
        match event {
            wl_pointer::Event::Enter { serial, surface, surface_x, surface_y } => {
                let over = state.index_of(&surface).map(|i| (state.surfaces[i].id, serial));
                let pos = at(surface_x, surface_y);
                if let Some(p) = &mut state.pointer {
                    p.over = over;
                    p.cursor = None;
                    p.pos = pos;
                }
                state.push_pointer(egui::Event::PointerMoved(pos));
            }
            wl_pointer::Event::Leave { .. } => {
                state.push_pointer(egui::Event::PointerGone);
                if let Some(p) = &mut state.pointer {
                    p.over = None;
                }
            }
            wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                let pos = at(surface_x, surface_y);
                if let Some(p) = &mut state.pointer {
                    p.pos = pos;
                }
                state.push_pointer(egui::Event::PointerMoved(pos));
            }
            wl_pointer::Event::Button { button: code, state: pressed, .. } => {
                let pressed = pressed == WEnum::Value(wl_pointer::ButtonState::Pressed);
                let Some(pos) = state.pointer.as_ref().map(|p| p.pos) else { return };
                if pressed {
                    // the code as it is: egui folds the side buttons together and drops the ones past them
                    let logo = state.keys.as_ref().is_some_and(|k| k.logo);
                    lum_ui::window::note_raw_button(code, logo);
                }
                let Some(button) = pointer::button_of(code) else {
                    // still a pass, so a recorder that waits for a button hears it
                    state.push_pointer(egui::Event::PointerMoved(pos));
                    return;
                };
                state.push_pointer(egui::Event::PointerButton { pos, button, pressed, modifiers });
            }
            wl_pointer::Event::Axis { axis, value, .. } => {
                if let Some(p) = &mut state.pointer {
                    let i = usize::from(axis == WEnum::Value(wl_pointer::Axis::VerticalScroll));
                    p.scroll.absolute[i] += value;
                }
                if wl.version() < 5 {
                    state.flush_scroll();
                }
            }
            wl_pointer::Event::AxisDiscrete { axis, discrete } => {
                if let Some(p) = &mut state.pointer {
                    let i = usize::from(axis == WEnum::Value(wl_pointer::Axis::VerticalScroll));
                    p.scroll.discrete[i] += discrete;
                }
            }
            wl_pointer::Event::AxisValue120 { axis, value120 } => {
                if let Some(p) = &mut state.pointer {
                    let i = usize::from(axis == WEnum::Value(wl_pointer::Axis::VerticalScroll));
                    p.scroll.v120[i] += value120;
                }
            }
            wl_pointer::Event::Frame => state.flush_scroll(),
            _ => {}
        }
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
            wl_keyboard::Event::RepeatInfo { rate, delay } => state.repeat.set_rate(rate, delay),
            wl_keyboard::Event::Enter { surface, .. } => {
                state.key_focus = state.index_of(&surface).map(|i| state.surfaces[i].id);
            }
            wl_keyboard::Event::Leave { .. } => {
                state.key_focus = None;
                state.repeat.stop();
                lum_ui::window::note_logo_on_layer(false);
            }
            wl_keyboard::Event::Modifiers { mods_depressed, mods_latched, mods_locked, group, .. } => {
                let Some(keys) = &mut state.keys else { return };
                keys.update(mods_depressed, mods_latched, mods_locked, group);
                let modifiers = keys.modifiers;
                lum_ui::window::note_logo_on_layer(keys.logo);
                // egui keeps the modifiers from this event; the surface with the keys and the one under the mouse
                // both need them (Shift + click)
                let over = state.pointer.as_ref().and_then(|p| p.over).map(|(id, _)| id);
                for s in &mut state.surfaces {
                    if Some(s.id) == state.key_focus || Some(s.id) == over {
                        s.events.push(egui::Event::ModifiersChanged(modifiers));
                    }
                }
            }
            wl_keyboard::Event::Key { key, state: key_state, .. } => {
                let (Some(keys), Some(id)) = (&mut state.keys, state.key_focus) else { return };
                let Some(s) = state.surfaces.iter_mut().find(|s| s.id == id) else { return };
                let pressed = key_state == WEnum::Value(wl_keyboard::KeyState::Pressed);
                let (typed, text, composed) = if pressed {
                    keys.press_composed(key)
                } else {
                    let (typed, text) = keys.press(key);
                    (typed, text, false)
                };
                let plain = keys.plain(key).filter(|_| !composed);
                // Shift+2 types a character egui has no key for: it is still the 2 key, as winit says it
                let egui_key = typed.or(plain);
                let modifiers = keys.modifiers;
                if !pressed {
                    state.repeat.release(key);
                } else if keys.repeats(key) {
                    state.repeat.press(key, Instant::now());
                } else {
                    state.repeat.stop();
                }
                if pressed && let Some(clip) = egui_key.and_then(|k| keys::clipboard_shortcut(k, modifiers)) {
                    match clip {
                        Clip::Copy => s.events.push(egui::Event::Copy),
                        Clip::Cut => s.events.push(egui::Event::Cut),
                        Clip::Paste => {
                            // reading the clipboard can wait on another program: never on the UI thread
                            let (send, ctx) = (state.paste_to.clone(), state.ctx.clone());
                            std::thread::spawn(move || {
                                // with nothing to paste as well: the Automation page has nodes of its own to paste
                                let text = lum_platform::clipboard::text().unwrap_or_default();
                                let _ = send.send((id, text));
                                ctx.request_repaint();
                            });
                        }
                    }
                    return;
                }
                if let Some(k) = egui_key {
                    s.events.push(egui::Event::Key {
                        key: k,
                        physical_key: plain,
                        pressed,
                        repeat: false,
                        modifiers,
                    });
                }
                if pressed && keys::typed(&text, modifiers) {
                    s.events.push(egui::Event::Text(text));
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<WpFractionalScaleV1, ObjectId> for State {
    fn event(
        state: &mut State,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &ObjectId,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event
            && let Some(s) = state.surfaces.iter_mut().find(|s| s.is(surface))
        {
            s.scale = f64::from(scale) / 120.0;
        }
    }
}

delegate_noop!(State: ignore WpFractionalScaleManagerV1);
delegate_noop!(State: ignore WpViewporter);
delegate_noop!(State: ignore WpViewport);
delegate_noop!(State: ignore WpCursorShapeManagerV1);
delegate_noop!(State: ignore WpCursorShapeDeviceV1);
delegate_noop!(State: ignore ZwpRelativePointerManagerV1);

/// The mouse's own movement, as egui's `MouseMoved` in points, with the acceleration the cursor gets. A panel
/// held by its header follows it: the place on the surface is no good for that, as Sway measures it from where
/// the surface was when the button went down while other desktops measure it from where the surface is now.
impl Dispatch<ZwpRelativePointerV1, ()> for State {
    fn event(
        state: &mut State,
        _: &ZwpRelativePointerV1,
        event: zwp_relative_pointer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let zwp_relative_pointer_v1::Event::RelativeMotion { dx, dy, .. } = event {
            let zoom = state.zoom();
            state.push_pointer(egui::Event::MouseMoved(egui::vec2(dx as f32 / zoom, dy as f32 / zoom)));
        }
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(State);
delegate_output!(State);
delegate_seat!(State);
delegate_layer!(State);
delegate_registry!(State);
