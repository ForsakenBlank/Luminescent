//! One layer surface: made for a viewport that asked for it, changed as its request changes, drawn with eframe's
//! GL context, destroyed when the viewport stops showing.

use std::ffi::c_void;
use std::num::NonZeroU32;
use std::ptr::NonNull;

use eframe::external::ExternalGl;
use glutin::context::PossiblyCurrentGlContext;
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{
    GlSurface, Surface as GlWindow, SurfaceAttributesBuilder, SwapInterval, WindowSurface,
};
use lum_ui::window::{Input, Keyboard, Layer, LayerSpec, Place};
use raw_window_handle::{RawWindowHandle, WaylandWindowHandle};
use smithay_client_toolkit::compositor::{CompositorState, Region};
use smithay_client_toolkit::reexports::client::Proxy;
use smithay_client_toolkit::reexports::client::backend::ObjectId;
use smithay_client_toolkit::reexports::client::protocol::wl_output::WlOutput;
use smithay_client_toolkit::reexports::protocols::wp::fractional_scale::v1::client::wp_fractional_scale_v1::WpFractionalScaleV1;
use smithay_client_toolkit::reexports::protocols::wp::viewporter::client::wp_viewport::WpViewport;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shell::wlr_layer::{self, Anchor, KeyboardInteractivity, LayerSurface};

use crate::host::{Globals, State};

/// Every surface of ours has this namespace, for the desktop's layer rules.
pub const NAMESPACE: &str = "luminescent-overlay";

/// The namespace of a surface that asks for blur: a namespace is all a layer rule can match, and blurring every
/// surface would frost the panels and cards too, which their windows never were.
fn namespace(blur: bool) -> &'static str {
    if blur { lum_platform::desktop::BLUR_NAMESPACE } else { NAMESPACE }
}

pub struct Surface {
    /// The EGL surface goes before the wl_surface it draws on (see `Drop`).
    window: Option<GlWindow<WindowSurface>>,
    viewport: Option<WpViewport>,
    fractional: Option<WpFractionalScaleV1>,
    pub layer: LayerSurface,
    pub id: egui::ViewportId,
    pub output: Option<WlOutput>,
    /// What was asked for, as it is applied now.
    pub spec: LayerSpec,
    /// egui's zoom when the sizes and the input region were set (points times zoom are surface pixels).
    zoom: f32,
    /// In surface (logical) pixels, as the compositor configured it.
    pub size: [u32; 2],
    /// Real pixels per surface pixel.
    pub scale: f64,
    buffer: [u32; 2],
    pub configured: bool,
    /// Mouse and keys for its next pass.
    pub events: Vec<egui::Event>,
    /// The compositor closed it, or the module asked: its next pass says so, as a window's close button would.
    pub close: bool,
    /// Drawn in this root pass; a surface that was not is destroyed when the pass ends.
    pub rendered: bool,
    /// Holding the keyboard exclusively until then, for `window::focus_layer`.
    pub kicked: Option<std::time::Instant>,
    /// Not drawn yet, or drawn for the first time in this pass: the compositor has not mapped it, and it only
    /// gives the keyboard to mapped surfaces.
    pub unmapped: bool,
}

impl Surface {
    pub fn new(
        globals: &Globals,
        qh: &smithay_client_toolkit::reexports::client::QueueHandle<State>,
        id: egui::ViewportId,
        output: Option<WlOutput>,
        spec: LayerSpec,
        zoom: f32,
        scale: f64,
    ) -> Surface {
        let wl_surface = globals.compositor.create_surface(qh);
        // fractional scaling needs both: the preferred scale, and a viewport to map the bigger buffer back down
        let (fractional, viewport) = match (&globals.fractional, &globals.viewporter) {
            (Some(f), Some(v)) => (
                Some(f.get_fractional_scale(&wl_surface, qh, wl_surface.id())),
                Some(v.get_viewport(&wl_surface, qh, ())),
            ),
            _ => (None, None),
        };
        let layer = globals.layer_shell.create_layer_surface(
            qh,
            wl_surface,
            layer_of(spec.layer),
            Some(namespace(spec.blur)),
            output.as_ref(),
        );
        let surface = Surface {
            window: None,
            viewport,
            fractional,
            layer,
            id,
            output,
            spec: spec.clone(),
            zoom,
            size: [0, 0],
            scale: if globals.fractional.is_some() { scale } else { scale.round().max(1.0) },
            buffer: [0, 0],
            configured: false,
            events: Vec::new(),
            close: false,
            rendered: false,
            kicked: None,
            unmapped: true,
        };
        surface.set_place();
        surface.layer.set_exclusive_zone(spec.zone);
        surface.layer.set_keyboard_interactivity(keyboard_of(spec.keyboard));
        surface.set_input(&globals.compositor);
        if surface.fractional.is_none() {
            surface.layer.wl_surface().set_buffer_scale(surface.scale as i32);
        }
        // the first commit has no buffer: it asks the compositor for a size, which comes in a configure
        surface.layer.commit();
        surface
    }

    /// Whether `spec` needs a new surface rather than a change to this one (another screen, layer or namespace).
    pub fn needs_new(&self, spec: &LayerSpec, output: Option<&WlOutput>) -> bool {
        self.spec.layer != spec.layer || self.spec.blur != spec.blur || self.output.as_ref() != output
    }

    /// Makes the surface what `spec` asks now. Every change is committed at once, so a new input region holds
    /// from the next click, not from the next frame.
    pub fn update(&mut self, spec: &LayerSpec, zoom: f32, compositor: &CompositorState) {
        let zoomed = self.zoom != zoom;
        let mut changed = false;
        self.zoom = zoom;
        if self.spec.place != spec.place || zoomed {
            self.spec.place = spec.place;
            self.set_place();
            changed = true;
        }
        if self.spec.zone != spec.zone {
            self.spec.zone = spec.zone;
            self.layer.set_exclusive_zone(spec.zone);
            changed = true;
        }
        if self.spec.keyboard != spec.keyboard {
            self.spec.keyboard = spec.keyboard;
            self.kicked = None;
            self.layer.set_keyboard_interactivity(keyboard_of(spec.keyboard));
            changed = true;
        }
        self.spec.aside = spec.aside;
        self.spec.room = spec.room;
        if self.spec.input != spec.input || zoomed {
            self.spec.input = spec.input.clone();
            self.set_input(compositor);
            changed = true;
        }
        if changed {
            self.layer.commit();
        }
    }

    fn set_place(&self) {
        let (anchor, size, margin) = placement(self.spec.place, self.zoom);
        self.layer.set_anchor(anchor);
        self.layer.set_size(size[0], size[1]);
        self.layer.set_margin(margin[0], margin[1], margin[2], margin[3]);
    }

    fn set_input(&self, compositor: &CompositorState) {
        let surface = self.layer.wl_surface();
        match region_rects(&self.spec.input, self.zoom) {
            None => surface.set_input_region(None),
            Some(rects) => {
                let Ok(region) = Region::new(compositor) else { return };
                for [x, y, w, h] in rects {
                    region.add(x, y, w, h);
                }
                surface.set_input_region(Some(region.wl_region()));
            }
        }
    }

    /// Takes the keyboard until `until` (see `State::focus`).
    pub fn kick(&mut self, until: std::time::Instant) {
        self.kicked = Some(until);
        self.layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
        self.layer.commit();
    }

    pub fn has_frame(&self) -> bool {
        self.window.is_some()
    }

    pub fn end_kick(&mut self) {
        if self.kicked.take().is_some() {
            self.layer.set_keyboard_interactivity(keyboard_of(self.spec.keyboard));
            self.layer.commit();
        }
    }

    /// The surface's size in egui points. Until the compositor has said, a placed surface is the size it asked
    /// for: cards and warnings measure their height in the width they are given, and 1 point wide wraps every
    /// word onto a line of its own.
    pub fn points(&self, zoom: f32) -> egui::Vec2 {
        points(self.configured.then_some(self.size), self.spec.place, zoom)
    }

    pub fn is(&self, surface: &ObjectId) -> bool {
        &self.layer.wl_surface().id() == surface
    }

    /// Draws a pass into this surface with eframe's context and painter. False when it is not configured yet;
    /// the texture changes still go to the painter, which every viewport shares.
    pub fn paint(
        &mut self,
        g: ExternalGl<'_>,
        prims: &[egui::ClippedPrimitive],
        pixels_per_point: f32,
        textures: &mut egui::TexturesDelta,
    ) -> Result<bool, String> {
        if !self.configured || self.size[0] == 0 || self.size[1] == 0 {
            g.painter.paint_and_update_textures([1, 1], pixels_per_point, &[], textures);
            return Ok(false);
        }
        let buffer = [
            (f64::from(self.size[0]) * self.scale).round() as u32,
            (f64::from(self.size[1]) * self.scale).round() as u32,
        ];
        let (w, h) = (
            NonZeroU32::new(buffer[0].max(1)).expect("at least 1"),
            NonZeroU32::new(buffer[1].max(1)).expect("at least 1"),
        );
        if self.window.is_none() {
            let ptr = NonNull::new(self.layer.wl_surface().id().as_ptr().cast::<c_void>())
                .ok_or("no wl_surface")?;
            let attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(
                RawWindowHandle::Wayland(WaylandWindowHandle::new(ptr)),
                w,
                h,
            );
            // SAFETY: the wl_surface outlives the EGL surface, which `Drop` destroys first.
            let window = unsafe { g.config.display().create_window_surface(g.config, &attrs) }
                .map_err(|e| e.to_string())?;
            self.window = Some(window);
            self.buffer = buffer;
        }
        let window = self.window.as_ref().expect("made above");
        g.context.make_current(window).map_err(|e| e.to_string())?;
        // nothing of ours animates on its own, and a swap that waits for the compositor would hold up eframe's pass
        let _ = window.set_swap_interval(g.context, SwapInterval::DontWait);
        if self.buffer != buffer {
            window.resize(g.context, w, h);
            self.buffer = buffer;
        }
        if let Some(viewport) = &self.viewport {
            viewport.set_destination(self.size[0] as i32, self.size[1] as i32);
        }
        g.painter.clear(buffer, [0.0, 0.0, 0.0, 0.0]);
        let prims = if self.spec.aside { &[] } else { prims };
        g.painter.paint_and_update_textures(buffer, pixels_per_point, prims, textures);
        window.swap_buffers(g.context).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // EGL first, then the helper objects; the layer surface and its wl_surface go with the fields
        self.window.take();
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
        if let Some(fractional) = self.fractional.take() {
            fractional.destroy();
        }
    }
}

fn layer_of(layer: Layer) -> wlr_layer::Layer {
    match layer {
        Layer::Top => wlr_layer::Layer::Top,
        Layer::Overlay => wlr_layer::Layer::Overlay,
    }
}

fn keyboard_of(keyboard: Keyboard) -> KeyboardInteractivity {
    match keyboard {
        Keyboard::None => KeyboardInteractivity::None,
        Keyboard::OnDemand => KeyboardInteractivity::OnDemand,
        Keyboard::Exclusive => KeyboardInteractivity::Exclusive,
    }
}

/// The anchor, size and margins (top, right, bottom, left) in surface pixels for a place given in points. A
/// cover surface is anchored to every edge with no size, so the compositor makes it as big as the screen allows.
pub fn placement(place: Place, zoom: f32) -> (Anchor, [u32; 2], [i32; 4]) {
    match place {
        Place::Cover => (Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT, [0, 0], [0; 4]),
        Place::At(rect) => {
            let px = |v: f32| (v * zoom).round();
            let size = [px(rect.width()).max(1.0) as u32, px(rect.height()).max(1.0) as u32];
            (Anchor::TOP | Anchor::LEFT, size, [px(rect.min.y) as i32, 0, 0, px(rect.min.x) as i32])
        }
    }
}

/// The size in points for a surface `size` pixels big (None before its first configure).
pub fn points(size: Option<[u32; 2]>, place: Place, zoom: f32) -> egui::Vec2 {
    match (size, place) {
        (None, Place::At(rect)) => rect.size(),
        (size, _) => {
            let [w, h] = size.unwrap_or([0, 0]);
            egui::vec2(w.max(1) as f32, h.max(1) as f32) / zoom
        }
    }
}

/// The input region as rects (x, y, width, height) in surface pixels, grown to whole pixels; None takes the mouse
/// everywhere, an empty list nowhere.
pub fn region_rects(input: &Input, zoom: f32) -> Option<Vec<[i32; 4]>> {
    match input {
        Input::Whole => None,
        Input::Through => Some(Vec::new()),
        Input::Rects(rects) => Some(
            rects
                .iter()
                .filter(|r| r.is_positive())
                .map(|r| {
                    let (x0, y0) = ((r.min.x * zoom).floor() as i32, (r.min.y * zoom).floor() as i32);
                    let (x1, y1) = ((r.max.x * zoom).ceil() as i32, (r.max.y * zoom).ceil() as i32);
                    [x0, y0, x1 - x0, y1 - y0]
                })
                .collect(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Rect, pos2, vec2};

    #[test]
    fn a_cover_surface_is_anchored_everywhere_and_sized_by_the_compositor() {
        let (anchor, size, margin) = placement(Place::Cover, 1.0);
        assert!(anchor.contains(Anchor::TOP | Anchor::BOTTOM | Anchor::LEFT | Anchor::RIGHT));
        assert_eq!((size, margin), ([0, 0], [0; 4]));
    }

    #[test]
    fn a_placed_surface_is_moved_by_its_margins() {
        let hud = Place::At(Rect::from_min_size(pos2(12.0, 20.0), vec2(180.5, 64.0)));
        let (anchor, size, margin) = placement(hud, 1.0);
        assert_eq!(anchor, Anchor::TOP | Anchor::LEFT);
        assert_eq!((size, margin), ([181, 64], [20, 0, 0, 12]));
        let (_, size, margin) = placement(hud, 2.0);
        assert_eq!((size, margin), ([361, 128], [40, 0, 0, 24]), "points times egui's zoom");
    }

    #[test]
    fn a_placed_surface_is_its_own_size_until_configured() {
        let card = Place::At(Rect::from_min_size(pos2(40.0, 16.0), vec2(360.0, 64.0)));
        assert_eq!(points(None, card, 1.5), vec2(360.0, 64.0));
        assert_eq!(points(Some([540, 96]), card, 1.5), vec2(360.0, 64.0));
        assert_eq!(points(Some([720, 120]), card, 1.5), vec2(480.0, 80.0), "what the compositor gave");
        assert_eq!(points(None, Place::Cover, 1.0), vec2(1.0, 1.0), "a cover surface waits for its size");
    }

    #[test]
    fn input_regions_in_whole_pixels() {
        assert_eq!(region_rects(&Input::Whole, 1.0), None);
        assert_eq!(region_rects(&Input::Through, 1.0), Some(vec![]));
        let strip = Rect::from_min_max(pos2(10.4, 5.0), pos2(99.6, 41.2));
        let empty = Rect::from_min_size(pos2(1.0, 1.0), vec2(0.0, 5.0));
        assert_eq!(region_rects(&Input::Rects(vec![strip, empty]), 1.0), Some(vec![[10, 5, 90, 37]]));
    }
}
