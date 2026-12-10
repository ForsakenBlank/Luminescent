//! What the desktop has now, for the theme editor's desktop pages: Caelestia's shell settings and colours, the
//! window borders Hyprland draws, the state of kitty and fish, the cursor themes that are installed. It is read
//! on the desktop thread when the editor opens, so the editor never waits for a file or a socket.

use serde_json::{Map, Value};

use crate::caelestia::look::{Look, MirrorState};
use crate::caelestia::scheme;
use crate::places::{Places, Tools};
use crate::terminal::{IncludeState, Terminal};

#[derive(Debug, Clone, PartialEq)]
pub struct DesktopNow {
    /// Caelestia's shell.json was found.
    pub shell_found: bool,
    pub shell: Map<String, Value>,
    /// `None` where there is no Caelestia (Windows).
    pub mirror: Option<MirrorState>,
    /// The colours of the scheme Caelestia is using, upper case.
    pub scheme: Vec<(String, String)>,
    /// The colours Hyprland gives the borders now, `#RRGGBB` (empty when it can not be asked).
    pub border_active: Vec<String>,
    pub border_inactive: Vec<String>,
    pub kitty_installed: bool,
    pub kitty_include: IncludeState,
    /// config.fish prints Caelestia's sequences.txt in every new shell.
    pub fish_loads_caelestia: bool,
    /// The text and fastfetch options of the user's own fish_greeting.
    pub own_greeting: (String, String),
    pub cursors: Vec<String>,
    /// cava has a config file to colour.
    pub cava_config: bool,
}

impl Default for DesktopNow {
    fn default() -> DesktopNow {
        DesktopNow {
            shell_found: false,
            shell: Map::new(),
            mirror: None,
            scheme: Vec::new(),
            border_active: Vec::new(),
            border_inactive: Vec::new(),
            kitty_installed: false,
            kitty_include: IncludeState::Missing,
            fish_loads_caelestia: false,
            own_greeting: (String::new(), String::new()),
            cursors: Vec::new(),
            cava_config: false,
        }
    }
}

/// Hyprland's `aarrggbb aarrggbb 45deg` as `#RRGGBB` colours (`_hypr_border`).
pub fn border_colours(gradient: &str) -> Vec<String> {
    gradient
        .split_whitespace()
        .filter(|p| p.len() == 8 && p.chars().all(|c| c.is_ascii_hexdigit()))
        .map(|p| format!("#{}", p[2..].to_uppercase()))
        .collect()
}

pub fn gather(places: &Places, tools: &Tools, #[cfg(unix)] hypr: Option<&lum_hypr::Hypr>) -> DesktopNow {
    let look = Look::new(places.clone(), tools.clone());
    let terminal = Terminal::new(places.clone(), tools.clone());
    let caelestia = !cfg!(windows);
    #[cfg(unix)]
    let border = |option: &str| {
        let Some(h) = hypr.filter(|h| h.available()) else { return Vec::new() };
        let reply = h.request(&format!("j/getoption general:{option}")).unwrap_or_default();
        let value: Value = serde_json::from_str(&reply).unwrap_or(Value::Null);
        border_colours(value["gradient"].as_str().unwrap_or_default())
    };
    #[cfg(not(unix))]
    let border = |_: &str| Vec::new();
    DesktopNow {
        shell_found: look.available(),
        shell: if caelestia { look.read_shell() } else { Map::new() },
        mirror: caelestia.then(|| look.mirror_state()),
        scheme: if caelestia {
            scheme::colours(places).into_iter().map(|(k, v)| (k, v.to_uppercase())).collect()
        } else {
            Vec::new()
        },
        border_active: border("col.active_border"),
        border_inactive: border("col.inactive_border"),
        kitty_installed: terminal.kitty_installed(),
        kitty_include: terminal.kitty_include_state(),
        fish_loads_caelestia: terminal.fish_loads_caelestia(),
        own_greeting: terminal.read_own_greeting(),
        cursors: crate::cursor::installed(places),
        cava_config: crate::cava::config_file(places).is_file(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprland_border_colours_read_as_hex() {
        assert_eq!(border_colours("ff7b6cf6 ff33ccff 45deg"), vec!["#7B6CF6", "#33CCFF"]);
        assert_eq!(border_colours(""), Vec::<String>::new());
    }

    #[test]
    fn an_empty_home_has_nothing() {
        let root = tempfile::tempdir().expect("a temp folder");
        let places = Places::under(root.path(), root.path().join("data"));
        let now = gather(
            &places,
            &Tools::in_dirs(Vec::new()),
            #[cfg(unix)]
            None,
        );
        assert!(!now.shell_found);
        assert!(now.scheme.is_empty());
        assert!(!now.cava_config);
        assert_eq!(now.kitty_include, IncludeState::Missing);
    }
}
