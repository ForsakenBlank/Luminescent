//! The keybinds as a picture of a UK keyboard and a mouse: which keys do something with the modifiers that are switched
//! on, whose they are, and which ones are free.

use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use lum_hypr::hyprbinds::{self, Bind as HyprBind};

use super::{Act, KeybindsModule, MY_KEYS};
use crate::fonts::Weight;
use crate::text::Text;
use crate::theme::{Tokens, Tone, alpha, mix};
use crate::widgets::{Button, menu};

/// A key: Hyprland's names for it, what is written on it, how wide it is, and Luminescent's name where that is another.
type Key = (&'static str, &'static str, f32, &'static str);

const ROWS: [&[Key]; 6] = [
    &[
        ("escape", "Esc", 1.0, "esc"),
        ("", "", 1.0, ""),
        ("f1", "F1", 1.0, ""),
        ("f2", "F2", 1.0, ""),
        ("f3", "F3", 1.0, ""),
        ("f4", "F4", 1.0, ""),
        ("", "", 0.5, ""),
        ("f5", "F5", 1.0, ""),
        ("f6", "F6", 1.0, ""),
        ("f7", "F7", 1.0, ""),
        ("f8", "F8", 1.0, ""),
        ("", "", 0.5, ""),
        ("f9", "F9", 1.0, ""),
        ("f10", "F10", 1.0, ""),
        ("f11", "F11", 1.0, ""),
        ("f12", "F12", 1.0, ""),
        ("", "", 0.25, ""),
        ("print", "PrtSc", 1.0, "print screen"),
        ("scroll_lock", "ScrLk", 1.0, "scroll lock"),
        ("pause", "Pause", 1.0, ""),
    ],
    &[
        ("grave", "`", 1.0, "`"),
        ("1", "1", 1.0, ""),
        ("2", "2", 1.0, ""),
        ("3", "3", 1.0, ""),
        ("4", "4", 1.0, ""),
        ("5", "5", 1.0, ""),
        ("6", "6", 1.0, ""),
        ("7", "7", 1.0, ""),
        ("8", "8", 1.0, ""),
        ("9", "9", 1.0, ""),
        ("0", "0", 1.0, ""),
        ("minus", "-", 1.0, "-"),
        ("equal", "=", 1.0, "="),
        ("backspace", "Back", 2.0, ""),
        ("", "", 0.25, ""),
        ("insert", "Ins", 1.0, ""),
        ("home", "Home", 1.0, ""),
        ("prior|page_up", "PgUp", 1.0, "page up"),
    ],
    &[
        ("tab", "Tab", 1.5, ""),
        ("q", "Q", 1.0, ""),
        ("w", "W", 1.0, ""),
        ("e", "E", 1.0, ""),
        ("r", "R", 1.0, ""),
        ("t", "T", 1.0, ""),
        ("y", "Y", 1.0, ""),
        ("u", "U", 1.0, ""),
        ("i", "I", 1.0, ""),
        ("o", "O", 1.0, ""),
        ("p", "P", 1.0, ""),
        ("bracketleft", "[", 1.0, "["),
        ("bracketright", "]", 1.0, "]"),
        ("", "", 1.75, ""),
        ("delete", "Del", 1.0, ""),
        ("end", "End", 1.0, ""),
        ("next|page_down", "PgDn", 1.0, "page down"),
    ],
    &[
        ("caps_lock", "Caps", 1.75, "caps lock"),
        ("a", "A", 1.0, ""),
        ("s", "S", 1.0, ""),
        ("d", "D", 1.0, ""),
        ("f", "F", 1.0, ""),
        ("g", "G", 1.0, ""),
        ("h", "H", 1.0, ""),
        ("j", "J", 1.0, ""),
        ("k", "K", 1.0, ""),
        ("l", "L", 1.0, ""),
        ("semicolon", ";", 1.0, ";"),
        ("apostrophe", "'", 1.0, "'"),
        ("numbersign", "#", 1.0, "#"),
        ("return", "Enter", 1.25, "enter"),
    ],
    &[
        ("SHIFT", "Shift", 1.25, ""),
        ("backslash", "\\", 1.0, "\\"),
        ("z", "Z", 1.0, ""),
        ("x", "X", 1.0, ""),
        ("c", "C", 1.0, ""),
        ("v", "V", 1.0, ""),
        ("b", "B", 1.0, ""),
        ("n", "N", 1.0, ""),
        ("m", "M", 1.0, ""),
        ("comma", ",", 1.0, ","),
        ("period", ".", 1.0, "."),
        ("slash", "/", 1.0, "/"),
        ("SHIFT", "Shift", 2.75, ""),
        ("", "", 1.25, ""),
        ("up", "↑", 1.0, ""),
    ],
    &[
        ("CTRL", "Ctrl", 1.25, ""),
        ("SUPER", "Super", 1.25, ""),
        ("ALT", "Alt", 1.25, ""),
        ("space", "Space", 6.25, ""),
        ("", "", 1.25, ""),
        ("menu", "Menu", 1.25, ""),
        ("CTRL", "Ctrl", 2.5, ""),
        ("", "", 0.25, ""),
        ("left", "←", 1.0, ""),
        ("down", "↓", 1.0, ""),
        ("right", "→", 1.0, ""),
    ],
];

/// The mouse beside it: names, words, and where in a box of 3 by 5.
const MOUSE: [(Key, [f32; 4]); 7] = [
    (("mouse:272", "Left", 1.0, "mouse left"), [0.0, 0.0, 1.0, 1.6]),
    (("mouse_up", "Wheel ↑", 1.0, "wheel up"), [1.0, 0.0, 1.0, 0.8]),
    (("mouse:274", "Middle", 1.0, "mouse middle"), [1.0, 0.8, 1.0, 0.8]),
    (("mouse:273", "Right", 1.0, "mouse right"), [2.0, 0.0, 1.0, 1.6]),
    (("mouse_down", "Wheel ↓", 1.0, "wheel down"), [1.0, 1.6, 1.0, 0.8]),
    (("mouse:276", "Forward", 1.0, "mouse forward"), [0.0, 2.6, 1.0, 0.9]),
    (("mouse:275", "Back", 1.0, "mouse back"), [0.0, 3.5, 1.0, 0.9]),
];

pub(super) const LAYERS: [(&str, &str); 4] =
    [("SUPER", "Super"), ("CTRL", "Ctrl"), ("ALT", "Alt"), ("SHIFT", "Shift")];

/// The keys as units: from the left, from the top, how wide.
fn keyboard() -> Vec<(Key, [f32; 3])> {
    let mut out = Vec::new();
    for (row, keys) in ROWS.iter().enumerate() {
        let mut x = 0.0;
        // a little air under the F keys
        let y = row as f32 + if row > 0 { 0.25 } else { 0.0 };
        for key in *keys {
            if !key.0.is_empty() {
                out.push((*key, [x, y, key.2]));
            }
            x += key.2;
        }
    }
    out
}

const WIDE: f32 = 18.25;
const TALL: f32 = 6.25;

/// Whose a keybind is, for its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    Config,
    Luminescent,
    Mine,
    Workspaces,
}

impl Whose {
    const ALL: [(Whose, &'static str); 4] = [
        (Whose::Config, "Your Hyprland config"),
        (Whose::Luminescent, "Luminescent"),
        (Whose::Mine, "My keybinds"),
        (Whose::Workspaces, "Workspaces"),
    ];

    fn of(bind: &HyprBind) -> Whose {
        match (bind.origin, bind.owner.as_str()) {
            ("luminescent", MY_KEYS) => Whose::Mine,
            (_, hyprbinds::WORKSPACES_OWNER) => Whose::Workspaces,
            ("luminescent", _) => Whose::Luminescent,
            _ if bind.action.to_lowercase().contains("workspace") => Whose::Workspaces,
            _ => Whose::Config,
        }
    }

    fn colour(self, tokens: &Tokens) -> Color32 {
        use crate::system::graph::{BLUE, GREEN, YELLOW, fit};
        match self {
            Whose::Config => fit(BLUE, tokens),
            Whose::Luminescent => tokens.p.primary,
            Whose::Mine => fit(GREEN, tokens),
            Whose::Workspaces => fit(YELLOW, tokens),
        }
    }
}

impl KeybindsModule {
    /// The binds on a key with exactly the modifiers that are switched on.
    fn on_key(&self, names: &str) -> Vec<usize> {
        let mut mods: Vec<&str> =
            LAYERS.iter().zip(self.layer).filter(|(_, on)| *on).map(|((m, _), _)| *m).collect();
        mods.sort_unstable();
        let is = |bind: &HyprBind| {
            let (theirs, key, _) = bind.combo_id();
            theirs == mods && names.split('|').any(|n| n == key)
        };
        self.shown.iter().map(|s| s.index).filter(|i| is(&self.rows[*i])).collect()
    }

    fn combo_with(&self, key: &Key) -> String {
        let mods = LAYERS.iter().zip(self.layer).filter(|(_, on)| *on);
        let mods =
            mods.map(|((m, _), _)| if *m == "SUPER" { "windows".to_owned() } else { m.to_lowercase() });
        let name = if key.3.is_empty() { key.0 } else { key.3 };
        mods.chain([name.to_owned()]).collect::<Vec<_>>().join("+")
    }

    pub(super) fn map(&mut self, ui: &mut Ui, tokens: &Tokens, height: f32, acts: &mut Vec<Act>) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.add(Text::new("With").px(12.5).tone(Tone::Secondary));
            for (i, (_, name)) in LAYERS.iter().enumerate() {
                if ui.add(Button::new(*name).checked(self.layer[i])).clicked() {
                    self.layer[i] = !self.layer[i];
                }
            }
            ui.add_space(10.0);
            let clash = tokens.tone(Tone::Danger);
            let parts = Whose::ALL.iter().map(|(whose, name)| (whose.colour(tokens), *name));
            for (colour, name) in parts.chain([(clash, "Clash")]) {
                let (dot, _) = ui.allocate_exact_size(vec2(8.0, 8.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 4.0, colour);
                ui.add(Text::new(name).px(11.0).tone(Tone::Muted));
            }
        });
        let room = vec2(ui.available_width(), (height - 44.0).max(120.0));
        let (area, _) = ui.allocate_exact_size(room, Sense::hover());
        // the mouse goes beside the keys when there is room for both
        let with_mouse = room.x > 760.0;
        let units = if with_mouse { WIDE + 0.6 + 3.6 } else { WIDE };
        let unit = (room.x / units).min(room.y / TALL).min(64.0);
        let from = pos2(area.center().x - unit * units / 2.0, area.min.y + 4.0);
        for (key, [x, y, w]) in keyboard() {
            let rect = Rect::from_min_size(from + vec2(x, y) * unit, vec2(w, 1.0) * unit).shrink(2.0);
            self.key(ui, rect, &key, tokens, acts);
        }
        if with_mouse {
            let corner = from + vec2(WIDE + 0.6, 0.6) * unit;
            let body = Rect::from_min_size(corner, vec2(3.6, 5.2) * unit);
            let round = unit * 1.4;
            ui.painter().rect_filled(body, round, alpha(tokens.p.bg_frame, 0.8));
            ui.painter().rect_stroke(body, round, tokens.p.line(), StrokeKind::Inside);
            for (key, [x, y, w, h]) in MOUSE {
                let at = corner + vec2(0.15 + x * 1.1, 0.35 + y) * unit;
                let rect = Rect::from_min_size(at, vec2(w * 1.1, h) * unit).shrink(2.0);
                self.key(ui, rect, &key, tokens, acts);
            }
        }
    }

    fn key(&mut self, ui: &mut Ui, rect: Rect, key: &Key, tokens: &Tokens, acts: &mut Vec<Act>) {
        let p = &tokens.p;
        let radius = tokens.p.chip(6.0);
        if let Some(layer) = LAYERS.iter().position(|(m, _)| *m == key.0) {
            // a modifier is a switch for its layer
            let id = ui.scope_id().with(("map-mod", key.0, rect.min.x as i32));
            let response = ui.interact(rect, id, Sense::click());
            let on = self.layer[layer];
            let fill = if on { p.primary_muted } else { p.bg_frame };
            ui.painter().rect_filled(rect, radius, if response.hovered() { p.bg_card_hover } else { fill });
            let line = if on { Stroke::new(1.0, p.primary) } else { p.line() };
            ui.painter().rect_stroke(rect, radius, line, StrokeKind::Inside);
            let font = tokens.font(11.0, Weight::Medium, false);
            let colour = if on { p.primary_text } else { p.text_secondary };
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, key.1, font, colour);
            if response.clicked() {
                self.layer[layer] = !on;
            }
            return;
        }
        let on = self.on_key(key.0);
        let first = on.first().map(|i| self.rows[*i].clone());
        let id = ui.scope_id().with(("map-key", key.0));
        let response = ui.interact(rect, id, Sense::click());
        let name = match &first {
            Some(bind) => format!("{}: {}", key.1, bind.action),
            None => format!("{} is free", key.1),
        };
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
        let clash = on.iter().any(|i| self.rows[*i].conflict);
        let colour = first
            .as_ref()
            .map(|bind| if clash { tokens.tone(Tone::Danger) } else { Whose::of(bind).colour(tokens) });
        let mut fill = colour.map_or(p.bg_card, |c| mix(p.bg_card, c, 0.28));
        if response.hovered() {
            fill = mix(fill, p.text_primary, 0.08);
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, radius, fill);
        let line = colour.map_or(p.line(), |c| Stroke::new(1.0, alpha(c, 0.8)));
        painter.rect_stroke(rect, radius, line, StrokeKind::Inside);
        let small = rect.height() < 34.0 || first.is_none();
        let ink = if first.is_some() { p.text_primary } else { p.text_muted };
        // "Wheel up" on a narrow button
        let px = if rect.width() < 7.0 * key.1.chars().count() as f32 + 6.0 { 9.5 } else { 12.0 };
        let font = tokens.font(px, Weight::Medium, false);
        if small {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, key.1, font, ink);
        } else {
            painter.text(rect.min + vec2(6.0, 4.0), egui::Align2::LEFT_TOP, key.1, font, ink);
        }
        if let Some(bind) = first.as_ref().filter(|_| !small) {
            let mut job = Text::new(format!("{} {}", bind.action, bind.detail))
                .px(9.5)
                .tone(Tone::Secondary)
                .job(tokens);
            job.wrap.max_width = rect.width() - 9.0;
            job.wrap.max_rows = if rect.height() > 48.0 { 2 } else { 1 };
            let galley = painter.layout_job(job);
            let at = pos2(rect.min.x + 6.0, rect.max.y - galley.size().y - 4.0);
            painter.galley(at, galley, p.text_secondary);
        }
        crate::widgets::focus::inner_ring(ui, &response, rect, 6.0, tokens);
        if on.is_empty() {
            if response.clicked() {
                self.new_combo = self.combo_with(key);
                acts.push(Act::AddMine);
            }
            response.on_hover_text(format!("{} is free. Click for a new keybind.", self.combo_words(key)));
            return;
        }
        let about: Vec<String> = on
            .iter()
            .map(|i| {
                let bind = &self.rows[*i];
                format!("{}\n{}\n{}", bind.keys, bind.action, self.where_text(bind))
            })
            .collect();
        let response = response.on_hover_text(about.join("\n\n"));
        if on.len() > 1 {
            egui::Popup::menu(&response).show(|ui| {
                for i in &on {
                    if menu::item(ui, &format!("Edit “{}”", self.rows[*i].action)).clicked() {
                        acts.extend([Act::Select(*i), Act::Change]);
                    }
                }
            });
        } else if response.clicked() {
            acts.extend([Act::Select(on[0]), Act::Change]);
        }
    }

    fn combo_words(&self, key: &Key) -> String {
        let mods = LAYERS.iter().zip(self.layer).filter(|(_, on)| *on).map(|((_, name), _)| *name);
        mods.chain([key.1]).collect::<Vec<_>>().join(" + ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_are_as_wide_as_each_other_and_every_name_is_there_once() {
        let mut names: Vec<&str> = Vec::new();
        for (row, keys) in ROWS.iter().enumerate() {
            let wide: f32 = keys.iter().map(|k| k.2).sum();
            assert!(wide <= WIDE + 0.01, "row {row} is {wide} wide");
            names.extend(keys.iter().flat_map(|k| k.0.split('|')).filter(|n| !n.is_empty()));
        }
        names.retain(|n| !LAYERS.iter().any(|(m, _)| m == n));
        let n = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), n);
        for (key, _) in keyboard().into_iter().filter(|(k, _)| !LAYERS.iter().any(|(m, _)| *m == k.0)) {
            let name = if key.3.is_empty() { key.0 } else { key.3 };
            let wrong = lum_platform::hotkeys::keys::validate(name, lum_platform::hotkeys::Os::Linux);
            assert!(!wrong.contains("nknown"), "{name}: {wrong}");
        }
    }
}
