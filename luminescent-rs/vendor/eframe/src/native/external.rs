//! Luminescent's change to eframe: let the app draw some immediate viewports itself.
//!
//! Luminescent shows its overlay windows as wlr-layer-shell surfaces on Wayland (window binds such as Hyprland's
//! SUPER + drag can not move those, and their input region is set and committed at once). winit has no layer-shell,
//! so the app runs a small host of its own on winit's Wayland connection. Those viewports are still opened with
//! `Context::show_viewport_immediate`, so egui keeps their state and they share this context's textures; this hook
//! hands their drawing to the host, with eframe's GL context and painter.
//!
//! The rest of eframe is unchanged; `luminescent-rs/vendor/README.md` says how to carry this over to a new version.

use std::cell::RefCell;
use std::rc::Rc;

/// What the app's host gets to draw a viewport with: eframe's GL config and context (current on the root window or
/// on nothing; make it current on your own surface) and the painter every viewport shares.
pub struct ExternalGl<'a> {
    /// The config every surface of this context must be made with.
    pub config: &'a glutin::config::Config,
    /// The one GL context; make it current on your surface before painting.
    pub context: &'a glutin::context::PossiblyCurrentContext,
    /// The painter with every texture of this egui context.
    pub painter: &'a mut egui_glow::Painter,
}

/// An app's own drawing of some immediate viewports.
pub trait ExternalViewports {
    /// True for the viewports the app draws itself; the rest get eframe's windows as before.
    fn claims(&self, ids: egui::ViewportIdPair, builder: &egui::ViewportBuilder) -> bool;

    /// Draws a claimed viewport: run its pass with `egui_ctx.run_ui` (holding nothing the pass might need, because
    /// it can open other viewports), then call `gl` once to paint it.
    fn render(
        &self,
        egui_ctx: &egui::Context,
        viewport: egui::ImmediateViewport<'_>,
        gl: &mut dyn FnMut(&mut dyn FnMut(ExternalGl<'_>)),
    );
}

thread_local! {
    static EXTERNAL: RefCell<Option<Rc<dyn ExternalViewports>>> = const { RefCell::new(None) };
}

/// Installs the app's drawing for the viewports it claims, on this (the UI) thread. Only the glow renderer asks.
pub fn set_external_viewports(external: Option<Rc<dyn ExternalViewports>>) {
    EXTERNAL.with(|e| *e.borrow_mut() = external);
}

pub(crate) fn claiming(viewport: &egui::ImmediateViewport<'_>) -> Option<Rc<dyn ExternalViewports>> {
    EXTERNAL
        .with(|e| e.borrow().clone())
        .filter(|e| e.claims(viewport.ids, &viewport.builder))
}

// Luminescent: mouse buttons as the system numbers them, for the keybind recorder. egui-winit maps Back and
// Forward to Extra1 and Extra2 and drops every other button, so the codes are kept here before it does.
thread_local! {
    static RAW_BUTTONS: RefCell<Vec<(u32, bool)>> = const { RefCell::new(Vec::new()) };
    static LOGO: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// Luminescent: notes a window's button press (and whether SUPER is held) for `take_raw_buttons`.
pub(crate) fn note_window_event(event: &winit::event::WindowEvent) {
    use winit::event::{ElementState, MouseButton, WindowEvent};
    match event {
        WindowEvent::ModifiersChanged(m) => LOGO.with(|l| l.set(m.state().super_key())),
        WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
            // winit's Wayland backend folds BTN_SIDE and BTN_BACK into Back, BTN_EXTRA and BTN_FORWARD into
            // Forward: those come back as the side and extra codes, Hyprland's mouse:275 and mouse:276
            let code = match button {
                MouseButton::Left => 0x110,
                MouseButton::Right => 0x111,
                MouseButton::Middle => 0x112,
                MouseButton::Back => 0x113,
                MouseButton::Forward => 0x114,
                MouseButton::Other(n) => u32::from(*n),
            };
            let logo = LOGO.with(std::cell::Cell::get);
            RAW_BUTTONS.with(|b| {
                let mut b = b.borrow_mut();
                if b.len() >= 8 {
                    b.remove(0);
                }
                b.push((code, logo));
            });
        }
        _ => {}
    }
}

/// Luminescent: the mouse button presses noted since the last call: (Linux input code, SUPER held).
pub fn take_raw_buttons() -> Vec<(u32, bool)> {
    RAW_BUTTONS.with(|b| std::mem::take(&mut *b.borrow_mut()))
}

/// Luminescent: whether SUPER is held in one of eframe's windows.
pub fn logo_held() -> bool {
    LOGO.with(std::cell::Cell::get)
}
