//! Whether the overlay is drawn as layers of the desktop, or why it keeps its windows.

use std::fmt;

/// Why the overlay keeps today's windows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unused {
    /// Settings → Overlay & Interface → "Draw the overlay as a desktop layer" is off.
    Off,
    /// The wgpu renderer: the hook that lends eframe's drawing is only in the glow one.
    Renderer,
    /// X11 or Windows.
    NotWayland,
    /// A Wayland desktop without wlr-layer-shell (GNOME).
    NoLayerShell,
    /// Something else went wrong while starting.
    Failed(String),
}

impl fmt::Display for Unused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unused::Off => f.write_str("turned off in Settings"),
            Unused::Renderer => f.write_str("the wgpu renderer can not draw them"),
            Unused::NotWayland => f.write_str("not a Wayland desktop"),
            Unused::NoLayerShell => f.write_str("this desktop has no wlr-layer-shell"),
            Unused::Failed(why) => write!(f, "could not start: {why}"),
        }
    }
}

/// What can be told before talking to the compositor: the setting, the renderer and the kind of display.
pub fn wanted(setting_on: bool, glow: bool, wayland: bool) -> Result<(), Unused> {
    if !setting_on {
        Err(Unused::Off)
    } else if !glow {
        Err(Unused::Renderer)
    } else if !wayland {
        Err(Unused::NotWayland)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_glow_on_wayland_with_the_setting_on() {
        assert_eq!(wanted(true, true, true), Ok(()));
        assert_eq!(wanted(false, true, true), Err(Unused::Off), "off wins over everything");
        assert_eq!(wanted(true, false, true), Err(Unused::Renderer));
        assert_eq!(wanted(true, true, false), Err(Unused::NotWayland));
        assert_eq!(Unused::NoLayerShell.to_string(), "this desktop has no wlr-layer-shell");
    }
}
