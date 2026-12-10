//! Glass on Luminescent's own windows (`widgets.set_glass` and `glass_alpha` in the Python app): for the kinds
//! of window that have it, the background is no more solid than the glass amount, and where the window is a
//! layer of the desktop Hyprland blurs what is behind it. The theme picks it (`glass.luminescent`, `parts`,
//! `amount`), else Settings does; performance mode turns it off.

use egui::{Context, Id};
use serde_json::{Map, Value};

/// Every kind of window that can be glass, with its name in the editor.
pub const PARTS: [(&str, &str); 5] = [
    ("panels", "Panels (Timer, Calculator, Clipboard...)"),
    ("notes", "Notes and sticky notes"),
    ("notifications", "Notifications"),
    ("dialogs", "Dialogs (theme editor, colour picker, questions)"),
    ("warnings", "Big warnings in the middle of the screen"),
];

/// The kinds that are glass when nothing says which.
pub const DEFAULT_PARTS: [&str; 3] = ["panels", "notes", "notifications"];

pub const DEFAULT_AMOUNT: f64 = 0.82;

#[derive(Debug, Clone, PartialEq)]
pub struct Glass {
    pub kinds: Vec<String>,
    /// How solid a glass window's background is (1 = not see-through).
    pub amount: f32,
}

impl Default for Glass {
    fn default() -> Glass {
        Glass { kinds: Vec::new(), amount: DEFAULT_AMOUNT as f32 }
    }
}

/// What the defaults for every theme are (Settings) and whether performance mode is on.
#[derive(Debug, Clone, PartialEq)]
pub struct Defaults {
    pub on: bool,
    pub parts: Vec<String>,
    pub amount: f64,
    pub performance: bool,
}

impl Glass {
    /// The theme's choice (`theme["glass"]`), else the defaults (`Launcher._apply_glass`).
    pub fn choose(theme_glass: Option<&Map<String, Value>>, defaults: &Defaults) -> Glass {
        let empty = Map::new();
        let g = theme_glass.unwrap_or(&empty);
        let on = g.get("luminescent").and_then(Value::as_bool).unwrap_or(defaults.on);
        let parts: Vec<String> = match g.get("parts").and_then(Value::as_array) {
            Some(list) => list.iter().filter_map(Value::as_str).map(str::to_owned).collect(),
            None => defaults.parts.clone(),
        };
        let amount = g.get("amount").and_then(Value::as_f64).unwrap_or(defaults.amount);
        let amount = if amount > 0.0 { amount } else { DEFAULT_AMOUNT };
        let off = !on || defaults.performance;
        Glass { kinds: if off { Vec::new() } else { parts }, amount: amount.clamp(0.2, 1.0) as f32 }
    }

    pub fn on(&self, kind: &str) -> bool {
        self.kinds.iter().any(|k| k == kind)
    }

    /// The background alpha for a window of this kind: no more solid than the glass amount when it is glass.
    pub fn alpha(&self, kind: &str, alpha: f32) -> f32 {
        if self.on(kind) { alpha.min(self.amount) } else { alpha }
    }
}

fn id() -> Id {
    Id::unique("lum-glass")
}

/// Puts the glass in place for every window drawn from now on.
pub fn install(ctx: &Context, glass: Glass) {
    ctx.data_mut(|d| d.insert_temp(id(), glass));
}

pub fn of(ctx: &Context) -> Glass {
    ctx.data(|d| d.get_temp::<Glass>(id())).unwrap_or_default()
}

pub fn on(ctx: &Context, kind: &str) -> bool {
    of(ctx).on(kind)
}

pub fn alpha(ctx: &Context, kind: &str, a: f32) -> f32 {
    of(ctx).alpha(kind, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn defaults(on: bool) -> Defaults {
        Defaults {
            on,
            parts: DEFAULT_PARTS.iter().map(|p| (*p).to_owned()).collect(),
            amount: 0.82,
            performance: false,
        }
    }

    #[test]
    fn the_theme_picks_else_the_settings_do() {
        let g = Glass::choose(None, &defaults(true));
        assert!(g.on("panels") && !g.on("dialogs"));
        assert_eq!(g.alpha("panels", 1.0), 0.82);
        assert_eq!(g.alpha("dialogs", 1.0), 1.0);
        let theme = json!({"luminescent": true, "parts": ["dialogs"], "amount": 0.5});
        let g = Glass::choose(theme.as_object(), &defaults(false));
        assert!(g.on("dialogs") && !g.on("panels"));
        assert_eq!(g.alpha("dialogs", 0.4), 0.4);
        assert_eq!(g.alpha("dialogs", 0.9), 0.5);
        let off = json!({"luminescent": false});
        assert!(Glass::choose(off.as_object(), &defaults(true)).kinds.is_empty());
        let perf = Defaults { performance: true, ..defaults(true) };
        assert!(Glass::choose(None, &perf).kinds.is_empty());
    }
}
