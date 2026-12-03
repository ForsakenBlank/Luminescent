//! The layer-shell host's life in the app (fix track F3, decision D83): made when the setting is on, the renderer
//! is glow and the desktop is Wayland with wlr-layer-shell; dropped when the setting goes off. With no host every
//! overlay window is an eframe window as before, and nothing of the host runs.

#[cfg(target_os = "linux")]
pub use linux::Layers;

#[cfg(not(target_os = "linux"))]
pub use other::Layers;

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::c_void;
    use std::rc::Rc;

    use lum_layer::Host;
    use lum_layer::choose::{self, Unused};
    use raw_window_handle::RawDisplayHandle;

    use crate::shell::Renderer;

    pub struct Layers {
        /// winit's `wl_display`, when the app runs on Wayland.
        display: Option<*mut c_void>,
        glow: bool,
        host: Option<Rc<Host>>,
        /// Why there is no host, as last logged; a failed start is not tried again until the setting is
        /// switched off and on.
        unused: Option<Unused>,
    }

    impl Layers {
        pub fn new(cc: &eframe::CreationContext<'_>, renderer: Renderer) -> Layers {
            use raw_window_handle::HasDisplayHandle as _;
            let display = cc.display_handle().ok().and_then(|d| match d.as_raw() {
                RawDisplayHandle::Wayland(w) => Some(w.display.as_ptr()),
                _ => None,
            });
            Layers { display, glow: renderer == Renderer::Glow, host: None, unused: None }
        }

        /// Makes or drops the host to match the setting; call it at the start of every root pass.
        pub fn sync(&mut self, ctx: &egui::Context, setting_on: bool) {
            match choose::wanted(setting_on, self.glow, self.display.is_some()) {
                Ok(()) if self.host.is_some() => {}
                Ok(()) if matches!(self.unused, Some(Unused::NoLayerShell | Unused::Failed(_))) => {}
                Ok(()) => {
                    let display = self.display.expect("wanted() checked it is Wayland");
                    // SAFETY: winit's wl_display lives as long as eframe's event loop, and the host is dropped in
                    // the shell's on_exit, before the event loop goes.
                    match unsafe { Host::new(display, ctx) } {
                        Ok(host) => {
                            eframe::external::set_external_viewports(Some(host.clone()));
                            lum_ui::window::install_layers(ctx, true);
                            self.host = Some(host);
                            self.unused = None;
                        }
                        Err(why) => self.note(why),
                    }
                }
                Err(why) => {
                    if self.host.is_some() {
                        self.drop_host(ctx);
                    }
                    self.note(why);
                }
            }
        }

        fn note(&mut self, why: Unused) {
            if self.unused.as_ref() != Some(&why) {
                tracing::info!("the overlay uses windows: {why}");
                self.unused = Some(why);
            }
        }

        fn drop_host(&mut self, ctx: &egui::Context) {
            eframe::external::set_external_viewports(None);
            lum_ui::window::install_layers(ctx, false);
            self.host = None;
        }

        pub fn begin_pass(&self, ctx: &egui::Context) {
            if let Some(host) = &self.host {
                host.begin_pass(ctx);
            }
        }

        pub fn end_pass(&self, ctx: &egui::Context) {
            if let Some(host) = &self.host {
                host.end_pass(ctx);
            }
        }

        /// The surfaces go while eframe's GL display and winit's connection are still there.
        pub fn shut_down(&mut self) {
            eframe::external::set_external_viewports(None);
            self.host = None;
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod other {
    use crate::shell::Renderer;

    /// Windows keeps its windows: no SUPER + drag there, and `WS_EX_TRANSPARENT` applies at once.
    pub struct Layers;

    impl Layers {
        pub fn new(_: &eframe::CreationContext<'_>, _: Renderer) -> Layers {
            Layers
        }

        pub fn sync(&mut self, _: &egui::Context, _: bool) {}

        pub fn begin_pass(&self, _: &egui::Context) {}

        pub fn end_pass(&self, _: &egui::Context) {}

        pub fn shut_down(&mut self) {}
    }
}
