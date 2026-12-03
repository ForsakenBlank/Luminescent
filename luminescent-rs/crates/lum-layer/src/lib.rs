//! The overlay's windows as layers of the desktop (fix track F3, decision D83).
//!
//! On Wayland desktops with wlr-layer-shell (Hyprland, Sway, river, KDE, niri) the overlay, the doodle canvas, the
//! dims and the HUD are layer surfaces instead of windows: window binds such as Hyprland's SUPER + drag can not
//! move them, and their input region is set and committed at once, so click-through is exact. winit has no
//! layer-shell, so [`Host`] makes the surfaces itself on winit's own Wayland connection and draws them inside
//! eframe's pass through the small hook in the vendored eframe (`eframe::external`). The viewports are still opened
//! with `show_viewport_immediate`; a viewport is drawn here when it asked for it with `lum_ui::window::layer` that
//! pass. Everything else, and every desktop without layer-shell, keeps eframe's windows.

pub mod choose;

#[cfg(target_os = "linux")]
mod host;
#[cfg(target_os = "linux")]
mod keys;
#[cfg(target_os = "linux")]
mod pointer;
#[cfg(target_os = "linux")]
mod repeat;
#[cfg(target_os = "linux")]
mod surface;

#[cfg(target_os = "linux")]
pub use host::Host;
